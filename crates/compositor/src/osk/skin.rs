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
        return Keymap::US;
    };
    Keymap::new((1..=255u32).filter_map(|code| {
        let at = |level| {
            map.key_get_syms_by_level(Keycode::new(code + 8), 0, level)
                .first()
                .copied()
                .and_then(printable)
        };
        let plain = at(0)?;
        Some((code, [Some(plain), at(1).or(Some(plain))]))
    }))
}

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
    /// The keymap changed: the Latin keys show and type what it does.
    pub fn osk_follow_keymap(&mut self, layout: &str, variant: &str, options: &str) {
        let keymap = keymap_of(layout, variant, options);
        if keymap != self.osk.arrangement.keymap {
            self.osk.arrangement.keymap = keymap;
            self.osk.rearranged += 1;
            self.osk_rearranged();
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

    /// The skin the keyboard is drawn in now: none behind the lock, which keeps its black keys.
    pub(super) fn osk_skin(&self) -> Option<&Skin> {
        self.osk.skin.as_ref().filter(|_| !self.lock.locked())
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
        if de == Keymap::US {
            return; // No xkb data here.
        }
        assert_eq!(
            (de.char(21, false), de.char(44, false), de.char(26, true)),
            (Some('z'), Some('y'), Some('Ü'))
        );
        assert_eq!(de.char(41, false), Some('^'), "a dead key shows its accent");
        assert_eq!(de.char(86, false), Some('<'), "the ISO key");
        assert_eq!(keymap_of("fr", "", "").char(16, false), Some('a'));
        assert_eq!(keymap_of("us", "dvorak", "").char(16, false), Some('\''));
        assert_eq!(
            keymap_of("nowhere", "", ""),
            Keymap::US,
            "what xkb cannot make is the US layout"
        );
    }
}
