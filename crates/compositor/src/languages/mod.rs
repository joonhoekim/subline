//! The input languages: the session's list of them, the one typed in, what it composes with, and
//! the keymap they share.

use std::sync::Arc;

use smithay::input::keyboard::{Keysym, KeysymHandle, Layout, xkb};
use subline_config::RightAltLanguage;
use subline_ipc::View;
use subline_languages::{Env, Key, Method, Source, Step, Xkb};
use subline_osk_layout::Keymap;

use crate::{osd::OsdKind, state::Subline};

pub mod accent;
mod compose;
mod engine;
pub mod keymap;

pub use compose::Press;

use accent::{Accent, Tables};
use engine::Engines;
use keymap::Replaced;

const KEY_HANGEUL: u32 = 122;

pub struct Languages {
    /// Never empty.
    sources: Vec<Source>,
    now: usize,
    /// The one the language key goes back to.
    before: usize,
    /// What the language now composes with, if anything.
    method: Option<Box<dyn Method>>,
    engines: Engines,
    accent: Accent,
    /// The view at hand: an app's word does not wait behind home.
    view: View,
    tables: Tables,
    /// The list's layouts, each once: the keymap's groups.
    layouts: Vec<Xkb>,
    /// What each types.
    keymaps: Vec<Arc<Keymap>>,
    /// The seat's, once one was made.
    map: Option<xkb::Keymap>,
    /// The group the keymap was last seen locked in.
    group: usize,
    /// The keyboard has a key at hand: its keymap is turned once it is done with it.
    in_key: bool,
    asked: Option<Asked>,
    made: Made,
}

/// The settings the list and the keymap come from.
#[derive(PartialEq)]
struct Asked {
    greeter: bool,
    list: &'static str,
    shell: Option<subline_i18n::Lang>,
    options: &'static str,
    right_alt: RightAltLanguage,
    right_ctrl: bool,
}

/// What the seat's keymap is made of.
#[derive(PartialEq)]
struct Made {
    layouts: Vec<Xkb>,
    options: &'static str,
    replaced: Replaced,
}

/// The languages in use, to go back to.
#[derive(Debug, Clone)]
pub struct Kept {
    now: String,
    before: String,
}

/// The language now as the top bar marks it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Short {
    pub text: String,
    /// All it may be, so that it keeps its place whichever it is.
    pub all: Vec<String>,
}

impl Default for Languages {
    /// US English, as the seat's keyboard starts.
    fn default() -> Self {
        let env = Env {
            language: None,
            locale: None,
            zone: None,
            layouts: Vec::new(),
            exists: |_| true,
        };
        let (sources, _) = subline_languages::sources("en", &env);
        let layouts = distinct(&sources);
        Self {
            sources,
            now: 0,
            before: 0,
            method: None,
            engines: Engines::default(),
            accent: Accent::default(),
            view: View::Cell,
            tables: Tables::default(),
            layouts: layouts.clone(),
            keymaps: vec![Arc::new(Keymap::us())],
            map: None,
            group: 0,
            in_key: false,
            asked: None,
            made: Made {
                layouts,
                options: "",
                replaced: Replaced::default(),
            },
        }
    }
}

fn distinct(sources: &[Source]) -> Vec<Xkb> {
    let mut layouts: Vec<Xkb> = Vec::new();
    for source in sources {
        if !layouts.contains(&source.layout) {
            layouts.push(source.layout.clone());
        }
    }
    layouts
}

fn started(source: &Source) -> Option<Box<dyn Method>> {
    source.method.and_then(|m| m.start())
}

impl Languages {
    pub fn sources(&self) -> &[Source] {
        &self.sources
    }

    pub fn at(&self) -> usize {
        self.now
    }

    pub fn now(&self) -> &Source {
        &self.sources[self.now]
    }

    pub fn ids(&self) -> Vec<String> {
        self.sources.iter().map(|s| s.id.clone()).collect()
    }

    /// What the layout of `source` types.
    pub fn keymap(&self, source: &Source) -> &Arc<Keymap> {
        &self.keymaps[self.group_of(source)]
    }

    pub fn has_layouts(&self) -> bool {
        self.layouts.len() > 1
    }

    fn group_of(&self, source: &Source) -> usize {
        let at = self.layouts.iter().position(|x| *x == source.layout);
        at.unwrap_or(0)
    }

    /// The group whose letters shortcuts are found by: the one at hand, unless its letters are
    /// not Latin.
    fn latin_group(&self, group: usize) -> usize {
        match self.layouts.get(group) {
            Some(layout) if !layout.latin() => {
                self.layouts.iter().position(Xkb::latin).unwrap_or(group)
            }
            _ => group,
        }
    }

    /// The character shortcuts know a key (evdev) by.
    pub fn latin_char(&self, evdev: u32) -> Option<char> {
        let group = self.latin_group(self.group_of(self.now()));
        self.keymaps[group].text(evdev, 0)?.chars().next()
    }

    /// The symbol shortcuts know a key by.
    pub fn latin_sym(&self, key: &KeysymHandle<'_>) -> Option<Keysym> {
        let xkb = key.xkb().lock().unwrap();
        let code = key.raw_code();
        // Safety: read within the call; nothing of the state is kept.
        let group = unsafe { xkb.state() }.key_get_layout(code);
        // Out of range where the key is in no group.
        let group = usize::try_from(group).ok()?;
        let group = Layout(self.latin_group(group) as u32);
        xkb.raw_syms_for_key_in_layout(code, group).first().copied()
    }

    /// Set apart from others of the same language in the list: by its method, else its layout.
    fn detail(&self, source: &Source) -> Option<String> {
        let mut same = self
            .sources
            .iter()
            .filter(|s| s.id != source.id && s.language.code == source.language.code)
            .peekable();
        same.peek()?;
        let method = source.method.filter(|m| same.all(|s| s.method != Some(*m)));
        Some(method.map_or_else(|| source.layout.to_string(), |m| m.name().to_owned()))
    }

    /// Its name in full, in its own letters.
    pub fn title(&self, source: &Source) -> String {
        match self.detail(source) {
            Some(detail) => format!("{} ({detail})", source.language.name),
            None => source.language.name.clone(),
        }
    }

    fn short(&self, source: &Source) -> String {
        match self.detail(source) {
            Some(detail) => format!("{} {detail}", source.language.short),
            None => source.language.short.clone(),
        }
    }

    /// For the top bar, where there is a choice.
    pub fn mark(&self) -> Option<Short> {
        (self.sources.len() > 1).then(|| Short {
            text: self.short(self.now()),
            all: self.sources.iter().map(|s| self.short(s)).collect(),
        })
    }

    /// For the lock and login screens, where there is a choice of layouts.
    pub fn layout_mark(&self) -> Option<String> {
        let source = self.now();
        self.has_layouts().then(|| match source.method {
            None => self.short(source),
            Some(_) => source.layout.to_string().to_uppercase(),
        })
    }

    /// The source that types source `i`'s letters with no method, if there is one.
    fn plain(&self, i: usize) -> usize {
        let plain = |s: &Source| s.method.is_none() && s.layout == self.sources[i].layout;
        if self.sources[i].method.is_none() {
            return i;
        }
        self.sources.iter().position(plain).unwrap_or(i)
    }

    pub fn next(&self) -> usize {
        (self.now + 1) % self.sources.len()
    }

    /// The next one with another layout, or the one now.
    fn next_layout(&self) -> usize {
        let layout = &self.now().layout;
        (1..self.sources.len())
            .map(|by| (self.now + by) % self.sources.len())
            .find(|&i| self.sources[i].layout != *layout)
            .unwrap_or(self.now)
    }

    /// The one to follow the keymap to `group` with.
    fn of_group(&self, group: usize) -> Option<usize> {
        let there = |i: &usize| self.group_of(&self.sources[*i]) == group;
        Some(self.before)
            .filter(there)
            .or_else(|| (0..self.sources.len()).find(there))
    }

    fn place(&self, id: &str) -> Option<usize> {
        self.sources.iter().position(|s| s.id == id)
    }

    fn turn(&mut self, to: usize) {
        self.now = to;
        self.method = started(self.now());
        self.accent = self.tables.accent(self.now().compose());
    }

    /// Something is being composed, a word or an accent.
    pub fn is_open(&self) -> bool {
        !self.composed().is_empty() || self.accent.is_open() || self.engines.is_open()
    }

    /// Whether it composes at all.
    pub fn composes(&self) -> bool {
        self.method.is_some()
    }

    /// The word being composed, not in the app's text yet.
    pub fn composed(&self) -> &str {
        self.method.as_ref().map_or("", |m| m.preedit())
    }

    /// One press; not taken where nothing composes.
    pub fn key(&mut self, key: Key) -> Step {
        self.method.as_mut().map(|m| m.key(key)).unwrap_or_default()
    }

    /// Takes the last letter off what is composed, and tells what is left.
    pub fn backspace(&mut self) -> String {
        let step = self.method.as_mut().map(|m| m.backspace());
        step.unwrap_or_default().preedit
    }

    /// Ends the word and gives it.
    pub fn flush(&mut self) -> String {
        self.method.as_mut().map(|m| m.flush()).unwrap_or_default()
    }

    /// What is being composed is not typed after all.
    pub fn drop_composed(&mut self) {
        self.flush();
        self.accent.finish();
    }
}

/// Whether the key switches languages: 한/영, or 半角/全角. Some layouts have no symbol for the
/// first.
pub fn is_language_key(evdev: u32, sym: Keysym) -> bool {
    matches!(sym, Keysym::Hangul | Keysym::Zenkaku_Hankaku)
        || evdev == KEY_HANGEUL && sym == Keysym::NoSymbol
}

impl Subline {
    /// The list and its keymap as the settings say, made anew when they changed. A keymap xkb
    /// cannot make leaves everything as it was.
    pub fn languages_apply(&mut self) {
        let s = &self.settings;
        let asked = Asked {
            greeter: self.greeter.is_some(),
            list: s.text("keyboard.languages"),
            shell: s.language(),
            options: s.text("keyboard.xkb_options"),
            right_alt: s.chosen("keyboard.right_alt_language"),
            right_ctrl: s.flag("keyboard.rctrl_hanja"),
        };
        if self.languages.asked.as_ref() == Some(&asked) {
            return;
        }
        // The login screen goes by the system alone.
        let shell = asked.shell.filter(|_| !asked.greeter);
        let env = Env::read(shell.map(|l| l.code()));
        let (sources, problems) = if asked.greeter {
            (subline_languages::greeter_sources(&env), Vec::new())
        } else {
            subline_languages::sources(asked.list, &env)
        };
        for problem in &problems {
            tracing::warn!("settings: keyboard.languages: {problem}");
        }
        let layouts = distinct(&sources);
        let korean = sources.iter().any(|s| s.language.code == "ko");
        let (options, right_alt) = (asked.options, asked.right_alt);
        let mut replaced = Replaced {
            right_alt: right_alt == RightAltLanguage::On,
            right_ctrl: asked.right_ctrl,
        };
        let greeter = asked.greeter;
        let first = self.languages.asked.replace(asked).is_none();
        let mut map = keymap::compile(&layouts, options, replaced);
        if right_alt == RightAltLanguage::Auto
            && korean
            && map.as_ref().is_some_and(|m| !keymap::right_alt_is_altgr(m))
        {
            replaced.right_alt = true;
            map = keymap::compile(&layouts, options, replaced);
        }
        let Some(map) = map else {
            let [layout, variant] = keymap::lists(&layouts);
            tracing::warn!(
                layout,
                variant,
                options,
                "keymap: xkb could not make it; the one before stays"
            );
            return;
        };
        let made = Made {
            layouts: layouts.clone(),
            options,
            replaced,
        };
        let kept = self.languages_kept();
        let same = |sources: &[Source], id: &str| sources.iter().position(|s| s.id == id);
        // A session begins with the first of the list.
        let now = same(&sources, &kept.now).filter(|_| !first);
        let other = now.is_none_or(|i| sources[i] != *self.languages.now());
        if other {
            self.compose_flush();
        }
        let languages = &mut self.languages;
        let new_map = languages.made != made;
        languages.keymaps = (0..layouts.len() as u32)
            .map(|group| Arc::new(keymap::typed_by(&map, group)))
            .collect();
        languages.map = Some(map.clone());
        languages.layouts = layouts;
        languages.sources = sources;
        languages.made = made;
        // User names and most passwords are in Latin letters.
        let latin = || languages.sources.iter().position(Source::types_latin);
        languages.now = now.or_else(|| latin().filter(|_| greeter)).unwrap_or(0);
        languages.before = same(&languages.sources, &kept.before)
            .filter(|&i| i != languages.now && !first)
            .unwrap_or_else(|| usize::from(languages.now == 0 && languages.sources.len() > 1));
        if other {
            languages.turn(languages.now);
        }
        if new_map {
            self.keymap_set(&map);
        }
        self.osk_boards_make();
        self.engines_follow();
        self.languages_settle();
    }

    /// The seat's keyboard with a new keymap: Caps Lock, Num Lock and the keys held stay.
    fn keymap_set(&mut self, map: &xkb::Keymap) {
        let keyboard = self.keyboard();
        let locked = keyboard.modifier_state().serialized.locked;
        if let Err(err) = keyboard.set_keymap_from_string(self, keymap::text_of(map)) {
            tracing::warn!(?err, "keymap: not taken; the one before stays");
            return;
        }
        let [layout, variant] = keymap::lists(&self.languages.layouts);
        tracing::info!(
            layout,
            variant,
            options = self.languages.made.options,
            "keymap"
        );
        self.home
            .set_layouts(crate::typed::Layouts::of(&layout, &variant));
        let group = self.languages.group_of(self.languages.now());
        let held = keyboard.modifier_state().serialized;
        keyboard.with_xkb_state(self, |mut context| {
            context.set_modifier_mask(held.depressed, held.latched, locked, group as u32);
        });
        self.languages.group = group;
        self.input_method_keymap();
    }

    /// A password is typed, behind the lock, in the shell's field or in the app's: no method and no
    /// input method hears a key, and nothing shows as it is composed.
    pub fn languages_secret(&self) -> bool {
        self.lock.locked()
            || match &self.field {
                Some(field) => field.secret(),
                None => self.text_input_secret(),
            }
    }

    /// Only layouts are gone through: where a password is typed, and where an outside input method
    /// composes.
    fn languages_by_layout(&self) -> bool {
        self.languages_secret() || self.field.is_none() && self.input_method_external()
    }

    /// The language key: back to the language before, and again.
    pub fn languages_key(&mut self) {
        if self.languages_by_layout() {
            self.languages_next_layout();
        } else {
            self.languages_go(self.languages.before);
        }
    }

    pub fn languages_next(&mut self) {
        if self.languages_by_layout() {
            self.languages_next_layout();
        } else {
            self.languages_go(self.languages.next());
        }
    }

    /// Where a password is typed, to one that types letters alone if there is one.
    pub fn languages_next_layout(&mut self) {
        let to = self.languages.next_layout();
        if to != self.languages.now {
            self.languages_go_there(to);
        }
    }

    /// `subline msg language <name>`.
    pub fn languages_named(&mut self, name: &str) -> Result<(), String> {
        let languages = &self.languages;
        let found = subline_languages::find(languages.sources(), name);
        let Some(to) = found.and_then(|s| languages.place(&s.id)) else {
            return Err(format!(
                "no input language {name:?} here: {}",
                languages.ids().join(", ")
            ));
        };
        if to == self.languages.now {
            self.engine_chosen();
            self.engines_follow();
            self.osk_board_settle();
        }
        self.languages_go(to);
        Ok(())
    }

    fn languages_go_there(&mut self, to: usize) {
        self.languages_go(if self.languages_secret() {
            self.languages.plain(to)
        } else {
            to
        });
    }

    /// To source `to`; what was being composed is finished in the one now.
    pub fn languages_go(&mut self, to: usize) {
        if to == self.languages.now {
            return;
        }
        self.engine_budget(|state| {
            state.compose_flush();
            state.languages.before = state.languages.now;
            state.languages.turn(to);
            state.engine_chosen();
            state.engines_follow();
        });
        self.languages_settle();
        if self.languages.sources.len() > 2 && self.modal().is_none() {
            let title = self.languages.title(self.languages.now());
            self.osd_language(title);
        }
    }

    fn languages_kept(&self) -> Kept {
        let id = |i: usize| self.languages.sources[i].id.clone();
        Kept {
            now: id(self.languages.now),
            before: id(self.languages.before),
        }
    }

    /// To letters typed with no method, on the layout at hand: a password is to be typed. What it
    /// gives goes to `languages_back` after.
    pub fn languages_plain(&mut self) -> Kept {
        self.compose_flush();
        let kept = self.languages_kept();
        self.languages
            .turn(self.languages.plain(self.languages.now));
        self.osk_letters_back();
        self.languages_settle();
        kept
    }

    pub fn languages_back(&mut self, kept: &Kept) {
        self.compose_flush();
        if let Some(now) = self.languages.place(&kept.now) {
            self.languages.turn(now);
            self.languages.before = self.languages.place(&kept.before).unwrap_or(now);
        }
        self.engines_follow();
        self.osk_letters_back();
        self.languages_settle();
    }

    /// The keymap's group and the keyboard's board follow the language.
    fn languages_settle(&mut self) {
        if !self.languages.in_key {
            self.languages_group_set();
        }
        self.osk_board_settle();
        self.request_redraw();
    }

    fn languages_group_set(&mut self) {
        let group = self.languages.group_of(self.languages.now());
        if group == self.languages.group {
            return;
        }
        self.languages.group = group;
        self.keyboard().with_xkb_state(self, |mut context| {
            context.set_layout(Layout(group as u32));
        });
        self.input_method_mods();
    }

    /// The keyboard goes through a key: until `languages_key_end`, its keymap is not touched.
    pub fn languages_key_begin(&mut self) {
        self.languages.in_key = true;
    }

    /// The key is done with. A layout xkb switched to and stays in brings its language; one held
    /// for as long as a key is does not. `told`: the app has the key and with it the modifiers.
    pub fn languages_key_end(&mut self, told: bool) {
        self.languages.in_key = false;
        let keyboard = self.keyboard();
        // Safety: read within the call; nothing of the state is kept.
        let locked = keyboard.with_xkb_state(self, |context| unsafe {
            let xkb = context.xkb().lock().unwrap();
            xkb.state().serialize_layout(xkb::STATE_LAYOUT_LOCKED)
        }) as usize;
        if locked != self.languages.group
            && let Some(to) = self.languages.of_group(locked)
        {
            self.languages.group = locked;
            self.languages_go_there(to);
            if !told {
                keyboard.advertise_modifier_state(self);
            }
            self.input_method_mods();
        }
        self.languages_group_set();
    }

    /// The OSD's text on a switch.
    fn osd_language(&mut self, title: String) {
        self.osd.language = title;
        self.osd_show(OsdKind::Language);
    }
}
