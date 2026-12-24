//! What the keyboard is made of: the keymap's characters, the chosen style, skin and shape, read again when their files change.

use super::*;

/// What each key position types in the keymap xkb makes of these names; the US layout when xkb
/// cannot make it. The first layout of several. A dead key shows its accent.
pub fn keymap_of(layout: &str, variant: &str, options: &str) -> Keymap {
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    let Some(map) = xkb::Keymap::new_from_names(
        &context,
        "",
        "",
        layout,
        variant,
        (!options.is_empty()).then(|| options.to_owned()),
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    ) else {
        return Keymap::us();
    };
    let sym = |code: u32, level| {
        let syms = map.key_get_syms_by_level(Keycode::new(code + 8), 0, level);
        syms.first().copied()
    };
    let level3 = [RIGHT_ALT]
        .into_iter()
        .chain(1..=255)
        .find(|&code| sym(code, 0) == Some(Keysym::ISO_Level3_Shift));
    // What a key gives with others held depends on its type: xkb says.
    let mut held = [
        level3.map(|key| vec![key]),
        level3.map(|key| vec![key, code::LEFTSHIFT]),
    ]
    .map(|keys| {
        let keys = keys?;
        let mut state = xkb::State::new(&map);
        for key in keys {
            state.update_key(Keycode::new(key + 8), xkb::KeyDirection::Down);
        }
        Some(state)
    });
    let keys: Vec<(u32, [Option<char>; LEVELS])> = (1..=255u32)
        .filter_map(|code| {
            let plain = sym(code, 0).and_then(printable)?;
            let shift = sym(code, 1).and_then(printable).or(Some(plain));
            let [third, fourth] = held.each_mut().map(|state| {
                let sym = state.as_ref()?.key_get_one_sym(Keycode::new(code + 8));
                printable(sym)
            });
            let third = third.filter(|&c| c != plain);
            Some((
                code,
                [
                    Some(plain),
                    shift,
                    third,
                    fourth.filter(|_| third.is_some()),
                ],
            ))
        })
        .collect();
    let name = map.layout_get_name(0).to_owned();
    let name = name.split(" (").next().unwrap_or_default();
    Keymap::new(name, keys, level3)
}

const RIGHT_ALT: u32 = 100;

pub(super) fn printable(sym: Keysym) -> Option<char> {
    match char::from_u32(xkb::keysym_to_utf32(sym)) {
        Some(c) if c != '\0' && !c.is_control() => Some(c),
        _ => Some(match xkb::keysym_get_name(sym).as_str() {
            "dead_grave" => '`',
            "dead_acute" => '´',
            "dead_circumflex" => '^',
            "dead_tilde" => '~',
            "dead_diaeresis" => '¨',
            "dead_cedilla" => '¸',
            "dead_abovering" => '°',
            "dead_caron" => 'ˇ',
            "dead_macron" => '¯',
            "dead_breve" => '˘',
            "dead_doubleacute" => '˝',
            "dead_ogonek" => '˛',
            "dead_abovedot" => '˙',
            _ => return None,
        }),
    }
}

impl Subline {
    /// The keymap changed: the keys show and type what it does.
    pub fn osk_follow_keymap(&mut self, layout: &str, variant: &str, options: &str) {
        let keymap = keymap_of(layout, variant, options);
        if keymap != **self.osk.boards.keymap.keymap() {
            self.osk_boards_make(Arc::new(keymap));
        }
    }

    /// The boards over `keymap`, from their files.
    fn osk_boards_make(&mut self, keymap: Arc<Keymap>) {
        let mut boards = Boards::of(keymap.clone());
        if let Some(language) = self.osk_language_read(KOREAN) {
            let id = boards.korean.id().clone();
            boards.korean = Arc::new(Letters::new(id, language, keymap));
        }
        self.osk.boards = boards;
        self.osk.rearranged += 1;
        self.osk_board_settle();
        self.osk_rearranged();
    }

    /// `osk/languages/<id>.toml` in place of the board that comes with the keyboard, if there is
    /// one; a broken one leaves that board, with one warning for it.
    fn osk_language_read(&mut self, id: &'static str) -> Option<Language> {
        let chosen = self.osk.languages.entry(id).or_default();
        chosen.choose(id, &osk_shape::LANGUAGES);
        // Looked at before it is read: a change while reading is seen the next time.
        chosen.changed();
        let none = chosen.path().is_none_or(|p| !p.exists()).then_some(None);
        crate::settings::picked(
            chosen,
            "keyboard board",
            none,
            |p| osk_shape::load_language(p).map(Some),
            "not a board's name: letters, digits, - and _",
            "the built-in board stays",
        )
        .flatten()
    }

    /// A language's file came, went or changed on disk: read again.
    pub fn osk_languages_poll(&mut self) {
        let first = self.osk.languages.is_empty();
        let changed = self.osk.languages.values_mut().any(Chosen::changed);
        if first || changed {
            self.osk_boards_make(self.osk.boards.keymap.keymap().clone());
        }
    }

    /// A touch at `at`, for the skin's shaders: where on the panel, and now.
    pub(super) fn osk_shader_press(&mut self, at: Point<f64, Logical>) {
        if !self.osk.shaders.any() {
            return;
        }
        let Some((_, rect)) = self.osk_rect() else {
            return;
        };
        let panel = self.osk_panel(rect);
        let x = (at.x - panel.loc.x as f64) / panel.size.w.max(1) as f64;
        let y = 1.0 - (at.y - panel.loc.y as f64) / panel.size.h.max(1) as f64;
        let now = Instant::now();
        let shading = &mut self.osk.shaders;
        shading.presses.push_front(((x as f32, y as f32), now));
        shading.presses.truncate(crate::osk::shader::PRESSES);
        shading.last_touch = Some(now);
    }

    /// Typing a password: behind the lock, in the shell's secret field, or in an app's field whose
    /// content type says so.
    pub fn osk_secret(&self) -> bool {
        self.lock.locked()
            || self.field.as_ref().is_some_and(|f| f.secret())
            || self.text_input_secret()
    }

    /// `keyboard.style_portrait` and `_landscape`: the board of the full-width keyboard and of
    /// the split one; `keyboard.split_width`, how wide the split one's halves are.
    pub fn osk_style_choose(&mut self) {
        let style = |key| Style::named(self.settings.choice(key)).unwrap_or(Style::Mobile);
        let (full, split) = (
            style("keyboard.style_portrait"),
            style("keyboard.style_landscape"),
        );
        let split_width = self.settings.number("keyboard.split_width");
        let arrangement = &mut self.osk.arrangement;
        if (
            arrangement.style,
            arrangement.split_style,
            arrangement.split_width,
        ) != (full, split, split_width)
        {
            (
                arrangement.style,
                arrangement.split_style,
                arrangement.split_width,
            ) = (full, split, split_width);
            self.osk.board.locked = None;
            self.osk.rearranged += 1;
            self.osk_rearranged();
        }
    }

    /// The skin the keyboard is drawn in now: none on the lock or login screen.
    pub(super) fn osk_skin(&self) -> Option<&Skin> {
        self.osk.skin.as_ref().filter(|_| self.modal().is_none())
    }

    pub(super) fn osk_color(&self, role: Role) -> [u8; 4] {
        skinned(self.osk_skin(), role)
    }

    /// `keyboard.skin` names the skin, for the look in use: the look's own keyboard when empty.
    pub fn osk_skin_choose(&mut self) {
        let name = self.settings.text("keyboard.skin").to_owned();
        if self
            .osk
            .skin_file
            .choose(&name, &subline_config::osk_skin::FOLDER)
        {
            self.osk_skin_load();
        }
    }

    pub fn osk_skin_poll(&mut self) {
        if self.osk.skin_file.changed() {
            self.osk_skin_load();
        }
    }

    /// A broken or missing skin leaves the look's keyboard, with one warning for it.
    pub(super) fn osk_skin_load(&mut self) {
        let none = self.osk.skin_file.name().is_empty().then_some(None);
        let skin = crate::settings::picked(
            &mut self.osk.skin_file,
            "keyboard.skin",
            none,
            |p| subline_config::osk_skin::load(p).map(Some),
            "not a skin's name: letters, digits, - and _",
            "the look's keyboard stays",
        )
        .flatten();
        let shaders = skin
            .as_ref()
            .map(|s| self.osk_shaders_load(s))
            .unwrap_or_default();
        let same_shaders = [&shaders.0, &shaders.1].map(|s| s.as_ref().map(|s| s.key))
            == [&self.osk.shaders.background, &self.osk.shaders.keys]
                .map(|s| s.as_ref().map(|s| s.key));
        if skin != self.osk.skin || !same_shaders {
            self.osk.shaders.always = skin
                .as_ref()
                .is_some_and(|s| s.shaders.animate == crate::look::skin::Animate::Always);
            (self.osk.shaders.background, self.osk.shaders.keys) = shaders;
            self.osk.skin = skin;
            self.osk.rearranged += 1;
            self.osk_rearranged();
        }
    }

    /// The shaders `skin` names, read from beside its file and prepared; one that cannot be is
    /// left out with a warning, and the skin drawn without it.
    pub(super) fn osk_shaders_load(
        &self,
        skin: &Skin,
    ) -> (
        Option<crate::osk::shader::Shader>,
        Option<crate::osk::shader::Shader>,
    ) {
        let Some(path) = self.osk.skin_file.path() else {
            return (None, None);
        };
        let load = |file: &Option<String>, texture: bool| {
            let file = file.as_ref()?;
            let values = skin
                .shaders
                .values
                .iter()
                .find(|(f, _)| f == file)
                .map(|(_, v)| v.as_slice())
                .unwrap_or_default();
            let prepared = subline_config::osk_skin::shader_source(path, file, values)
                .and_then(|source| crate::user_shader::prepare(&source));
            match prepared {
                Ok(prepared) => Some(crate::osk::shader::Shader::new(prepared, texture)),
                Err(why) => {
                    tracing::warn!(file, why, "keyboard skin: a shader left out");
                    None
                }
            }
        };
        (
            load(&skin.shaders.background, false),
            load(&skin.shaders.keys, true),
        )
    }

    /// `keyboard.osk_layout` names the shape: the built-in one when empty.
    pub fn osk_shape_choose(&mut self) {
        let name = self.settings.text("keyboard.osk_layout").to_owned();
        if self.osk.shape.choose(&name, &osk_shape::FOLDER) {
            self.osk_shape_load();
        }
    }

    /// The shape's file changed on disk: read again.
    pub fn osk_shape_poll(&mut self) {
        if self.osk.shape.changed() {
            self.osk_shape_load();
        }
    }

    /// A broken or missing file leaves the built-in shape, with one warning for it.
    pub(super) fn osk_shape_load(&mut self) {
        let none = self.osk.shape.name().is_empty().then_some(None);
        let shape = crate::settings::picked(
            &mut self.osk.shape,
            "keyboard.osk_layout",
            none,
            |p| osk_shape::load(p).map(Some),
            "not a shape's name: letters, digits, - and _",
            "the built-in keyboard stays",
        )
        .flatten();
        if shape != self.osk.arrangement.shape {
            self.osk.arrangement.shape = shape;
            self.osk.rearranged += 1;
            self.osk_rearranged();
        }
    }

    pub(super) fn osk_rearranged(&mut self) {
        self.osk.baked.forget();
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keymap_says_what_each_position_types() {
        let de = keymap_of("de", "", "");
        if de == Keymap::us() {
            return; // No xkb data here.
        }
        assert_eq!(
            (de.text(21, 0), de.text(44, 0), de.text(26, 1)),
            (Some("z"), Some("y"), Some("Ü"))
        );
        assert_eq!(de.text(41, 0), Some("^"), "a dead key shows its accent");
        assert_eq!(de.text(86, 0), Some("<"), "the ISO key");
        assert_eq!(keymap_of("fr", "", "").text(16, 0), Some("a"));
        assert_eq!(keymap_of("us", "dvorak", "").text(16, 0), Some("'"));
        assert_eq!(
            keymap_of("nowhere", "", ""),
            Keymap::us(),
            "what xkb cannot make is the US layout"
        );
    }
    /// The layouts languages are typed with, as `layout(variant)`.
    #[rustfmt::skip]
    const LAYOUTS: &[&str] = &[
        "af(ps)", "al", "am(eastern)", "am(phonetic)", "ara", "ara(azerty)", "az", "ba", "bd",
        "bd(probhat)", "be", "bg", "bg(phonetic)", "br", "bt", "by", "ca", "ch", "ch(fr)",
        "cn", "cn(tib)", "cn(ug)", "cz", "cz(qwerty)", "de", "dk", "ee", "epo", "es",
        "es(cat)", "et", "fi", "fr", "fr(oss)", "gb", "ge", "gr", "gr(polytonic)", "hk", "hr",
        "hu", "ie", "il", "il(phonetic)", "in", "in(asm-kagapa)", "in(ben_inscript)",
        "in(guj)", "in(guj-kagapa)", "in(guru)", "in(hin-kagapa)", "in(jhelum)", "in(kan)",
        "in(kan-kagapa)", "in(mal)", "in(mal_enhanced)", "in(mal_lalitha)", "in(mar-kagapa)",
        "in(marathi)", "in(ori)", "in(tam)", "in(tamilnet)", "in(tel)", "in(tel-kagapa)",
        "in(urd-phonetic)", "iq(ku_ara)", "ir", "is", "it", "jp", "ke", "kg", "kh", "kr", "kz",
        "la", "latam", "lk", "lt", "lv", "mk", "mm", "mn", "ng(hausa)", "ng(igbo)",
        "ng(yoruba)", "nl", "no", "np", "ph", "pk", "pk(snd)", "pk(urd-crulp)", "pl", "pt",
        "ro", "rs", "rs(latin)", "ru", "ru(phonetic)", "se", "si", "sk", "sk(qwerty)", "th",
        "th(pat)", "tj", "tm", "tr", "tr(f)", "tr(ku)", "tw", "ua", "us", "us(altgr-intl)",
        "us(dvorak)", "us(intl)", "uz", "uz(latin)", "vn", "za",
    ];

    /// Every letter a layout types, with AltGr as well, is on the board made from it.
    #[test]
    fn a_board_made_from_any_layout_has_all_its_letters() {
        if keymap_of("de", "", "") == Keymap::us() {
            eprintln!("skipped: no xkb data here");
            return;
        }
        let mobile = Arrangement {
            style: Style::Mobile,
            split_style: Style::Mobile,
            ..Arrangement::default()
        };
        for name in LAYOUTS {
            let (layout, variant) = name.split_once('(').unwrap_or((name, ""));
            let keymap = keymap_of(layout, variant.trim_end_matches(')'), "");
            let board = Letters::of_keymap(Arc::new(keymap.clone()));
            let typed: Vec<&str> = (1..255)
                .flat_map(|code| (0..LEVELS).map(move |level| (code, level)))
                .filter_map(|(code, level)| keymap.text(code, level))
                .filter(|text| subline_osk_layout::is_letter(text))
                .collect();
            assert!(typed.len() >= 26, "{name}: {typed:?}");
            for (form, size) in [(Form::Full, (952.0, 250.0)), (Form::Split, (1520.0, 250.0))] {
                let view = View {
                    arrangement: &mobile,
                    letters: &board,
                    keys_only: false,
                    form,
                    size,
                };
                let mut reached = std::collections::HashSet::new();
                for layer in [Layer::Letters, Layer::LettersShift] {
                    let keys = view.keys(layer);
                    let mut across = BTreeMap::new();
                    for key in &keys {
                        *across.entry(key.rect.1.round() as i32).or_insert(0) += 1;
                    }
                    assert!(across.len() <= 5, "{name}: four rows and the bottom one");
                    assert!(across.values().all(|&n| n <= 14), "{name}: {across:?}");
                    for key in &keys {
                        let more = view.alternates(layer, key, false);
                        for key in std::iter::once(key).chain(&more) {
                            if let Action::Type(typed) = &key.action
                                && let Gives::Text(text) = &typed.gives
                            {
                                reached.insert(text.clone());
                            }
                        }
                    }
                }
                let missing: Vec<_> = typed.iter().filter(|t| !reached.contains(**t)).collect();
                assert!(missing.is_empty(), "{name} {form:?}: no {missing:?}");
            }
        }
    }
}
