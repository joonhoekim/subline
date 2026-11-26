//! Login screen: subline run as greetd's greeter.

use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

use smithay::{
    backend::renderer::element::solid::SolidColorBuffer,
    utils::{Logical, Point, Rectangle},
};
use subline_gesture::{TouchEvent, VelocityTracker};
use subline_i18n::tr;

use crate::look::{Look, Role, pal, role};
use crate::{
    field::{Field, Purpose},
    greetd::{Greetd, Request, Response},
    lock::{
        draw::{self, Align, Item, Items},
        short_date,
    },
    motion::{SETTLED_PX, Scroller},
    render::ShellElement,
    state::Subline,
    surfaces::{Cx, Draw, Fx, Here},
};

/// The clock's figures at most and at least, in units of the shorter side, when the keyboard
/// leaves little room.
const CLOCK_PITCH: (f64, f64) = (2.7, 1.6);
/// The date's dots and a value's, beside the clock's: the lock screen's 0.5 to 2.7.
const DATE_SHARE: f64 = 0.185;
const BATTERY_DOTS: usize = 24;
/// The battery is red at or under this, discharging.
const LOW: u8 = 15;
/// How long a wrong password shakes the dots, at full pace: the lock's.
const SHAKE: Duration = Duration::from_millis(450);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Idle,
    /// create_session sent; the password goes with the first prompt.
    Authenticating {
        answered: bool,
    },
    Starting,
    Cancelling,
}

pub struct Greeter {
    greetd: Option<Greetd>,
    users: Vec<String>,
    user: usize,
    /// Name, Exec and the environment greetd starts it with.
    sessions: Vec<(String, String, Vec<String>)>,
    session: usize,
    stage: Stage,
    message: Option<String>,
    /// When a wrong password was turned away, which shakes the dots.
    wrong: Option<Instant>,
    /// The backdrop's colour, kept from frame to frame.
    solids: Vec<SolidColorBuffer>,
    picker: Option<Picker>,
    pressed: Option<Point<f64, Logical>>,
    /// The look the user picked last logged in with, which the screen is drawn in.
    pub look: Option<Look>,
}

#[derive(Debug, Clone)]
struct Picker {
    sessions: bool,
    /// Logical px; it stops at its ends, and glides on when let go.
    scroll: Scroller,
    /// The finger's last y while it drags the list, and whether it has moved enough to scroll
    /// (or landed on a glide, which it stops).
    drag: Option<(f64, bool)>,
    velocity: VelocityTracker,
}

impl Picker {
    fn new(sessions: bool, window_us: u64) -> Self {
        Self {
            sessions,
            scroll: Scroller::default(),
            drag: None,
            velocity: VelocityTracker::new(window_us),
        }
    }
}

/// One column, as the lock screen's dots: the clock and date, the rows, the password's dots and
/// the button under them.
struct GreeterLayout {
    /// A hundredth of the display's shorter side.
    u: f64,
    x0: i32,
    inner: i32,
    row_h: i32,
    clock_pitch: f64,
    clock_top: i32,
    date_top: i32,
    /// Where a finger picks: the rows, the password's label and dots, the button.
    user: Rectangle<i32, Logical>,
    session: Rectangle<i32, Logical>,
    battery: Option<Rectangle<i32, Logical>>,
    password: Rectangle<i32, Logical>,
    dots: Rectangle<i32, Logical>,
    note: i32,
    button: Rectangle<i32, Logical>,
}

impl Greeter {
    pub fn new(
        handle: &smithay::reexports::calloop::LoopHandle<'static, crate::state::State>,
    ) -> Self {
        let greetd = Greetd::connect(handle)
            .map_err(|err| tracing::warn!(%err, "greetd"))
            .ok();
        let users = users();
        let sessions = sessions();
        let (last_user, last_session) = remembered();
        let user = users
            .iter()
            .position(|u| Some(u) == last_user.as_ref())
            .unwrap_or(0);
        let session = sessions
            .iter()
            .position(|s| Some(&s.0) == last_session.as_ref())
            .or_else(|| sessions.iter().position(|s| s.0 == "subline"))
            .unwrap_or(0);
        let message = greetd.is_none().then(|| tr!("greeter-no-greetd"));
        let look = crate::looks::shared(&users[user]);
        Self {
            greetd,
            users,
            user,
            sessions,
            session,
            stage: Stage::Idle,
            message,
            wrong: None,
            solids: Vec::new(),
            picker: None,
            pressed: None,
            look,
        }
    }
}

/// Accounts a person logs into: uid 1000 and up with a real shell.
fn users() -> Vec<String> {
    let mut users = Vec::new();
    // Through NSS rather than /etc/passwd, so accounts from elsewhere (LDAP, homed) are seen.
    // Safety: the greeter is single-threaded and nothing else walks the database meanwhile.
    unsafe {
        libc::setpwent();
        loop {
            let pw = libc::getpwent();
            if pw.is_null() {
                break;
            }
            let name = std::ffi::CStr::from_ptr((*pw).pw_name)
                .to_string_lossy()
                .into_owned();
            let shell = if (*pw).pw_shell.is_null() {
                String::new()
            } else {
                std::ffi::CStr::from_ptr((*pw).pw_shell)
                    .to_string_lossy()
                    .into_owned()
            };
            if is_login((*pw).pw_uid, &shell) && !users.contains(&name) {
                users.push(name);
            }
        }
        libc::endpwent();
    }
    if users.is_empty() {
        vec!["root".to_owned()]
    } else {
        users
    }
}

fn is_login(uid: u32, shell: &str) -> bool {
    (1000..60000).contains(&uid) && !shell.ends_with("nologin") && !shell.ends_with("false")
}

/// The wayland session entries of every data directory.
fn sessions() -> Vec<(String, String, Vec<String>)> {
    let mut sessions: Vec<(String, String, Vec<String>)> = crate::desktop::files_in(
        &crate::desktop::system_data_dirs(),
        "wayland-sessions",
        "desktop",
    )
    .into_iter()
    .filter_map(|path| {
        let entry = crate::desktop::Entry::read(&path)?;
        Some((
            entry.get("Name")?.to_owned(),
            entry.get("Exec")?.to_owned(),
            crate::desktop::session_env(&path, &entry),
        ))
    })
    .collect();
    sessions.sort();
    sessions.dedup_by(|a, b| a.0 == b.0);
    if sessions.is_empty() {
        sessions.push((
            "subline".to_owned(),
            "subline-session".to_owned(),
            Vec::new(),
        ));
    }
    sessions
}

fn state_file() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| "/tmp".into());
    home.join(".local/state/subline/greeter")
}

fn remembered() -> (Option<String>, Option<String>) {
    let text = fs::read_to_string(state_file()).unwrap_or_default();
    let mut lines = text.lines().map(str::to_owned);
    (lines.next(), lines.next())
}

impl Subline {
    pub fn greeter_start(&mut self) {
        self.greeter = Some(Greeter::new(&self.loop_handle));
        self.field = Some(Field::new(Purpose::Password));
        self.osk_latin(true);
        self.osk_wake();
        self.look_follow();
    }

    pub fn greeter_login(&mut self) {
        if self.greeter.as_mut().is_some_and(Greeter::login) {
            self.request_redraw();
        }
    }

    /// The top of the on-screen keyboard while it is up on display `here`, which the login card
    /// there stays above.
    pub fn greeter_keys(&self, here: &Here) -> Option<i32> {
        self.osk_rect()
            .filter(|_| self.osk_shown() == Some(here.display))
            .map(|(_, r)| r.loc.y)
    }

    /// The login screen as drawn on display `here`; every display shows it.
    pub fn greeter_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let keys = self.greeter_keys(here);
        let typed = self.field.as_ref().map_or(0, |f| f.text.chars().count());
        self.parts(here, |p| match &mut p.greeter {
            Some(greeter) => {
                let battery = battery(p.providers);
                greeter.render(
                    &p.cx,
                    &mut crate::surfaces::draw!(p, renderer, scale),
                    keys,
                    typed,
                    battery,
                )
            }
            None => Vec::new(),
        })
    }

    /// A finger on display `here` while the login screen is up.
    /// The wheel on the greeter; the lock takes none.
    pub fn greeter_wheel(
        &mut self,
        here: &Here,
        _pos: Point<f64, Logical>,
        delta: Point<f64, Logical>,
    ) {
        if self.modal() != Some(crate::surfaces::ModalKind::Greeter) {
            return;
        }
        let keys = self.greeter_keys(here);
        self.parts(here, |p| {
            let battery = p.providers.battery.is_some();
            if let Some(greeter) = p.greeter.as_mut() {
                greeter.wheel(&mut p.cx, keys, battery, delta);
            }
        });
    }

    pub fn greeter_touch(&mut self, here: &Here, t_us: u64, event: TouchEvent) {
        let keys = self.greeter_keys(here);
        let picked = self.parts(here, |p| {
            let greeter = p.greeter.as_mut()?;
            let was = greeter.user;
            let battery = p.providers.battery.is_some();
            greeter.touch(&mut p.cx, keys, battery, t_us, event);
            Some(greeter.user != was)
        });
        if picked == Some(true) {
            if let Some(greeter) = &mut self.greeter {
                greeter.look = crate::looks::shared(&greeter.users[greeter.user]);
            }
            self.look_follow();
        }
    }
    pub fn greetd_response(&mut self, response: std::io::Result<Response>) {
        tracing::debug!(?response, "greetd");
        let password = self
            .field
            .as_ref()
            .map(|f| f.text.clone())
            .unwrap_or_default();
        let Some(greeter) = &mut self.greeter else {
            return;
        };
        let Some(greetd) = &greeter.greetd else {
            return;
        };
        let fail = |greeter: &mut Greeter, message: String| {
            greeter.message = Some(message);
            greeter.stage = Stage::Cancelling;
            if let Some(g) = &greeter.greetd {
                g.request(Request::CancelSession);
            }
        };
        match (greeter.stage, response) {
            // greetd has usually dropped a failed session already and says so; the reason shown
            // stays the failure's.
            (Stage::Cancelling, _) => greeter.stage = Stage::Idle,
            (_, Err(err)) => {
                greeter.message = Some(tr!("greeter-error", error = err.to_string()));
                greeter.stage = Stage::Idle;
            }
            (
                Stage::Authenticating { answered: false },
                Ok(Response::AuthMessage { info: false, .. }),
            ) => {
                greeter.stage = Stage::Authenticating { answered: true };
                greetd.request(Request::PostAuthMessageResponse {
                    response: Some(password),
                });
            }
            (
                Stage::Authenticating { .. },
                Ok(Response::AuthMessage {
                    info: true,
                    message,
                    ..
                }),
            ) => {
                greeter.message = Some(message);
                greetd.request(Request::PostAuthMessageResponse { response: None });
            }
            // A second prompt (another factor) is beyond this screen.
            (
                Stage::Authenticating { answered: true },
                Ok(Response::AuthMessage { message, .. }),
            ) => fail(greeter, message),
            (Stage::Authenticating { .. }, Ok(Response::Success)) => {
                greeter.stage = Stage::Starting;
                let (_, exec, env) = &greeter.sessions[greeter.session];
                greetd.request(Request::StartSession {
                    cmd: vec!["/bin/sh".into(), "-c".into(), exec.clone()],
                    env: env.clone(),
                });
            }
            (Stage::Starting, Ok(Response::Success)) => {
                let file = state_file();
                if let Some(dir) = file.parent() {
                    let _ = fs::create_dir_all(dir);
                }
                let _ = fs::write(
                    &file,
                    format!(
                        "{}\n{}\n",
                        greeter.users[greeter.user], greeter.sessions[greeter.session].0
                    ),
                );
                // greetd starts the session once its greeter is gone.
                self.loop_signal.stop();
                return;
            }
            (_, Ok(Response::Error { auth, description })) => {
                if auth {
                    greeter.wrong = Some(Instant::now());
                }
                let message = if auth {
                    tr!("greeter-wrong-password")
                } else {
                    description
                };
                fail(greeter, message);
            }
            (_, Ok(other)) => tracing::debug!(?other, "greetd: unexpected"),
        }
        if self
            .greeter
            .as_ref()
            .is_some_and(|g| g.stage == Stage::Cancelling || g.stage == Stage::Idle)
            && self
                .greeter
                .as_ref()
                .and_then(|g| g.message.as_ref())
                .is_some()
        {
            if let Some(field) = &mut self.field {
                field.text.clear();
            }
        }
        self.request_redraw();
    }
}

/// The battery as the login screen shows it: percent, and whether it charges.
fn battery(providers: &crate::providers::Providers) -> Option<(u8, bool)> {
    providers.battery.map(|b| {
        (
            b.percent.round().clamp(0.0, 100.0) as u8,
            b.charge != subline_sysinfo::Charge::Discharging,
        )
    })
}

impl Greeter {
    /// The column on the login screen's display, `view`; `keys` is the top of the on-screen
    /// keyboard while it is up, which the clock gives way to first.
    fn layout(view: Rectangle<i32, Logical>, keys: Option<i32>, battery: bool) -> GreeterLayout {
        let u = view.size.w.min(view.size.h) as f64 / 100.0;
        let px = |v: f64| v.round() as i32;
        let margin = px(14.0 * u);
        let inner = if view.size.w > view.size.h {
            px(64.0 * u).min(view.size.w - margin)
        } else {
            view.size.w - margin
        };
        let x0 = view.loc.x + (view.size.w - inner) / 2;
        let row_h = px(7.0 * u).max(40);
        let dot = px(3.2 * u);
        let button_h = px(7.0 * u).max(44);
        let battery_h = row_h + inner / BATTERY_DOTS as i32 + px(2.0 * u);
        let rest = px(2.4 * u)
            + px(6.0 * u)
            + 2 * row_h
            + if battery { battery_h } else { 0 }
            + px(3.0 * u)
            + row_h
            + dot
            + px(9.0 * u)
            + button_h;
        let floor = keys.unwrap_or(view.loc.y + view.size.h) - px(4.0 * u);
        let top = view.loc.y + px(0.10 * view.size.h as f64).max(px(6.0 * u));
        // The clock and the date under it: seven pitches each.
        let clock_pitch = ((floor - top - rest) as f64 / 7.0 / (1.0 + DATE_SHARE) / u)
            .clamp(CLOCK_PITCH.1, CLOCK_PITCH.0)
            * u;
        let clock_pitch = clock_pitch
            .min(inner as f64 / crate::parts::numeral_size("00:00", 1.0).w.max(1) as f64);
        let clock_h = px(7.0 * clock_pitch);
        let date_h = px(7.0 * DATE_SHARE * clock_pitch);
        let top = top
            .min(floor - rest - clock_h - date_h)
            .max(view.loc.y + px(2.0 * u));

        let mut y = top + clock_h + px(2.4 * u);
        let date_top = y;
        y += date_h + px(6.0 * u);
        let mut row = |h: i32| {
            let r = Rectangle::new((x0, y).into(), (inner, h).into());
            y += h;
            r
        };
        let user = row(row_h);
        let session = row(row_h);
        let battery = battery.then(|| row(battery_h));
        y += px(3.0 * u);
        let password = Rectangle::new((x0, y).into(), (inner, row_h + dot + px(2.0 * u)).into());
        let dots = Rectangle::new((x0, y + row_h).into(), (inner, dot).into());
        y += row_h + dot;
        let note = y + px(3.0 * u);
        y += px(9.0 * u);
        let button = Rectangle::new((x0, y).into(), (inner, button_h).into());
        GreeterLayout {
            u,
            x0,
            inner,
            row_h,
            clock_pitch,
            clock_top: top,
            date_top,
            user,
            session,
            battery,
            password,
            dots,
            note,
            button,
        }
    }

    fn picker_panel(
        &self,
        view: Rectangle<i32, Logical>,
        layout: &GreeterLayout,
        keys: Option<i32>,
    ) -> Option<(Rectangle<i32, Logical>, usize, f64)> {
        let picker = self.picker.as_ref()?;
        let (row, count) = if picker.sessions {
            (layout.session, self.sessions.len())
        } else {
            (layout.user, self.users.len())
        };
        let pad = (2.0 * layout.u).round() as i32;
        let floor = keys.unwrap_or(view.loc.y + view.size.h) - pad;
        let room = (floor - view.loc.y - pad).max(layout.row_h);
        let h = (count as i32 * layout.row_h).min(room);
        let top = row.loc.y.min(floor - h).max(view.loc.y + pad);
        let panel = Rectangle::new((row.loc.x, top).into(), (row.size.w, h).into());
        Some((
            panel,
            count,
            (count as i32 * layout.row_h - h).max(0) as f64,
        ))
    }

    /// How far sideways the dots are thrown by a wrong password, in widths of a dot.
    fn shake(&self, now: Instant) -> f64 {
        let Some(at) = self.wrong else { return 0.0 };
        let t = crate::motion::timed(now.saturating_duration_since(at).as_secs_f64())
            / SHAKE.as_secs_f64();
        if t >= 1.0 {
            return 0.0;
        }
        (t * std::f64::consts::TAU * 3.0).sin() * (1.0 - t)
    }

    /// A finger on the display `cx` is.
    pub fn touch(
        &mut self,
        cx: &mut Cx,
        keys: Option<i32>,
        battery: bool,
        t_us: u64,
        event: TouchEvent,
    ) {
        let view = cx.viewport;
        let layout = Self::layout(view, keys, battery);
        if self.picker.is_some() {
            self.picker_touch(cx, view, &layout, keys, t_us, event);
            return;
        }
        let TouchEvent::Up { .. } = event else {
            if let TouchEvent::Down { x, y, .. } = event {
                self.pressed = Some(cx.at(x, y));
            }
            return;
        };
        let Some(pos) = self.pressed.take() else {
            return;
        };
        if self.stage != Stage::Idle {
            return;
        }
        let window = cx.config.velocity_window_us;
        if layout.user.to_f64().contains(pos) && self.users.len() > 1 {
            self.picker = Some(Picker::new(false, window));
        } else if layout.session.to_f64().contains(pos) && self.sessions.len() > 1 {
            self.picker = Some(Picker::new(true, window));
        } else if layout.button.to_f64().contains(pos) {
            if self.login() {
                cx.redraw();
            }
        } else if layout.password.to_f64().contains(pos) {
            cx.fx.push(Fx::OskShow);
        }
        cx.redraw();
    }

    /// The wheel over an open list of users or sessions goes along it, within its ends.
    pub fn wheel(
        &mut self,
        cx: &mut Cx,
        keys: Option<i32>,
        battery: bool,
        delta: Point<f64, Logical>,
    ) {
        let view = cx.viewport;
        let layout = Self::layout(view, keys, battery);
        let Some((_, _, max)) = self.picker_panel(view, &layout, keys) else {
            return;
        };
        let Some(picker) = &mut self.picker else {
            return;
        };
        let target = (picker.scroll.slide.target + delta.y).clamp(0.0, max);
        picker
            .scroll
            .slide
            .aim(target, Instant::now(), cx.config.spring_omega);
        cx.redraw();
    }

    fn picker_touch(
        &mut self,
        cx: &mut Cx,
        view: Rectangle<i32, Logical>,
        layout: &GreeterLayout,
        keys: Option<i32>,
        t_us: u64,
        event: TouchEvent,
    ) {
        let panel = self.picker_panel(view, layout, keys);
        let row_h = layout.row_h as f64;
        let (threshold, gliding) = (cx.mm(cx.config.move_threshold_mm), cx.mm(10.0));
        let pos = match event {
            TouchEvent::Down { x, y, .. } | TouchEvent::Motion { x, y, .. } => Some(cx.at(x, y)),
            _ => None,
        };
        let now = Instant::now();
        let config = cx.config;
        let Some(picker) = &mut self.picker else {
            return;
        };
        match (event, pos, panel) {
            (TouchEvent::Down { .. }, Some(pos), _) => {
                self.pressed = Some(pos);
                let (_, glide) = picker.scroll.grab(now, gliding);
                picker.drag = Some((pos.y, glide));
                picker.velocity = VelocityTracker::new(config.velocity_window_us);
            }
            (TouchEvent::Motion { .. }, Some(pos), Some((_, _, max))) => {
                if let (Some((last, moved)), Some(start)) = (picker.drag, self.pressed) {
                    let moved = moved || (pos.y - start.y).abs() > threshold;
                    if moved {
                        let raw = picker.scroll.value(now) - (pos.y - last);
                        picker.velocity.push(t_us, raw);
                        picker.scroll.fit(0.0, max, 0.0).drag(raw);
                    }
                    picker.drag = Some((pos.y, moved));
                }
            }
            (TouchEvent::Up { .. }, _, Some((rect, count, max))) => {
                let moved = picker.drag.take().is_some_and(|d| d.1);
                let Some(pos) = self.pressed.take() else {
                    return;
                };
                if moved {
                    picker.scroll.fit(0.0, max, 0.0).release(
                        picker.velocity.velocity(),
                        now,
                        config,
                    );
                    cx.redraw();
                    return;
                }
                if rect.to_f64().contains(pos) {
                    let index =
                        ((pos.y - rect.loc.y as f64 + picker.scroll.value(now)) / row_h) as usize;
                    if index < count {
                        if picker.sessions {
                            self.session = index
                        } else {
                            self.user = index
                        }
                    }
                }
                self.picker = None;
            }
            _ => {}
        }
        cx.redraw();
    }

    pub fn tick(&mut self, now: Instant) {
        if let Some(picker) = &mut self.picker {
            picker.scroll.slide.settled(now, SETTLED_PX);
        }
    }

    pub fn animating(&self) -> bool {
        self.picker
            .as_ref()
            .is_some_and(|p| p.scroll.slide.is_springing())
            || self.shake(Instant::now()) != 0.0
    }

    /// Asks greetd for a session for the user picked; false if one is under way already.
    pub fn login(&mut self) -> bool {
        if self.stage != Stage::Idle {
            return false;
        }
        let Some(greetd) = &self.greetd else {
            return false;
        };
        self.message = None;
        self.stage = Stage::Authenticating { answered: false };
        greetd.request(Request::CreateSession {
            username: self.users[self.user].clone(),
        });
        true
    }

    /// The login screen on the display `cx` is, `typed` characters into the password.
    pub fn render<R>(
        &mut self,
        cx: &Cx,
        draw: &mut Draw<R>,
        keys: Option<i32>,
        typed: usize,
        battery: Option<(u8, bool)>,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let Draw {
            renderer,
            paint,
            icons,
            scale,
        } = draw;
        let (renderer, scale) = (&mut **renderer, *scale);
        let view = cx.viewport;
        let l = Self::layout(view, keys, battery.is_some());
        let (u, x0, right) = (l.u, l.x0, l.x0 + l.inner);
        let px = |v: f64| v.round() as i32;
        let p = pal();
        let busy = self.stage != Stage::Idle;
        let (label_size, value_size) = ((2.2 * u) as f32, (2.6 * u) as f32);
        let mut items: Items = Vec::new();
        let text = |text: String, size: f32, color: [u8; 4], x: i32, mid: i32, align: Align| {
            (
                Item::Text {
                    text,
                    size,
                    color,
                    x,
                    mid,
                    align,
                },
                1.0,
            )
        };

        let now = crate::time::now();
        if crate::parts::figured() {
            items.push((
                Item::Figures {
                    text: crate::time::clock(),
                    pitch: l.clock_pitch,
                    color: p.lit,
                    x: x0,
                    top: l.clock_top,
                    align: Align::Left,
                },
                1.0,
            ));
            items.push((
                Item::Numeral {
                    text: short_date(now.weekday, now.day, now.month),
                    pitch: DATE_SHARE * l.clock_pitch,
                    color: p.faint,
                    x: x0,
                    top: l.date_top,
                    align: Align::Left,
                },
                1.0,
            ));
        } else {
            let size = 5.6 * l.clock_pitch;
            items.push(text(
                crate::time::clock(),
                size as f32,
                p.white,
                x0,
                l.clock_top + px(size * 1.25 / 2.0),
                Align::Left,
            ));
            items.push(text(
                crate::time::date(),
                label_size,
                p.faint,
                x0,
                l.date_top + px(DATE_SHARE * l.clock_pitch * 3.5),
                Align::Left,
            ));
        }

        let mid = |r: Rectangle<i32, Logical>| r.loc.y + l.row_h / 2;
        let more = |n: usize| if n > 1 { " ▾" } else { "" };
        for (rect, label, value) in [
            (
                l.user,
                tr!("greeter-user"),
                format!("{}{}", self.users[self.user], more(self.users.len())),
            ),
            (
                l.session,
                tr!("greeter-session-label"),
                format!(
                    "{}{}",
                    self.sessions[self.session].0,
                    more(self.sessions.len())
                ),
            ),
        ] {
            items.push(text(
                label.to_uppercase(),
                label_size,
                p.faint,
                x0,
                mid(rect),
                Align::Left,
            ));
            items.push(text(
                value,
                value_size,
                p.white,
                right,
                mid(rect),
                Align::Right,
            ));
        }
        if let (Some(rect), Some((percent, charging))) = (l.battery, battery) {
            items.push(text(
                tr!("lock-battery").to_uppercase(),
                label_size,
                p.faint,
                x0,
                mid(rect),
                Align::Left,
            ));
            let value = percent.to_string();
            let pitch = 0.5 * u;
            let top = mid(rect) - crate::parts::numeral_size(&value, pitch).h / 2;
            items.push((
                Item::Figures {
                    text: value,
                    pitch,
                    color: p.lit,
                    x: right,
                    top,
                    align: Align::Right,
                },
                1.0,
            ));
            let pitch = l.inner / BATTERY_DOTS as i32;
            let lit = ((percent as usize * BATTERY_DOTS + 50) / 100).min(BATTERY_DOTS);
            let color = if percent <= LOW && !charging {
                p.red
            } else {
                p.lit
            };
            let dots = Rectangle::new(
                (
                    x0 + (l.inner - pitch * BATTERY_DOTS as i32) / 2,
                    rect.loc.y + l.row_h,
                )
                    .into(),
                (pitch * BATTERY_DOTS as i32, pitch).into(),
            );
            items.push((
                Item::Dots {
                    rect: dots,
                    colors: (0..BATTERY_DOTS)
                        .map(|i| if i < lit { color } else { p.unlit })
                        .collect(),
                },
                1.0,
            ));
        }

        items.push(text(
            tr!("lock-password").to_uppercase(),
            label_size,
            p.faint,
            x0,
            mid(l.password),
            Align::Left,
        ));
        let (dot, gap) = (l.dots.size.h, px(2.6 * u));
        let fits = ((l.inner + gap) / (dot + gap)).max(1) as usize;
        let shown = typed.max(6).min(fits);
        let lit = typed.min(shown);
        let colors = (0..shown)
            .map(|i| {
                if i < lit {
                    p.lit
                } else if i == lit && !busy {
                    p.accent
                } else {
                    p.unlit
                }
            })
            .collect();
        let shake = px(self.shake(cx.frame) * 1.5 * dot as f64);
        items.push((
            Item::Dots {
                rect: Rectangle::new(
                    (x0 + shake, l.dots.loc.y).into(),
                    (shown as i32 * (dot + gap), dot).into(),
                ),
                colors,
            },
            1.0,
        ));
        let note = match (&self.message, busy) {
            (_, true) => Some((tr!("greeter-checking"), p.faint)),
            (Some(message), false) => Some((message.clone(), role(Role::GreeterWarn))),
            (None, false) => None,
        };
        if let Some((note, color)) = note {
            items.push(text(note, label_size, color, x0, l.note, Align::Left));
        }

        let b = l.button;
        items.push(text(
            tr!("greeter-log-in").to_uppercase(),
            (2.4 * u) as f32,
            if busy { p.faint } else { p.ground },
            b.loc.x + b.size.w / 2,
            b.loc.y + b.size.h / 2,
            Align::Centre,
        ));
        items.push((
            Item::Bar {
                rect: b,
                color: if busy { role(Role::GreeterBusy) } else { p.lit },
            },
            1.0,
        ));
        items.push((
            Item::Solid {
                rect: view,
                color: role(Role::GreeterBg),
            },
            1.0,
        ));

        let mut elements = Vec::new();
        let frame = cx.frame;
        let picker = self.picker.as_ref().map(|picker| {
            let names: Vec<String> = if picker.sessions {
                self.sessions.iter().map(|s| s.0.clone()).collect()
            } else {
                self.users.clone()
            };
            (
                picker.scroll.value(frame),
                names,
                if picker.sessions {
                    self.session
                } else {
                    self.user
                },
            )
        });
        if let (Some((offset, names, chosen)), Some((panel, ..))) =
            (picker, self.picker_panel(view, &l, keys))
        {
            let radius = (1.4 * u).round() as i32;
            for (i, name) in names.iter().enumerate() {
                let y = panel.loc.y + i as i32 * l.row_h - offset.round() as i32;
                if y < panel.loc.y || y + l.row_h > panel.loc.y + panel.size.h {
                    continue;
                }
                let row = Rectangle::<i32, Logical>::new(
                    (panel.loc.x, y).into(),
                    (panel.size.w, l.row_h).into(),
                );
                let label = paint.label(
                    name,
                    value_size,
                    if i == chosen { p.white } else { p.faint },
                    scale,
                );
                let loc = Point::from((
                    row.loc.x + (row.size.w - label.size.w) / 2,
                    row.loc.y + (row.size.h - label.size.h) / 2,
                ));
                elements.extend(label.shell(renderer, loc, scale, 1.0));
                if i == chosen {
                    let mark = Rectangle::<i32, Logical>::new(
                        (row.loc.x + 6, row.loc.y + 4).into(),
                        (row.size.w - 12, row.size.h - 8).into(),
                    );
                    elements.extend(
                        paint
                            .rounded(mark.size, radius, p.accent, scale)
                            .shell(renderer, mark.loc, scale, 1.0),
                    );
                }
            }
            elements.extend(crate::parts::card(
                paint,
                renderer,
                panel,
                radius + 4,
                role(Role::GreeterPicker),
                scale,
                1.0,
            ));
        }
        let mut none = |_: &mut R, _: Rectangle<i32, Logical>, _: f32| None;
        let mut tools = draw::Tools {
            paint,
            icons,
            solids: &mut self.solids,
            wallpaper: &mut none,
        };
        elements.extend(draw::elements(items, &mut tools, renderer, scale));
        elements
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_log_in_and_system_accounts_do_not() {
        assert!(is_login(1000, "/bin/bash"));
        assert!(is_login(1001, "/run/current-system/sw/bin/zsh"));
        assert!(!is_login(999, "/bin/bash"));
        assert!(!is_login(65534, "/bin/sh"));
        assert!(!is_login(1002, "/usr/sbin/nologin"));
        assert!(!is_login(1003, "/run/current-system/sw/bin/nologin"));
        assert!(!is_login(1004, "/bin/false"));
    }
}
