//! The SSH mark's menu: the logins from other machines, a row each (when, who, from where), under
//! the mark on the top bar it was pressed on. It only reads: a row does nothing, and a press
//! anywhere else, Esc or the mark again closes it.

use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    utils::{Logical, Point, Rectangle},
};
use subline_gesture::TouchEvent;
use subline_i18n::tr;

use crate::{
    draw::{self, MENU_W, PlacedMenu},
    providers::logins::Login,
    render::ShellElement,
    state::Subline,
    surfaces::Here,
    theme::SPACE_S,
    top_bar::TOP_BAR_H,
};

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

/// `15:21 jh@192.168.0.5`; the date before it on another day, no host where logind has none.
fn row(login: &Login) -> String {
    let when = crate::time::when_at(login.since);
    match login.host.as_str() {
        "" => format!("{when} {}", login.user),
        host => format!("{when} {}@{host}", login.user),
    }
}

impl Subline {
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
        if self.providers.logins.is_empty() {
            return;
        }
        menu.open = true;
        menu.opened += 1;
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

    pub fn ssh_menu_open_on(&self, display: usize) -> bool {
        self.displays
            .list
            .get(display)
            .is_some_and(|d| d.desk.top_bar.ssh_menu.open)
    }

    /// The menu open on display `here`, under the mark where it was last drawn; none when no login
    /// is left to show.
    fn ssh_menu_on(&self, here: &Here) -> Option<PlacedMenu<String>> {
        let top_bar = &self.displays.list.get(here.display)?.desk.top_bar;
        if !top_bar.ssh_menu.open || self.providers.logins.is_empty() {
            return None;
        }
        let view = here.viewport;
        let mark = top_bar.ssh?;
        let centre = view.loc.x + mark.loc.x + mark.size.w / 2;
        let x = (centre - MENU_W / 2).clamp(
            view.loc.x + SPACE_S,
            (view.loc.x + view.size.w - SPACE_S - MENU_W).max(view.loc.x),
        );
        let rows: Vec<_> = self
            .providers
            .logins
            .iter()
            .map(|l| (l.id.clone(), row(l)))
            .collect();
        Some(PlacedMenu::under_or_over(
            x,
            view.loc.y + TOP_BAR_H,
            view.loc.y,
            view.loc.y + view.size.h,
            centre,
            tr!("ssh-menu"),
            rows,
        ))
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
            (opened, menu.drawn(None))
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
