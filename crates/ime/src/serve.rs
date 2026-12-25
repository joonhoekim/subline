use crate::converter::{Answer, Converter, Fault};
use crate::fake::Fake;
use crate::keys::Key;
use crate::mozc::Mozc;
use crate::profile::Profile;
use crate::rime::Rime;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Stdin, Write};
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::time::Duration;
use subline_ime::{Engine, LINE_LIMIT, Ready, Reply, Request, State};

/// Without a request for so long, the engine writes down what it learned.
const IDLE: Duration = Duration::from_secs(3);

/// The engines there are, started when they are first needed. They go before the profile they
/// write in.
pub struct Engines {
    data: PathBuf,
    mozc: Option<Mozc>,
    rime: Option<Rime>,
    fake: Option<Fake>,
    profile: Profile,
}

impl Engines {
    pub fn new(data: PathBuf, profile: Profile, fake: bool) -> Engines {
        Engines {
            data,
            mozc: None,
            rime: None,
            fake: fake.then(Fake::default),
            profile,
        }
    }

    /// The engine opened, empty.
    pub fn open(&mut self, engine: &Engine, learn: bool) -> Result<&mut dyn Converter, Fault> {
        let learn = learn && self.profile.learns();
        let converter: &mut dyn Converter = match (&mut self.fake, engine) {
            (Some(fake), Engine::Mozc | Engine::Rime(_)) => fake,
            (None, Engine::Mozc) => {
                if self.mozc.is_none() {
                    // One that dies before it ever converted takes nothing with it.
                    let mozc = Mozc::start(&self.data, &self.profile).and_then(|mut mozc| {
                        mozc.open(engine, false)?;
                        Ok(mozc)
                    });
                    self.mozc = Some(mozc.map_err(|fault| match fault {
                        Fault::Dead(why) | Fault::Refused(why) => Fault::Refused(why),
                    })?);
                }
                self.mozc.as_mut().expect("just started")
            }
            (None, Engine::Rime(_)) => {
                if self.rime.is_none() {
                    self.rime = Some(Rime::load(&self.data, &self.profile)?);
                }
                self.rime.as_mut().expect("just loaded")
            }
        };
        converter.open(engine, learn)?;
        Ok(converter)
    }

    /// Also those that are not open now: what they learned last may not be written down yet.
    fn idle(&mut self) {
        if let Some(mozc) = &mut self.mozc {
            mozc.idle();
        }
        if let Some(rime) = &mut self.rime {
            rime.idle();
        }
    }

    /// The engine that is open already.
    fn get(&mut self, engine: &Engine) -> Option<&mut dyn Converter> {
        if let Some(fake) = &mut self.fake {
            return Some(fake);
        }
        match engine {
            Engine::Mozc => self.mozc.as_mut().map(|e| e as &mut dyn Converter),
            Engine::Rime(_) => self.rime.as_mut().map(|e| e as &mut dyn Converter),
        }
    }
}

/// Answers until stdin ends.
pub fn serve(mut out: File, warm: &[Engine], fake: bool) -> Result<(), String> {
    let profile = if fake {
        Profile::temporary()
    } else {
        Profile::open()
    }
    .map_err(|error| format!("no directory to work in: {error}"))?;
    let mut engines = Engines::new(crate::data::dir(), profile, fake);
    for engine in warm {
        // One that cannot be used says so again at its Open.
        if let Err(Fault::Dead(why)) = engines.open(engine, false) {
            return Err(why);
        }
    }
    let mut asked = fake.then(asked).flatten();
    say(&mut out, &Ready { ready: true })?;

    let mut requests = BufReader::new(std::io::stdin());
    let mut open: Option<Engine> = None;
    loop {
        if !arrives(&requests, IDLE) {
            engines.idle();
            arrives(&requests, Duration::MAX);
        }
        let Some(line) = line(&mut requests)? else {
            return Ok(());
        };
        if let Some(asked) = &mut asked {
            asked.write_all(&line).map_err(|error| error.to_string())?;
        }
        let reply = match serde_json::from_slice(&line) {
            Ok(request) => answer(&mut engines, &mut open, request),
            // serde_json's own message could quote what was typed.
            Err(_) => Err(Fault::Refused("the request cannot be read".into())),
        };
        let reply = match reply {
            Ok(state) => Reply::State(state),
            Err(Fault::Dead(why)) => return Err(why),
            Err(Fault::Refused(what)) => {
                if let Some(engine) = open.as_ref().and_then(|engine| engines.get(engine)) {
                    match engine.reset() {
                        Ok(()) | Err(Fault::Refused(_)) => {}
                        Err(Fault::Dead(why)) => return Err(why),
                    }
                }
                Reply::Error { what }
            }
        };
        say(&mut out, &reply)?;
    }
}

/// Where the engine of the tests writes down what it is asked.
fn asked() -> Option<File> {
    let path = std::env::var_os("SUBLINE_IME_ASKED")?;
    let mut file = File::options().append(true).create(true).open(path).ok()?;
    writeln!(file, "\"began\"").ok()?;
    Some(file)
}

fn answer(engines: &mut Engines, open: &mut Option<Engine>, request: Request) -> Answer {
    if let Request::Open { engine, learn } = request {
        if let Some(before) = open.take().and_then(|engine| engines.get(&engine)) {
            before.reset()?;
        }
        engines.open(&engine, learn)?;
        *open = Some(engine);
        return Ok(State {
            handled: true,
            ..State::default()
        });
    }
    let engine = open
        .as_ref()
        .and_then(|engine| engines.get(engine))
        .ok_or_else(|| Fault::Refused("no engine is open".into()))?;
    match request {
        // Taken above.
        Request::Open { .. } => Ok(State::default()),
        Request::Key { sym, shift, us } => engine.key(Key { sym, shift, us }),
        Request::Text { text } => engine.text(&text),
        Request::CycleKana => engine.cycle_kana(),
        Request::Select { id } => engine.select(id),
        Request::More { count } => engine.more(count as usize),
        Request::Reset => engine.reset().map(|()| State {
            handled: true,
            ..State::default()
        }),
    }
}

/// Waits for a request, or the end of them.
fn arrives(requests: &BufReader<Stdin>, patience: Duration) -> bool {
    if !requests.buffer().is_empty() {
        return true;
    }
    let mut fd = libc::pollfd {
        fd: requests.get_ref().as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let patience = i32::try_from(patience.as_millis()).unwrap_or(-1);
    // Safety: one pollfd that lives through the call.
    unsafe { libc::poll(&mut fd, 1, patience) != 0 }
}

fn line(requests: &mut BufReader<Stdin>) -> Result<Option<Vec<u8>>, String> {
    let mut line = Vec::new();
    requests
        .take(LINE_LIMIT as u64)
        .read_until(b'\n', &mut line)
        .map_err(|error| format!("cannot read requests: {error}"))?;
    match line.last() {
        None => Ok(None),
        Some(b'\n') => Ok(Some(line)),
        Some(_) => Err("a request without an end".into()),
    }
}

fn say(out: &mut File, what: &impl serde::Serialize) -> Result<(), String> {
    let mut line = serde_json::to_vec(what).map_err(|_| "a reply that cannot be written")?;
    line.push(b'\n');
    out.write_all(&line)
        .map_err(|error| format!("cannot reply: {error}"))
}
