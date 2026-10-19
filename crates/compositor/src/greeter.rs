//! Login screen: subline run as greetd's greeter.

use std::{fs, path::PathBuf, time::Instant};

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
use subline_gesture::{TouchEvent, VelocityTracker};
use subline_i18n::tr;

use crate::look::{Look, Role, pal, role, role_f32};
use crate::{
    field::{Field, Purpose},
    greetd::{Greetd, Request, Response},
    motion::{SETTLED_PX, Scroller},
    render::ShellElement,
    state::Subline,
    surfaces::{Cx, Draw, Fx, Here},
};

const CARD_W: i32 = 420;
const ROW_H: i32 = 52;
const GAP: i32 = 12;
const PAD: i32 = 20;
const RADIUS: i32 = 14;
const FONT: f32 = 17.0;
const CLOCK_FONT: f32 = 56.0;
const DATE_FONT: f32 = 18.0;
/// The clock's figures, where the look draws numbers so: about as tall as its font.
const CLOCK_PITCH: f64 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Idle,
    /// create_session sent; the password goes with the first prompt.
    Authenticating { answered: bool },
    Starting,
    Cancelling,
}

pub struct Greeter {
    greetd: Option<Greetd>,
    users: Vec<String>,
    user: usize,
    sessions: Vec<(String, String)>,
    session: usize,
    stage: Stage,
    message: Option<String>,
    backdrop: Option<SolidColorBuffer>,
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
        Self { sessions, scroll: Scroller::default(), drag: None, velocity: VelocityTracker::new(window_us) }
    }
}

struct GreeterLayout {
    card: Rectangle<i32, Logical>,
    user: Rectangle<i32, Logical>,
    password: Rectangle<i32, Logical>,
    session: Rectangle<i32, Logical>,
    button: Rectangle<i32, Logical>,
    clock: Point<i32, Logical>,
}

impl Greeter {
    pub fn new(handle: &smithay::reexports::calloop::LoopHandle<'static, crate::state::State>) -> Self {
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
            backdrop: None,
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
            let name = std::ffi::CStr::from_ptr((*pw).pw_name).to_string_lossy().into_owned();
            let shell = if (*pw).pw_shell.is_null() { String::new() } else { std::ffi::CStr::from_ptr((*pw).pw_shell).to_string_lossy().into_owned() };
            if is_login((*pw).pw_uid, &shell) && !users.contains(&name) {
                users.push(name);
            }
        }
        libc::endpwent();
    }
    if users.is_empty() { vec!["root".to_owned()] } else { users }
}

fn is_login(uid: u32, shell: &str) -> bool {
    (1000..60000).contains(&uid) && !shell.ends_with("nologin") && !shell.ends_with("false")
}

/// The wayland session entries of every data directory.
fn sessions() -> Vec<(String, String)> {
    let mut sessions: Vec<(String, String)> = crate::desktop::files_in(&crate::desktop::system_data_dirs(), "wayland-sessions", "desktop")
        .into_iter()
        .filter_map(|path| {
            let entry = crate::desktop::Entry::read(&path)?;
            Some((entry.get("Name")?.to_owned(), entry.get("Exec")?.to_owned()))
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
        self.osk_toggle_manual(false);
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
        self.osk_rect().filter(|_| self.osk_shown() == Some(here.display)).map(|(_, r)| r.loc.y)
    }

    /// The login screen as drawn on display `here`; every display shows it.
    pub fn greeter_elements<R>(&mut self, here: &Here, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let keys = self.greeter_keys(here);
        let password = self.field.as_ref().map(Field::shown).unwrap_or_default();
        self.parts(here, |p| match &mut p.greeter {
            Some(greeter) => greeter.render(&p.cx, &mut crate::surfaces::draw!(p, renderer, scale), keys, password),
            None => Vec::new(),
        })
    }

    /// A finger on display `here` while the login screen is up.
    pub fn greeter_touch(&mut self, here: &Here, t_us: u64, event: TouchEvent) {
        let keys = self.greeter_keys(here);
        let picked = self.parts(here, |p| {
            let greeter = p.greeter.as_mut()?;
            let was = greeter.user;
            greeter.touch(&mut p.cx, keys, t_us, event);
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
                greeter.message = Some(tr!("greeter-error", error = err.to_string()));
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
                let message = if auth { tr!("greeter-wrong-password") } else { description };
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
}

impl Greeter {
    /// The card and its rows on the login screen's display, `view`; `keys` is the top of the
    /// on-screen keyboard while it is up.
    fn layout(view: Rectangle<i32, Logical>, keys: Option<i32>) -> GreeterLayout {
        let w = CARD_W.min(view.size.w - 2 * PAD);
        let h = 2 * PAD + 4 * ROW_H + 3 * GAP;
        let floor = keys.unwrap_or(view.loc.y + view.size.h) - PAD;
        let clock_h = 120;
        let top = (view.loc.y + clock_h + (floor - view.loc.y - clock_h - h) / 2).max(view.loc.y + clock_h);
        let card = Rectangle::new((view.loc.x + (view.size.w - w) / 2, top).into(), (w, h).into());
        let row = |i: i32| Rectangle::new((card.loc.x + PAD, card.loc.y + PAD + i * (ROW_H + GAP)).into(), (w - 2 * PAD, ROW_H).into());
        let clock = Point::from((view.loc.x + view.size.w / 2, (top - clock_h).max(view.loc.y) + 16));
        GreeterLayout { card, user: row(0), password: row(1), session: row(2), button: row(3), clock }
    }

    fn picker_panel(&self, view: Rectangle<i32, Logical>, keys: Option<i32>) -> Option<(Rectangle<i32, Logical>, usize, f64)> {
        let layout = Self::layout(view, keys);
        let picker = self.picker.as_ref()?;
        let (row, count) = if picker.sessions { (layout.session, self.sessions.len()) } else { (layout.user, self.users.len()) };
        let floor = keys.unwrap_or(view.loc.y + view.size.h) - PAD;
        let room = (floor - view.loc.y - PAD).max(ROW_H);
        let h = (count as i32 * ROW_H).min(room);
        let top = row.loc.y.min(floor - h).max(view.loc.y + PAD);
        let panel = Rectangle::new((row.loc.x, top).into(), (row.size.w, h).into());
        Some((panel, count, (count as i32 * ROW_H - h).max(0) as f64))
    }

    /// A finger on the display `cx` is.
    pub fn touch(&mut self, cx: &mut Cx, keys: Option<i32>, t_us: u64, event: TouchEvent) {
        let view = cx.viewport;
        if self.picker.is_some() {
            self.picker_touch(cx, view, keys, t_us, event);
            return;
        }
        let TouchEvent::Up { .. } = event else {
            if let TouchEvent::Down { x, y, .. } = event {
                self.pressed = Some(cx.at(x, y));
            }
            return;
        };
        let Some(pos) = self.pressed.take() else { return };
        let layout = Self::layout(view, keys);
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

    fn picker_touch(&mut self, cx: &mut Cx, view: Rectangle<i32, Logical>, keys: Option<i32>, t_us: u64, event: TouchEvent) {
        let panel = self.picker_panel(view, keys);
        let (threshold, gliding) = (cx.mm(cx.config.move_threshold_mm), cx.mm(10.0));
        let pos = match event {
            TouchEvent::Down { x, y, .. } | TouchEvent::Motion { x, y, .. } => Some(cx.at(x, y)),
            _ => None,
        };
        let now = Instant::now();
        let config = cx.config;
        let Some(picker) = &mut self.picker else { return };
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
                let Some(pos) = self.pressed.take() else { return };
                if moved {
                    picker.scroll.fit(0.0, max, 0.0).release(picker.velocity.velocity(), now, config);
                    cx.redraw();
                    return;
                }
                if rect.to_f64().contains(pos) {
                    let index = ((pos.y - rect.loc.y as f64 + picker.scroll.value(now)) / ROW_H as f64) as usize;
                    if index < count {
                        if picker.sessions { self.session = index } else { self.user = index }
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
        self.picker.as_ref().is_some_and(|p| p.scroll.slide.is_springing())
    }

    /// Asks greetd for a session for the user picked; false if one is under way already.
    pub fn login(&mut self) -> bool {
        if self.stage != Stage::Idle {
            return false;
        }
        let Some(greetd) = &self.greetd else { return false };
        self.message = None;
        self.stage = Stage::Authenticating { answered: false };
        greetd.request(Request::CreateSession { username: self.users[self.user].clone() });
        true
    }

    /// The login screen on the display `cx` is; `password` as the field shows it.
    pub fn render<R>(&mut self, cx: &Cx, draw: &mut Draw<R>, keys: Option<i32>, password: String) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let Draw { renderer, paint, scale, .. } = draw;
        let (renderer, scale) = (&mut **renderer, *scale);
        let view = cx.viewport;
        let layout = Self::layout(view, keys);
        let busy = self.stage != Stage::Idle;

        let mut elements = Vec::new();
        // (text, size, color, anchor, centered)
        let mut texts: Vec<(String, f32, [u8; 4], Point<i32, Logical>, bool)> = vec![(crate::time::date(), DATE_FONT, pal().faint, layout.clock + Point::from((0, 76)), true)];
        if crate::parts::figured() {
            let clock = crate::time::clock();
            let size = crate::parts::numeral_size(&clock, CLOCK_PITCH);
            let at = Point::from((layout.clock.x - size.w / 2, layout.clock.y + 4));
            elements.extend(crate::parts::numeral(paint, renderer, &clock, CLOCK_PITCH, pal().lit, at, scale, 1.0));
        } else {
            texts.push((crate::time::clock(), CLOCK_FONT, pal().white, layout.clock, true));
        }
        let mid = |r: Rectangle<i32, Logical>| Point::from((r.loc.x + r.size.w / 2, r.loc.y + r.size.h / 2));
        let left = |r: Rectangle<i32, Logical>| Point::from((r.loc.x + 16, r.loc.y + r.size.h / 2));
        texts.push((self.users[self.user].clone(), FONT + 2.0, pal().white, mid(layout.user), true));
        let (password, color) = if password.is_empty() { (tr!("greeter-password"), pal().faint) } else { (password, pal().white) };
        texts.push((password, FONT, color, left(layout.password), false));
        texts.push((tr!("greeter-session", session = self.sessions[self.session].0.as_str()), FONT, pal().faint, mid(layout.session), true));
        texts.push((if busy { tr!("greeter-checking") } else { tr!("greeter-log-in") }, FONT, pal().white, mid(layout.button), true));
        if let Some(message) = &self.message {
            texts.push((message.clone(), FONT - 2.0, role(Role::GreeterWarn), Point::from((mid(layout.card).x, layout.card.loc.y + layout.card.size.h + 22)), true));
        }

        let card = layout.card;
        let frame = cx.frame;
        let picker = self.picker.as_ref().map(|p| {
            let names: Vec<String> = if p.sessions { self.sessions.iter().map(|s| s.0.clone()).collect() } else { self.users.clone() };
            (p.scroll.value(frame), names, if p.sessions { self.session } else { self.user })
        });
        if let (Some((offset, names, chosen)), Some((panel, ..))) = (picker, self.picker_panel(view, keys)) {
            for (i, name) in names.iter().enumerate() {
                let y = panel.loc.y + i as i32 * ROW_H - offset.round() as i32;
                if y < panel.loc.y || y + ROW_H > panel.loc.y + panel.size.h {
                    continue;
                }
                let row = Rectangle::<i32, Logical>::new((panel.loc.x, y).into(), (panel.size.w, ROW_H).into());
                let label = paint.label(name, FONT, if i == chosen { pal().white } else { pal().faint }, scale);
                let loc = Point::from((row.loc.x + (row.size.w - label.size.w) / 2, row.loc.y + (row.size.h - label.size.h) / 2));
                elements.extend(label.shell(renderer, loc, scale, 1.0));
                if i == chosen {
                    let mark = Rectangle::<i32, Logical>::new((row.loc.x + 6, row.loc.y + 4).into(), (row.size.w - 12, row.size.h - 8).into());
                    elements.extend(paint.rounded(mark.size, RADIUS - 4, pal().accent, scale).shell(renderer, mark.loc, scale, 1.0));
                }
            }
            elements.extend(crate::parts::card(paint, renderer, panel, RADIUS, role(Role::GreeterPicker), scale, 1.0));
        }
        for (text, size, color, anchor, centered) in texts {
            let label = paint.label(&text, size, color, scale);
            let x = if centered { anchor.x - label.size.w / 2 } else { anchor.x };
            let y = if size == CLOCK_FONT || size == DATE_FONT { anchor.y } else { anchor.y - label.size.h / 2 };
            elements.extend(label.shell(renderer, (x, y).into(), scale, 1.0));
        }
        let shapes = [
            (layout.button, if busy { role(Role::GreeterBusy) } else { pal().accent }),
            (layout.session, role(Role::GreeterField)),
            (layout.password, role(Role::GreeterField)),
            (layout.user, pal().card_bg),
            (layout.card, pal().card_bg),
        ];
        for (rect, color) in shapes {
            elements.extend(crate::parts::card(paint, renderer, rect, if rect == card { RADIUS + 6 } else { RADIUS }, color, scale, 1.0));
        }
        let bg = role_f32(Role::GreeterBg);
        let backdrop = self.backdrop.get_or_insert_with(|| SolidColorBuffer::new((1, 1), bg));
        backdrop.update(view.size, bg);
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
