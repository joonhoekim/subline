//! The SSH mark's menu: the logins from other machines, a row each (when, who, from where), and
//! under them the past ones with how long they lasted, under the mark on the top bar it was
//! pressed on. It only reads: a row does nothing, and a press anywhere else, Esc or the mark again
//! closes it.

use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    utils::{Logical, Point, Rectangle},
};
use subline_config::SshMark;
use subline_gesture::TouchEvent;
use subline_i18n::tr;
use subline_sysinfo::logins::{End, Login as PastLogin};

use crate::{
    draw::{self, PlacedMenu},
    providers::logins::{Login, Past},
    render::ShellElement,
    state::Subline,
    status::Ssh,
    surfaces::Here,
    theme::SPACE_S,
    top_bar::TOP_BAR_H,
};

/// Wide enough for a row with its date, an IPv4 address and how long it lasted.
const WIDTH: i32 = 380;
/// The past logins shown at most.
const PAST: usize = 8;

/// What a row of the menu is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    /// A login, past or there now, or why there is none to show.
    Told,
    /// The title over the past logins.
    Head,
}

/// A display's SSH menu: whether it is open, the fingers (and the pointer) that pressed while it
/// was, and the menu as it fades.
#[derive(Default)]
pub struct SshMenu {
    open: bool,
    held: Vec<u32>,
    fade: draw::MenuFade<u64>,
    opened: u64,
}

impl SshMenu {
    pub fn tick(&mut self, now: std::time::Instant) {
        self.fade.tick(now);
    }

    pub fn is_moving(&self) -> bool {
        self.fade.is_moving()
    }
}

/// `15:21 jh@192.168.0.5`; the date before it on another day, no host where none was told.
fn row(since: i64, user: &str, host: &str) -> String {
    let when = crate::time::when_at(since);
    match host {
        "" => format!("{when} {user}"),
        host => format!("{when} {user}@{host}"),
    }
}

/// A login that was, with how long it lasted where that is told: `15:21 jh@192.168.0.5 · 12분`.
fn past_row(login: &PastLogin) -> String {
    let row = row(login.since, &login.user, &login.host);
    match login.lasted() {
        None => row,
        Some(..60) => format!("{row} · {}", tr!("ssh-past-moment")),
        Some(seconds) => format!("{row} · {}", crate::time::duration_words(seconds)),
    }
}

/// Whether `past` is one of the logins there now.
fn still_there(past: &PastLogin, now: &[Login]) -> bool {
    match past.end {
        End::Open => now
            .iter()
            .any(|l| i64::from(l.leader) == i64::from(past.pid)),
        End::At(_) | End::Untold => false,
    }
}

/// The past logins' rows, or the one that says why there are none, in room for `room`.
fn past_rows(past: &Past, now: &[Login], room: usize) -> Vec<String> {
    let rows: Vec<String> = match past {
        Past::Read(logins) => logins
            .iter()
            .filter(|l| !still_there(l, now))
            .take(PAST.min(room))
            .map(past_row)
            .collect(),
        Past::Unreadable => return vec![tr!("ssh-past-unreadable")],
    };
    match rows.is_empty() {
        true => vec![tr!("ssh-past-none")],
        false => rows,
    }
}

impl Subline {
    /// The SSH mark as the top bar shows it now.
    pub fn ssh_mark(&self) -> Option<Ssh> {
        match (
            self.providers.logins.is_empty(),
            self.settings.chosen("top_bar.ssh"),
        ) {
            (false, SshMark::Always | SshMark::Connected) => Some(Ssh::Connected),
            (true, SshMark::Always) => Some(Ssh::Idle),
            (true, SshMark::Connected) => None,
        }
    }

    /// Opens the menu on display `display` under its mark, or closes it there if it was open.
    pub fn ssh_menu_toggle(&mut self, display: usize) {
        let Some(d) = self.displays.list.get_mut(display) else {
            return;
        };
        let menu = &mut d.desk.top_bar.ssh_menu;
        if menu.open {
            self.ssh_menu_close();
            return;
        }
        menu.open = true;
        menu.opened += 1;
        self.providers.past_logins = None;
        self.providers_past_logins();
        self.cue(crate::feedback::Cue::Tick);
        self.request_redraw();
    }

    /// Closes the menu on every display: whether one was open.
    pub fn ssh_menu_close(&mut self) -> bool {
        let mut closed = false;
        for d in &mut self.displays.list {
            closed |= std::mem::take(&mut d.desk.top_bar.ssh_menu.open);
        }
        if closed {
            self.request_redraw();
        }
        closed
    }

    /// Closes the menu where its mark is gone.
    pub fn ssh_menu_follow(&mut self) {
        if self.ssh_mark().is_none() || self.top_bar_reserve() == 0 {
            self.ssh_menu_close();
        }
    }

    /// Gone at once, not fading: what a lock covers does not show again as it goes.
    pub fn ssh_menu_drop(&mut self) {
        self.ssh_menu_close();
        for d in &mut self.displays.list {
            d.desk.top_bar.ssh_menu.fade = draw::MenuFade::default();
        }
    }

    pub fn ssh_menu_is_open(&self) -> bool {
        self.displays
            .list
            .iter()
            .any(|d| d.desk.top_bar.ssh_menu.open)
    }

    pub fn ssh_menu_open_on(&self, display: usize) -> bool {
        self.displays
            .list
            .get(display)
            .is_some_and(|d| d.desk.top_bar.ssh_menu.open)
    }

    /// The menu's title and rows on a display `h` high. The logins there now come first and the
    /// past ones in the room left; none while there is nothing to show but what is being read.
    fn ssh_menu_lines(&self, h: i32) -> Option<(String, Vec<(Line, String)>)> {
        let (now, past) = (&self.providers.logins, &self.providers.past_logins);
        let room = draw::menu_rows_in(h - TOP_BAR_H - SPACE_S);
        let told = |rows: Vec<String>| rows.into_iter().map(|row| (Line::Told, row));
        if now.is_empty() {
            let rows = told(past_rows(past.as_ref()?, now, room)).collect();
            return Some((tr!("ssh-menu-past"), rows));
        }
        let mut rows: Vec<_> =
            told(now.iter().map(|l| row(l.since, &l.user, &l.host)).collect()).collect();
        let room = room.saturating_sub(rows.len() + 1);
        if let Some(past) = past.as_ref().filter(|_| room > 0) {
            rows.push((Line::Head, tr!("ssh-past")));
            rows.extend(told(past_rows(past, now, room)));
        }
        Some((tr!("ssh-menu"), rows))
    }

    /// The menu open on display `here`, under the mark where it was last drawn.
    fn ssh_menu_on(&self, here: &Here) -> Option<PlacedMenu<Line>> {
        let top_bar = &self.displays.list.get(here.display)?.desk.top_bar;
        if !top_bar.ssh_menu.open {
            return None;
        }
        let view = here.viewport;
        let mark = top_bar.ssh?;
        let (title, rows) = self.ssh_menu_lines(view.size.h)?;
        let width = WIDTH.min(view.size.w - 2 * SPACE_S);
        let centre = view.loc.x + mark.loc.x + mark.size.w / 2;
        let x = (centre - width / 2).clamp(
            view.loc.x + SPACE_S,
            (view.loc.x + view.size.w - SPACE_S - width).max(view.loc.x),
        );
        let menu = PlacedMenu::under_or_over(
            x,
            view.loc.y + TOP_BAR_H,
            view.loc.y,
            view.loc.y + view.size.h,
            centre,
            title,
            rows,
        );
        Some(menu.wide(width))
    }

    /// A finger (or the pointer) down while the menu is open on display `here` is the menu's, and
    /// so is the rest of its touch.
    pub fn ssh_menu_claims(&mut self, here: &Here, event: TouchEvent) -> bool {
        let menu = &mut self.displays.list[here.display].desk.top_bar.ssh_menu;
        match event {
            TouchEvent::Down { slot, .. } if menu.open => {
                menu.held.push(slot);
                true
            }
            TouchEvent::Down { .. } | TouchEvent::Frame => false,
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => menu.held.contains(&slot),
            TouchEvent::Cancel => !menu.held.is_empty(),
        }
    }

    /// Down off the menu closes it; on it, nothing happens.
    pub fn ssh_menu_touch(&mut self, here: &Here, event: TouchEvent) {
        match event {
            TouchEvent::Down { x, y, .. } => {
                let pos = here.at(x, y);
                if !self.ssh_menu_on(here).is_some_and(|m| m.contains(pos)) {
                    self.ssh_menu_close();
                }
            }
            TouchEvent::Up { slot } => self.displays.list[here.display]
                .desk
                .top_bar
                .ssh_menu
                .held
                .retain(|s| *s != slot),
            TouchEvent::Cancel => self.displays.list[here.display]
                .desk
                .top_bar
                .ssh_menu
                .held
                .clear(),
            TouchEvent::Motion { .. } | TouchEvent::Frame => {}
        }
    }

    /// Whether the menu covers display `here` for a mouse: all of it while open, as a press
    /// anywhere closes it.
    pub fn ssh_menu_covers(&self, here: &Here) -> bool {
        self.ssh_menu_open_on(here.display)
    }

    /// Esc, with no modifier, closes an open menu.
    pub fn ssh_menu_key(&mut self, mods: &ModifiersState, sym: Keysym) -> bool {
        sym == Keysym::Escape
            && !(mods.ctrl || mods.alt || mods.logo || mods.shift)
            && self.ssh_menu_close()
    }

    /// The rows where they are on the display at hand, from its corner, for IPC.
    pub fn ssh_menu_targets(&self) -> Vec<subline_ipc::ControlHit> {
        let Some(here) = self.here_at_hand() else {
            return Vec::new();
        };
        let Some(menu) = self.ssh_menu_on(&here) else {
            return Vec::new();
        };
        let origin: Point<i32, Logical> = here.viewport.loc;
        let corner = |r: Rectangle<i32, Logical>| {
            [r.loc.x - origin.x, r.loc.y - origin.y, r.size.w, r.size.h]
        };
        menu.rows
            .into_iter()
            .map(|r| subline_ipc::ControlHit {
                name: r.text,
                rect: corner(r.rect),
            })
            .collect()
    }

    /// The menu to draw on display `here` this frame, as it fades in or out.
    pub fn ssh_menu_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let open = self.ssh_menu_on(here).map(|menu| {
            let opened = self.displays.list[here.display]
                .desk
                .top_bar
                .ssh_menu
                .opened;
            let heads = menu.rows.iter().enumerate();
            let heads = heads
                .filter(|(_, r)| r.choice == Line::Head)
                .map(|(i, _)| i)
                .collect();
            let mut menu = menu.drawn(None);
            menu.heads = heads;
            (opened, menu)
        });
        let (now, omega, grow) = (
            self.frame,
            self.recognizer.config.spring_omega,
            self.settings.number("gesture.menu_grow"),
        );
        let fade = &mut self.displays.list[here.display].desk.top_bar.ssh_menu.fade;
        if open.is_none() && fade.key().is_none() {
            return Vec::new();
        }
        let Some((menu, t)) = fade.follow(open, now, omega) else {
            return Vec::new();
        };
        let menu = menu.clone();
        draw::menu(&mut self.paint, renderer, &menu, t, grow, scale)
    }
}
