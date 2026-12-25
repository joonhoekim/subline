//! Login screen: subline run as greetd's greeter.

use std::{fs, path::PathBuf, time::Instant};

use smithay::utils::{Logical, Point, Rectangle};
use subline_gesture::{TouchEvent, VelocityTracker};
use subline_i18n::tr;

use crate::look::{Look, Role, pal, role};
use crate::{
    field::{Field, Purpose},
    greetd::{Greetd, Request, Response},
    lock::{
        auth::{Feedback, Form, Layout, shake},
        draw,
    },
    motion::{SETTLED_PX, Scroller},
    render::ShellElement,
    state::Subline,
    surfaces::{Cx, Draw, Fx, Here},
};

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
    solids: crate::draw::Solids,
    picker: Option<Picker>,
    pressed: Option<Point<f64, Logical>>,
    /// The look the user picked last logged in with, which the screen is drawn in.
    pub look: Option<Look>,
    /// The keyboard layout's short name, where there is a choice.
    pub layout: Option<String>,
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

struct PickerPanel {
    rect: Rectangle<i32, Logical>,
    count: usize,
    max: f64,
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
            solids: Default::default(),
            picker: None,
            pressed: None,
            look,
            layout: None,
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
        self.field_to(Some(Field::new(Purpose::Password)));
        self.languages_apply();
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
        let typed = self.field.as_ref().map_or(0, Field::chars);
        let layout = self.languages.layout_mark();
        if let Some(greeter) = &mut self.greeter {
            greeter.layout = layout;
        }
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

    /// The wheel on the greeter; the lock takes none.
    pub fn greeter_wheel(&mut self, here: &Here, delta: Point<f64, Logical>) {
        if self.modal() != Some(crate::surfaces::ModalKind::Greeter) {
            return;
        }
        let keys = self.greeter_keys(here);
        self.parts(here, |p| {
            if let Some(greeter) = p.greeter.as_mut() {
                greeter.wheel(&mut p.cx, keys, delta);
            }
        });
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
                    response: Some(
                        self.field
                            .as_ref()
                            .and_then(Field::password)
                            .cloned()
                            .unwrap_or_default(),
                    ),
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
                    tr!("lock-wrong-password")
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
            && let Some(field) = &mut self.field
        {
            field.clear();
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
    fn picker_panel(
        &self,
        view: Rectangle<i32, Logical>,
        layout: &Layout,
        keys: Option<i32>,
    ) -> Option<PickerPanel> {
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
        Some(PickerPanel {
            rect: panel,
            count,
            max: (count as i32 * layout.row_h - h).max(0) as f64,
        })
    }

    /// A finger on the display `cx` is.
    pub fn touch(&mut self, cx: &mut Cx, keys: Option<i32>, t_us: u64, event: TouchEvent) {
        let view = cx.viewport;
        let layout = Layout::new(view, keys);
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
        } else if self.layout.is_some() && layout.layout_mark().to_f64().contains(pos) {
            cx.fx.push(Fx::NextLayout);
        } else if layout.password.to_f64().contains(pos) {
            cx.fx.push(Fx::OskShow);
        }
        cx.redraw();
    }

    /// The wheel over an open list of users or sessions goes along it, within its ends.
    pub fn wheel(&mut self, cx: &mut Cx, keys: Option<i32>, delta: Point<f64, Logical>) {
        let view = cx.viewport;
        let layout = Layout::new(view, keys);
        let Some(PickerPanel { max, .. }) = self.picker_panel(view, &layout, keys) else {
            return;
        };
        let Some(picker) = &mut self.picker else {
            return;
        };
        picker
            .scroll
            .within(0.0, max)
            .wheel(delta.y, Instant::now(), cx.config.spring_omega);
        cx.redraw();
    }

    fn picker_touch(
        &mut self,
        cx: &mut Cx,
        view: Rectangle<i32, Logical>,
        layout: &Layout,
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
            (TouchEvent::Motion { .. }, Some(pos), Some(PickerPanel { max, .. })) => {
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
            (TouchEvent::Up { .. }, _, Some(PickerPanel { rect, count, max })) => {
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
        if self
            .wrong
            .is_some_and(|at| now.saturating_duration_since(at) >= crate::lock::auth::SHAKE)
        {
            self.wrong = None;
        }
        if let Some(picker) = &mut self.picker {
            picker.scroll.slide.settled(now, SETTLED_PX);
        }
    }

    pub fn animating(&self) -> bool {
        self.picker
            .as_ref()
            .is_some_and(|p| p.scroll.slide.is_springing())
            || self.wrong.is_some()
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
        let l = Layout::new(view, keys);
        let p = pal();
        let value_size = l.value_size();
        let more = |n: usize| if n > 1 { " ▾" } else { "" };
        let feedback = if self.stage != Stage::Idle {
            Feedback::Busy(tr!("lock-checking"))
        } else if let Some(message) = &self.message {
            Feedback::Error(message.clone())
        } else {
            Feedback::Ready
        };
        let now = crate::time::now();
        let items = l.items(Form {
            user: format!("{}{}", self.users[self.user], more(self.users.len())),
            session: Some(format!(
                "{}{}",
                self.sessions[self.session].0,
                more(self.sessions.len())
            )),
            clock: format!("{:02}:{:02}", now.hour, now.minute),
            date: subline_desktop::time::date_words(now.weekday, now.month, now.day),
            battery,
            typed,
            shake: self.wrong.map_or(0.0, |at| shake(at, cx.frame)),
            feedback,
            layout: self.layout.clone(),
        });

        let mut elements = Vec::new();
        if let (
            Some(picker),
            Some(PickerPanel {
                rect: panel, count, ..
            }),
        ) = (&self.picker, self.picker_panel(view, &l, keys))
        {
            let offset = picker.scroll.value(cx.frame).round() as i32;
            let chosen = if picker.sessions {
                self.session
            } else {
                self.user
            };
            let radius = (1.4 * l.u).round() as i32;
            for i in 0..count {
                let y = panel.loc.y + i as i32 * l.row_h - offset;
                if y < panel.loc.y || y + l.row_h > panel.loc.y + panel.size.h {
                    continue;
                }
                let row = Rectangle::<i32, Logical>::new(
                    (panel.loc.x, y).into(),
                    (panel.size.w, l.row_h).into(),
                );
                let name = if picker.sessions {
                    &self.sessions[i].0
                } else {
                    &self.users[i]
                };
                let fitted = paint.fit(name, value_size, row.size.w - 24);
                let label = paint.label(
                    &fitted,
                    value_size,
                    if i == chosen { p.on(p.accent) } else { p.faint },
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
            blur: false,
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
