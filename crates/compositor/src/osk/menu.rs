//! The on-screen keyboard's menu: the language key held (ABC where there is none) opens it over
//! the keys, to choose the input method and to reach the keyboard's settings. It stays when the
//! finger lifts, unless the finger slid onto a row; a row tapped does its thing, a tap anywhere
//! else closes it.

use smithay::utils::{Logical, Point};
use subline_i18n::tr;
use subline_osk_layout::Action;

use crate::theme::SPACE_S;
use crate::{
    draw::{self, MENU_W, PlacedMenu},
    render::ShellElement,
    state::Subline,
};

/// What the menu offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    /// An input method: Hangul, or Latin letters.
    Language { hangul: bool },
    /// The Hanja for what is before the cursor.
    Hanja,
    /// The symbols panel.
    Symbols,
    /// The settings app's keyboard page.
    Settings,
}

const ITEMS: [Item; 5] = [
    Item::Language { hangul: true },
    Item::Language { hangul: false },
    Item::Hanja,
    Item::Symbols,
    Item::Settings,
];

#[derive(Default)]
pub struct Menu {
    open: Option<Open>,
    fade: draw::MenuFade<u64>,
    opened: u64,
}

struct Open {
    /// The key it was opened from, keyboard-local as `Key::rect`.
    key: (f64, f64, f64, f64),
    pressed: Option<usize>,
}

impl Menu {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn tick(&mut self, now: std::time::Instant) {
        self.fade.tick(now);
    }

    pub fn is_moving(&self) -> bool {
        self.fade.is_moving()
    }
}

impl Item {
    fn label(self) -> String {
        match self {
            Self::Language { hangul: true } => tr!("osk-menu-hangul"),
            Self::Language { hangul: false } => tr!("osk-menu-latin"),
            Self::Hanja => tr!("osk-menu-hanja"),
            Self::Symbols => tr!("osk-menu-symbols"),
            Self::Settings => tr!("osk-menu-settings"),
        }
    }

    /// The name tests and IPC know a row by.
    fn name(self) -> &'static str {
        match self {
            Self::Language { hangul: true } => "hangul",
            Self::Language { hangul: false } => "latin",
            Self::Hanja => "hanja",
            Self::Symbols => "symbols",
            Self::Settings => "settings",
        }
    }

    /// The input method in use is marked.
    fn mark(self, s: &Subline) -> Option<bool> {
        match self {
            Self::Language { hangul } => (s.osk_hangul() == hangul).then_some(true),
            Self::Hanja | Self::Symbols | Self::Settings => None,
        }
    }

    /// Behind the lock and over a password there is no choice of input method (it is Latin), nor
    /// the settings app. Hanja are offered while there are some.
    fn shown(self, s: &Subline) -> bool {
        !s.osk_secret() && (self != Self::Hanja || s.hanja_ready())
    }
}

impl Subline {
    fn osk_menu_items(&self) -> Vec<Item> {
        ITEMS.into_iter().filter(|i| i.shown(self)).collect()
    }

    /// The open menu, over the keyboard at the key it came from.
    fn osk_menu_place(&self) -> Option<PlacedMenu<Item>> {
        let open = self.osk.menu.open.as_ref()?;
        let (_, rect) = self.osk_rect()?;
        let view = self.osk_view()?;
        let items = self.osk_menu_items();
        let rect = self.osk_key_area(rect);
        let centre = rect.loc.x + (open.key.0 + open.key.2 / 2.0) as i32;
        let x = (centre - MENU_W / 2).clamp(
            view.loc.x + SPACE_S,
            view.loc.x + view.size.w - SPACE_S - MENU_W,
        );
        let choices: Vec<_> = items.into_iter().map(|i| (i, i.label())).collect();
        Some(PlacedMenu::over(
            x,
            rect.loc.y,
            centre,
            tr!("osk-menu"),
            choices,
        ))
    }

    fn osk_menu_row_at(&self, pos: Point<f64, Logical>) -> Option<usize> {
        self.osk_menu_place()?.row_at(pos)
    }

    /// Opens the menu from the key at `key` (keyboard-local), if it has rows here; whether it
    /// opened. `felt`: by a finger, not a mouse.
    pub fn osk_menu_open(&mut self, key: (f64, f64, f64, f64), felt: bool) -> bool {
        if self.osk_menu_items().is_empty() {
            return false;
        }
        self.osk.menu.opened += 1;
        self.osk.menu.open = Some(Open { key, pressed: None });
        self.cue_felt(
            crate::feedback::Cue::Key(subline_config::sound_pack::Class::Layer, None),
            felt,
        );
        self.request_redraw();
        true
    }

    pub fn osk_menu_close(&mut self) {
        if self.osk.menu.open.take().is_some() {
            self.request_redraw();
        }
    }

    /// A finger on the menu at `pos`: the row under it looks pressed.
    pub fn osk_menu_touch(&mut self, pos: Point<f64, Logical>) {
        let row = self.osk_menu_row_at(pos);
        if let Some(open) = &mut self.osk.menu.open
            && open.pressed != row
        {
            open.pressed = row;
            self.request_redraw();
        }
    }

    /// The finger lifts at `pos`: a row there does its thing and the menu closes. Off the rows,
    /// the finger that opened it leaves it open; any other closes it.
    pub fn osk_menu_lift(&mut self, pos: Point<f64, Logical>, opener: bool) {
        let item = self.osk_menu_place().and_then(|menu| menu.choice_at(pos));
        if let Some(open) = &mut self.osk.menu.open {
            open.pressed = None;
        }
        match item {
            Some(item) => {
                self.osk_menu_close();
                self.osk_menu_act(item);
            }
            None if opener => self.request_redraw(),
            None => self.osk_menu_close(),
        }
    }

    fn osk_menu_act(&mut self, item: Item) {
        match item {
            Item::Language { hangul } if hangul != self.osk_hangul() => {
                self.osk_press(&Action::Language)
            }
            Item::Language { .. } => {}
            Item::Hanja => {
                self.hanja_toggle();
            }
            Item::Symbols => self.symbols_toggle(),
            Item::Settings => self.open_settings(Some("osk")),
        }
    }

    /// The rows where they are on the keyboard's display, for IPC.
    pub fn osk_menu_targets(&self) -> Vec<subline_ipc::ControlHit> {
        let (Some(menu), Some(view)) = (self.osk_menu_place(), self.osk_view()) else {
            return Vec::new();
        };
        menu.rows
            .into_iter()
            .map(|r| subline_ipc::ControlHit {
                name: r.choice.name().to_owned(),
                rect: [
                    r.rect.loc.x - view.loc.x,
                    r.rect.loc.y - view.loc.y,
                    r.rect.size.w,
                    r.rect.size.h,
                ],
            })
            .collect()
    }

    pub fn osk_menu_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let open = self.osk_menu_place().map(|menu| {
            let marks = menu.rows.iter().map(|r| r.choice.mark(self)).collect();
            let pressed = self.osk.menu.open.as_ref().and_then(|o| o.pressed);
            let mut menu = menu.drawn(pressed);
            menu.marks = marks;
            (self.osk.menu.opened, menu)
        });
        let (now, omega, grow) = (
            self.frame,
            self.recognizer.config.spring_omega,
            self.settings.number("gesture.menu_grow"),
        );
        let Some((menu, t)) = self.osk.menu.fade.follow(open, now, omega) else {
            return Vec::new();
        };
        draw::menu(&mut self.paint, renderer, menu, t, grow, scale)
    }
}
