//! The on-screen keyboard's menu: 한/영 held (ABC where there is none) opens it over the keys,
//! for the keyboard's own settings. It stays when the finger lifts, unless the finger slid onto
//! a row; a row tapped does its thing, a tap anywhere else closes it. Its rows are a table.

use smithay::utils::{Logical, Point, Rectangle};
use subline_config::Value;
use subline_i18n::tr;
use subline_osk_layout::{Form, Style};

use crate::{
    draw::{self, MENU_W},
    render::ShellElement,
    state::Subline,
};

/// What the menu offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    /// The mobile board, on or off, for the way the display is held.
    Mobile,
    KeySound,
    KeyHaptics,
    /// The next skin for the look in use, the look's own keyboard among them.
    Skin,
    /// The settings app's keyboard page.
    Settings,
}

const ITEMS: [Item; 5] = [Item::Mobile, Item::KeySound, Item::KeyHaptics, Item::Skin, Item::Settings];

/// Between the menu and the screen's sides.
const SIDE: i32 = 8;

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

/// The setting `Item::Mobile` turns: the board of the full-width keyboard or of the split one.
fn style_key(form: Form) -> &'static str {
    match form {
        Form::Full => "keyboard.style_portrait",
        Form::Split => "keyboard.style_landscape",
    }
}

impl Item {
    fn label(self, s: &Subline) -> String {
        match self {
            Self::Skin => match s.settings.text("keyboard.skin") {
                "" => tr!("osk-menu-skin-look"),
                name => tr!("osk-menu-skin", name = name),
            },
            Self::Mobile => tr!("osk-menu-mobile"),
            Self::KeySound => tr!("osk-menu-key-sound"),
            Self::KeyHaptics => tr!("osk-menu-key-haptics"),
            Self::Settings => tr!("osk-menu-settings"),
        }
    }

    /// The name tests and IPC know a row by.
    fn name(self) -> &'static str {
        match self {
            Self::Mobile => "mobile",
            Self::KeySound => "key-sound",
            Self::KeyHaptics => "key-haptics",
            Self::Skin => "skin",
            Self::Settings => "settings",
        }
    }

    fn mark(self, s: &Subline) -> Option<bool> {
        match self {
            Self::Mobile => s.osk_form_now().map(|form| s.settings.choice(style_key(form)) == Style::Mobile.name()),
            Self::KeySound => Some(s.settings.flag("keyboard.sound")),
            Self::KeyHaptics => Some(s.settings.flag("haptics.keys")),
            Self::Skin => None,
            Self::Settings => None,
        }
    }

    /// The settings app is not opened from behind the lock, nor over a password.
    fn shown(self, s: &Subline) -> bool {
        self != Self::Settings || !s.osk_secret()
    }
}

impl Subline {
    fn osk_form_now(&self) -> Option<Form> {
        self.osk_rect().map(|(form, _)| form)
    }

    fn osk_menu_items(&self) -> Vec<Item> {
        ITEMS.into_iter().filter(|i| i.shown(self)).collect()
    }

    /// The open menu's panel and rows, over the keyboard at the key it came from.
    fn osk_menu_place(&self) -> Option<(Rectangle<i32, Logical>, Vec<(Rectangle<i32, Logical>, Item)>, Point<i32, Logical>)> {
        let open = self.osk.menu.open.as_ref()?;
        let (_, rect) = self.osk_rect()?;
        let view = self.osk_view()?;
        let items = self.osk_menu_items();
        let centre = rect.loc.x + (open.key.0 + open.key.2 / 2.0) as i32;
        let x = (centre - MENU_W / 2).clamp(view.loc.x + SIDE, view.loc.x + view.size.w - SIDE - MENU_W);
        let (panel, rows) = draw::menu_place(x, rect.loc.y, items.len(), true);
        let from = Point::from((centre, panel.loc.y + panel.size.h));
        Some((panel, rows.into_iter().zip(items).collect(), from))
    }

    fn osk_menu_row_at(&self, pos: Point<f64, Logical>) -> Option<usize> {
        let (_, rows, _) = self.osk_menu_place()?;
        rows.iter().position(|(r, _)| r.to_f64().contains(pos))
    }

    /// Opens the menu from the key at `key` (keyboard-local).
    pub fn osk_menu_open(&mut self, key: (f64, f64, f64, f64)) {
        self.osk.menu.opened += 1;
        self.osk.menu.open = Some(Open { key, pressed: None });
        self.cue(crate::feedback::Cue::Key(subline_config::sound_pack::Class::Layer, None));
        self.request_redraw();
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
        let item = self.osk_menu_place().and_then(|(_, rows, _)| rows.into_iter().find(|(r, _)| r.to_f64().contains(pos)).map(|(_, i)| i));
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
            Item::Mobile => {
                let Some(form) = self.osk_form_now() else { return };
                let key = style_key(form);
                let next = if self.settings.choice(key) == Style::Mobile.name() { Style::Full } else { Style::Mobile };
                self.settings_set(&[(key, Value::Choice(next.name()))]);
            }
            Item::KeySound => {
                let on = self.settings.flag("keyboard.sound");
                self.settings_set(&[("keyboard.sound", Value::Bool(!on))]);
            }
            Item::KeyHaptics => {
                let on = self.settings.flag("haptics.keys");
                self.settings_set(&[("haptics.keys", Value::Bool(!on))]);
            }
            Item::Skin => {
                let skins: Vec<String> = std::iter::once(String::new()).chain(subline_config::osk_skin::FOLDER.found()).collect();
                let now = skins.iter().position(|s| s == self.settings.text("keyboard.skin")).unwrap_or(0);
                let next = subline_config::intern(&skins[(now + 1) % skins.len()]);
                self.settings_set(&[("keyboard.skin", Value::Text(next))]);
            }
            Item::Settings => self.open_settings(Some("osk")),
        }
    }

    /// The rows where they are on the keyboard's display, for IPC.
    pub fn osk_menu_targets(&self) -> Vec<subline_ipc::ControlHit> {
        let (Some((_, rows, _)), Some(view)) = (self.osk_menu_place(), self.osk_view()) else { return Vec::new() };
        rows.into_iter().map(|(r, item)| subline_ipc::ControlHit { name: item.name().to_owned(), rect: [r.loc.x - view.loc.x, r.loc.y - view.loc.y, r.size.w, r.size.h] }).collect()
    }

    pub fn osk_menu_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
        R::TextureId: Clone + Send + 'static,
    {
        let open = self.osk_menu_place().map(|(panel, rows, from)| {
            let marks = rows.iter().map(|(_, item)| item.mark(self)).collect();
            let rows = rows.into_iter().map(|(r, item)| (r, item.label(self))).collect();
            let pressed = self.osk.menu.open.as_ref().and_then(|o| o.pressed);
            (self.osk.menu.opened, draw::Menu { panel, title: tr!("osk-menu"), rows, marks, pressed, from })
        });
        let (now, omega, grow) = (self.frame, self.recognizer.config.spring_omega, self.settings.number("gesture.menu_grow"));
        let Some((menu, t)) = self.osk.menu.fade.follow(open, now, omega) else { return Vec::new() };
        draw::menu(&mut self.paint, renderer, menu, t, grow, scale)
    }
}
