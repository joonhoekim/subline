//! The login screen (11장): subline run by greetd as its greeter. Clock and date above a card
//! with the user, the password, the session and a login button; the OSK stays up, the physical
//! keyboard works too, and the screen turns with the accelerometer like any subline session.

use std::{collections::HashMap, fs, path::PathBuf};

use smithay::{
    backend::renderer::{
        ImportAll, ImportMem, Renderer,
        element::{
            Kind,
            solid::{SolidColorBuffer, SolidColorRenderElement},
        },
    },
    utils::{Logical, Point, Rectangle},
};
use subline_gesture::TouchEvent;

use crate::{
    field::Field,
    greetd::{Greetd, Request, Response},
    render::ShellElement,
    state::Subline,
    text::Label,
};

const CARD_W: i32 = 420;
const ROW_H: i32 = 52;
const GAP: i32 = 12;
const PAD: i32 = 20;
const RADIUS: i32 = 14;
const FONT: f32 = 17.0;
const CLOCK_FONT: f32 = 56.0;
const DATE_FONT: f32 = 18.0;
const BACKDROP: [f32; 4] = [0.07, 0.08, 0.09, 1.0];
const CARD: [u8; 4] = [33, 36, 41, 255];
const FIELD: [u8; 4] = [52, 55, 62, 255];
const BUTTON: [u8; 4] = [53, 132, 228, 255];
const BUTTON_BUSY: [u8; 4] = [70, 90, 120, 255];
const WHITE: [u8; 4] = [235, 235, 235, 255];
const DIM: [u8; 4] = [150, 150, 150, 255];
const WARN: [u8; 4] = [240, 140, 120, 255];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Idle,
    /// create_session sent; the password goes with the first prompt.
    Authenticating { answered: bool },
    Starting,
    /// A failed attempt is being cancelled.
    Cancelling,
}

pub struct Greeter {
    greetd: Option<Greetd>,
    users: Vec<String>,
    user: usize,
    /// (name, command) from the Wayland session entries.
    sessions: Vec<(String, String)>,
    session: usize,
    stage: Stage,
    message: Option<String>,
    labels: HashMap<(String, u32, [u8; 4]), Option<Label>>,
    shapes: Vec<Option<Label>>,
    backdrop: Option<SolidColorBuffer>,
}

struct Layout {
    card: Rectangle<i32, Logical>,
    user: Rectangle<i32, Logical>,
    password: Rectangle<i32, Logical>,
    session: Rectangle<i32, Logical>,
    button: Rectangle<i32, Logical>,
    clock: Point<i32, Logical>,
}

impl Greeter {
    pub fn new(handle: &smithay::reexports::calloop::LoopHandle<'static, Subline>) -> Self {
        let greetd = Greetd::connect(handle).map_err(|err| tracing::warn!(%err, "greetd")).ok();
        let users = users();
        let sessions = sessions();
        let (last_user, last_session) = remembered();
        let user = users.iter().position(|u| Some(u) == last_user.as_ref()).unwrap_or(0);
        let session = sessions
            .iter()
            .position(|s| Some(&s.0) == last_session.as_ref())
            .or_else(|| sessions.iter().position(|s| s.0 == "subline"))
            .unwrap_or(0);
        let message = greetd.is_none().then(|| "greetd에 연결하지 못했습니다".to_owned());
        Self {
            greetd,
            users,
            user,
            sessions,
            session,
            stage: Stage::Idle,
            message,
            labels: HashMap::new(),
            shapes: Vec::new(),
            backdrop: None,
        }
    }
}

/// Accounts a person logs into: uid 1000 and up with a real shell.
fn users() -> Vec<String> {
    let passwd = fs::read_to_string("/etc/passwd").unwrap_or_default();
    let users: Vec<String> = passwd
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split(':').collect();
            let uid: u32 = f.get(2)?.parse().ok()?;
            let shell = f.get(6)?;
            ((1000..60000).contains(&uid) && !shell.ends_with("nologin") && !shell.ends_with("false")).then(|| f[0].to_owned())
        })
        .collect();
    if users.is_empty() { vec!["root".to_owned()] } else { users }
}

/// The Wayland sessions on offer, by name.
fn sessions() -> Vec<(String, String)> {
    let mut sessions: Vec<(String, String)> = fs::read_dir("/usr/share/wayland-sessions")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let name = crate::icons::desktop_key(&path, "Name")?;
            let exec = crate::icons::desktop_key(&path, "Exec")?;
            Some((name, exec))
        })
        .collect();
    sessions.sort();
    sessions.dedup_by(|a, b| a.0 == b.0);
    if sessions.is_empty() {
        sessions.push(("subline".to_owned(), "subline-session".to_owned()));
    }
    sessions
}

fn state_file() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/tmp".into());
    home.join(".local/state/subline/greeter")
}

/// The user and session chosen last time.
fn remembered() -> (Option<String>, Option<String>) {
    let text = fs::read_to_string(state_file()).unwrap_or_default();
    let mut lines = text.lines().map(str::to_owned);
    (lines.next(), lines.next())
}

impl Subline {
    pub fn greeter_start(&mut self) {
        self.greeter = Some(Greeter::new(&self.loop_handle));
        self.field = Some(Field::new(true));
        self.osk_toggle_manual(false);
    }

    fn greeter_layout(&self) -> Option<Layout> {
        let view = self.space.outputs().next().and_then(|o| self.space.output_geometry(o))?;
        let w = CARD_W.min(view.size.w - 2 * PAD);
        let h = 2 * PAD + 4 * ROW_H + 3 * GAP;
        // Above the keyboard, whatever the orientation.
        let floor = self.osk_rect().map_or(view.loc.y + view.size.h, |(_, r)| r.loc.y) - PAD;
        let clock_h = 120;
        let top = (view.loc.y + clock_h + (floor - view.loc.y - clock_h - h) / 2).max(view.loc.y + clock_h);
        let card = Rectangle::new((view.loc.x + (view.size.w - w) / 2, top).into(), (w, h).into());
        let row = |i: i32| Rectangle::new((card.loc.x + PAD, card.loc.y + PAD + i * (ROW_H + GAP)).into(), (w - 2 * PAD, ROW_H).into());
        let clock = Point::from((view.loc.x + view.size.w / 2, (top - clock_h).max(view.loc.y) + 16));
        Some(Layout { card, user: row(0), password: row(1), session: row(2), button: row(3), clock })
    }

    /// Touches not on the keyboard: rows to tap.
    pub fn greeter_touch(&mut self, event: TouchEvent) {
        let TouchEvent::Up { .. } = event else {
            if let TouchEvent::Down { x, y, .. } = event {
                self.greeter_pressed = self.denormalized(x, y);
            }
            return;
        };
        let (Some(pos), Some(layout)) = (self.greeter_pressed.take(), self.greeter_layout()) else { return };
        let Some(greeter) = &mut self.greeter else { return };
        if greeter.stage != Stage::Idle {
            return;
        }
        if layout.user.to_f64().contains(pos) {
            greeter.user = (greeter.user + 1) % greeter.users.len();
        } else if layout.session.to_f64().contains(pos) {
            greeter.session = (greeter.session + 1) % greeter.sessions.len();
        } else if layout.button.to_f64().contains(pos) {
            self.greeter_login();
        } else if layout.password.to_f64().contains(pos) {
            self.osk_show();
        }
        self.request_redraw();
    }

    /// Enter in the password field logs in like the button.
    pub fn greeter_check_submit(&mut self) {
        if self.field.as_ref().is_some_and(|f| f.submitted) {
            if let Some(field) = &mut self.field {
                field.submitted = false;
            }
            self.greeter_login();
        }
    }

    fn greeter_login(&mut self) {
        let Some(greeter) = &mut self.greeter else { return };
        if greeter.stage != Stage::Idle {
            return;
        }
        let Some(greetd) = &greeter.greetd else { return };
        greeter.message = None;
        greeter.stage = Stage::Authenticating { answered: false };
        greetd.request(Request::CreateSession { username: greeter.users[greeter.user].clone() });
        self.request_redraw();
    }

    pub fn greetd_response(&mut self, response: std::io::Result<Response>) {
        tracing::debug!(?response, "greetd");
        let password = self.field.as_ref().map(|f| f.text.clone()).unwrap_or_default();
        let Some(greeter) = &mut self.greeter else { return };
        let Some(greetd) = &greeter.greetd else { return };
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
                greeter.message = Some(format!("greetd 오류: {err}"));
                greeter.stage = Stage::Idle;
            }
            (Stage::Authenticating { answered: false }, Ok(Response::AuthMessage { info: false, .. })) => {
                greeter.stage = Stage::Authenticating { answered: true };
                greetd.request(Request::PostAuthMessageResponse { response: Some(password) });
            }
            (Stage::Authenticating { .. }, Ok(Response::AuthMessage { info: true, message, .. })) => {
                greeter.message = Some(message);
                greetd.request(Request::PostAuthMessageResponse { response: None });
            }
            // A second prompt (another factor) is beyond this screen.
            (Stage::Authenticating { answered: true }, Ok(Response::AuthMessage { message, .. })) => fail(greeter, message),
            (Stage::Authenticating { .. }, Ok(Response::Success)) => {
                greeter.stage = Stage::Starting;
                let (_, exec) = &greeter.sessions[greeter.session];
                greetd.request(Request::StartSession { cmd: vec!["/bin/sh".into(), "-c".into(), exec.clone()], env: vec![] });
            }
            (Stage::Starting, Ok(Response::Success)) => {
                let file = state_file();
                if let Some(dir) = file.parent() {
                    let _ = fs::create_dir_all(dir);
                }
                let _ = fs::write(&file, format!("{}\n{}\n", greeter.users[greeter.user], greeter.sessions[greeter.session].0));
                // greetd starts the session once its greeter is gone.
                self.loop_signal.stop();
                return;
            }
            (_, Ok(Response::Error { auth, description })) => {
                let message = if auth { "비밀번호가 맞지 않습니다".to_owned() } else { description };
                fail(greeter, message);
            }
            (_, Ok(other)) => tracing::debug!(?other, "greetd: unexpected"),
        }
        if self.greeter.as_ref().is_some_and(|g| g.stage == Stage::Cancelling || g.stage == Stage::Idle) && self.greeter.as_ref().and_then(|g| g.message.as_ref()).is_some() {
            if let Some(field) = &mut self.field {
                field.text.clear();
            }
        }
        self.request_redraw();
    }

    pub fn greeter_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let (Some(view), Some(layout)) = (self.space.outputs().next().and_then(|o| self.space.output_geometry(o)), self.greeter_layout()) else {
            return Vec::new();
        };
        let shown = self.field.as_ref().map(Field::shown).unwrap_or_default();
        let Some(greeter) = &mut self.greeter else { return Vec::new() };
        let busy = greeter.stage != Stage::Idle;

        // (text, size, color, anchor, centered)
        let mut texts: Vec<(String, f32, [u8; 4], Point<i32, Logical>, bool)> = vec![
            (crate::strip::clock(), CLOCK_FONT, WHITE, layout.clock, true),
            (crate::home::date(), DATE_FONT, DIM, layout.clock + Point::from((0, 76)), true),
        ];
        let mid = |r: Rectangle<i32, Logical>| Point::from((r.loc.x + r.size.w / 2, r.loc.y + r.size.h / 2));
        let left = |r: Rectangle<i32, Logical>| Point::from((r.loc.x + 16, r.loc.y + r.size.h / 2));
        texts.push((greeter.users[greeter.user].clone(), FONT + 2.0, WHITE, mid(layout.user), true));
        let (password, color) = if shown.is_empty() { ("비밀번호".to_owned(), DIM) } else { (shown, WHITE) };
        texts.push((password, FONT, color, left(layout.password), false));
        texts.push((format!("세션: {}", greeter.sessions[greeter.session].0), FONT, DIM, mid(layout.session), true));
        texts.push((if busy { "확인 중…" } else { "로그인" }.to_owned(), FONT, WHITE, mid(layout.button), true));
        if let Some(message) = &greeter.message {
            texts.push((message.clone(), FONT - 2.0, WARN, Point::from((mid(layout.card).x, layout.card.loc.y + layout.card.size.h + 22)), true));
        }

        let mut elements = Vec::new();
        for (text, size, color, anchor, centered) in texts {
            let slot = greeter.labels.entry((text.clone(), size as u32, color)).or_default();
            self.strip.text_mut().label(slot, &text, size, color, scale);
            let label = slot.as_ref().unwrap();
            let x = if centered { anchor.x - label.size.w / 2 } else { anchor.x };
            let y = if size == CLOCK_FONT || size == DATE_FONT { anchor.y } else { anchor.y - label.size.h / 2 };
            elements.extend(label.element(renderer, (x, y).into(), scale, 1.0).map(ShellElement::Memory));
        }
        let shapes = [
            (layout.button, if busy { BUTTON_BUSY } else { BUTTON }),
            (layout.session, FIELD),
            (layout.password, FIELD),
            (layout.user, CARD),
            (layout.card, CARD),
        ];
        greeter.shapes.resize_with(shapes.len(), || None);
        for ((rect, color), slot) in shapes.into_iter().zip(greeter.shapes.iter_mut()) {
            crate::text::rounded(slot, rect.size, if rect == layout.card { RADIUS + 6 } else { RADIUS }, color, scale);
            elements.extend(slot.as_ref().unwrap().element(renderer, rect.loc, scale, 1.0).map(ShellElement::Memory));
        }
        let backdrop = greeter.backdrop.get_or_insert_with(|| SolidColorBuffer::new((1, 1), BACKDROP));
        backdrop.update(view.size, BACKDROP);
        elements.push(ShellElement::Solid(SolidColorRenderElement::from_buffer(
            backdrop,
            view.loc.to_physical_precise_round(scale),
            scale,
            1.0,
            Kind::Unspecified,
        )));
        elements
    }
}
