//! Where the keyboard is and whether it is wanted: its rect, the edge pull, showing and putting it away as text fields come and go.

use super::*;
use crate::input::FieldTold;
use subline_config::KeyboardShow;

impl Subline {
    /// The key area. It stops short of the bottom-edge zone, which stays the shell's.
    pub(super) fn osk_form(&self) -> Option<(Form, Rectangle<i32, Logical>)> {
        Some(self.osk_form_in(self.osk_view()?))
    }

    /// On the input pad it is whole and down to the bottom, held sideways as high as
    /// `input_pad.keys_share` of the pad.
    pub fn osk_form_in(&self, view: Rectangle<i32, Logical>) -> (Form, Rectangle<i32, Logical>) {
        let pad = self
            .input_pad_display()
            .and_then(|i| self.space.output_geometry(&self.displays.list[i].output));
        if pad == Some(view) {
            let h = if view.size.w > view.size.h {
                (view.size.h as f64 * self.settings.number("input_pad.keys_share")) as i32
            } else {
                self.osk_height(Form::Full, view)
            };
            return (
                Form::Full,
                Rectangle::new(
                    (view.loc.x, view.loc.y + view.size.h - h).into(),
                    (view.size.w, h).into(),
                ),
            );
        }
        let form = if view.size.w > view.size.h {
            Form::Split
        } else {
            Form::Full
        };
        let config = &self.recognizer.config;
        let edge =
            (config.edge_mm * view.size.h as f64 / config.screen_mm.1).ceil() as i32 + EDGE_GAP;
        let h = self.osk_height(form, view);
        let y = view.loc.y + view.size.h - edge - h;
        (
            form,
            Rectangle::new((view.loc.x, y).into(), (view.size.w, h).into()),
        )
    }

    /// Five rows of the 60% board, times `keyboard.height_portrait` or `_landscape`, and never
    /// more than 45% of the view.
    pub(super) fn osk_height(&self, form: Form, view: Rectangle<i32, Logical>) -> i32 {
        let times = self.settings.number(if form == Form::Full {
            "keyboard.height_portrait"
        } else {
            "keyboard.height_landscape"
        });
        (ROW_H * ROWS * times).min(view.size.h as f64 * 0.45) as i32
    }

    pub(super) fn osk_panel(&self, keys: Rectangle<i32, Logical>) -> Rectangle<i32, Logical> {
        let view = self.osk_view().unwrap_or(keys);
        let bottom = view.loc.y
            + view.size.h
            + (keys.loc.y - self.osk_form().map_or(keys.loc.y, |f| f.1.loc.y));
        Rectangle::new(keys.loc, (keys.size.w, bottom - keys.loc.y).into())
    }

    pub fn osk_rect(&self) -> Option<(Form, Rectangle<i32, Logical>)> {
        let reveal = self.osk.reveal(self.frame);
        if reveal <= 0.0 {
            return None;
        }
        let (form, mut rect) = self.osk_form()?;
        let view = self.osk_view()?;
        // It comes from where it was called: the right edge, or below.
        if self.osk.from_side {
            rect.loc.x += ((1.0 - reveal) * view.size.w as f64).round() as i32;
        } else {
            let travel = view.loc.y + view.size.h - rect.loc.y;
            rect.loc.y += ((1.0 - reveal) * travel as f64).round() as i32;
        }
        Some((form, rect))
    }

    /// The top of the keyboard as it stands when up, on its display.
    pub fn osk_top(&self) -> Option<i32> {
        self.osk_form().map(|(_, r)| r.loc.y)
    }

    /// Where the keys are on the keyboard at `rect`: under the candidates' strip.
    pub(super) fn osk_key_area(&self, rect: Rectangle<i32, Logical>) -> Rectangle<i32, Logical> {
        let strip = Size::from((0, self.candidates_strip_height().min(rect.size.h)));
        Rectangle::new(rect.loc + strip.to_point(), rect.size - strip)
    }

    /// The keyboard's keys as they show, in the key area `area`.
    pub(super) fn osk_shown_keys(&self, form: Form, area: Rectangle<i32, Logical>) -> View<'_> {
        let size = (area.size.w as f64, area.size.h as f64);
        View::new(&self.osk.arrangement, &self.osk.board, form, size)
    }

    pub(super) fn osk_keys(&self, form: Form, area: Rectangle<i32, Logical>) -> Vec<Key> {
        self.osk_shown_keys(form, area)
            .keys(self.osk.board.shown_layer())
    }

    /// How far the cell view rises so a cursor of `cursor_bottom` (logical y) clears the keyboard.
    pub fn osk_shift(&self, cursor_bottom: i32) -> f64 {
        let Some((_, full)) = self.osk_form() else {
            return 0.0;
        };
        let reveal = self.osk.reveal(self.frame);
        let limit = full.loc.y - MARGIN;
        (cursor_bottom - limit).max(0) as f64 * reveal
    }

    /// Whether the keyboard is to be up. An app's text input is behind the overview and home: the
    /// keyboard waits for the cell view. A shell field there types with it; the lock's panel calls
    /// it up when it follows.
    pub(super) fn osk_wanted(&self) -> bool {
        if self.input_pad_display().is_some() {
            return self.input_pad.keys;
        }
        let display = self.osk_display();
        let on_cell_view =
            display.is_some_and(|i| self.view_of_display(i) == subline_ipc::View::Cell);
        let field = self.field.as_ref().is_some_and(|f| !f.purpose.in_panel());
        // A drawer is typed into over home as over the cell view.
        let shown = on_cell_view
            || self
                .text_inputs
                .focus()
                .and_then(|s| self.window_for_surface(s))
                .is_some_and(|w| self.drawer_display(&w).is_some());
        let typing = field || (shown && self.text_inputs.active().is_some() && !self.lock.locked());
        let lock = self.lock_wants_keys() && !self.osk.dismissed;
        // The own lock and the greeter have no other keyboard to be typed into.
        let own = self.greeter.is_some() || self.lock.own();
        display.is_some()
            && (own || self.settings.flag("shell.osk"))
            && ((typing && !self.osk.dismissed && self.osk_auto()) || self.osk.manual || lock)
    }

    pub fn osk_aim(&mut self) {
        self.osk_follow_target();
        // A finger holds it where a pull has it.
        if self.osk.slide.is_held() {
            return;
        }
        let display = self.osk_display();
        let wanted = self.osk_wanted();
        if wanted && let Some(i) = display {
            let output = self.displays.list[i].output.clone();
            if self.displays.osk.as_ref() != Some(&output) && self.osk.is_up() {
                self.osk.slide = Slide::at(0.0);
            }
            self.displays.osk = Some(output);
        }
        let target = if wanted { 1.0 } else { 0.0 };
        if target != self.osk.slide.target {
            self.providers
                .key_sounds_hold(wanted && self.settings.flag("keyboard.sound"));
            self.osk
                .slide
                .aim(target, Instant::now(), self.recognizer.config.spring_omega);
            if !wanted {
                self.osk_release_held();
                self.osk_menu_close();
            }
        }
    }

    /// The keyboard held at `value` (0..1) on the display at hand, by a finger pulling it up.
    pub fn osk_follow(&mut self, value: f64) {
        self.osk_hold(value, false);
    }

    /// `from_side`: held coming in from the right edge rather than from below.
    pub(super) fn osk_hold(&mut self, value: f64, from_side: bool) {
        if let Some(output) = self.current_output().cloned() {
            if self.displays.osk.as_ref() != Some(&output) && !self.osk.slide.is_held() {
                self.osk.slide = Slide::at(0.0);
            }
            self.displays.osk = Some(output);
        }
        self.osk.from_side = from_side;
        self.osk.slide.hold(value);
        self.relayout();
        self.request_redraw();
    }

    /// The keyboard's reveal per unit of the edge's progress (screen heights) coming in from the side.
    pub(super) fn osk_side_per_progress(&self) -> f64 {
        self.extent(subline_gesture::Axis::Vertical)
            / self.extent(subline_gesture::Axis::Horizontal)
    }

    /// The right edge pulled `progress` inward: a keyboard that is down comes in with the finger.
    pub fn osk_edge_drag(&mut self, progress: f64) {
        if self.osk.is_up()
            || !self.settings.flag("shell.osk")
            || self.input_pad_display().is_some()
        {
            return;
        }
        let value = (progress * self.osk_side_per_progress()).min(1.0);
        self.osk_hold(value, true);
    }

    /// The pull that calls the keyboard let go of at `velocity` (progress/s), landing `open` or
    /// not. Whether the pull held the keyboard, which then goes on from where the finger left it.
    pub fn osk_edge_let_go(&mut self, open: bool, velocity: f64) -> bool {
        if !(self.osk.slide.is_held() && self.osk.from_side) {
            return false;
        }
        let velocity = velocity * self.osk_side_per_progress();
        if open {
            self.osk.manual = true;
            self.osk.dismissed = false;
        }
        self.osk_let_go(velocity);
        true
    }

    /// Let go of by the finger: on to where it is wanted, at the finger's speed.
    pub fn osk_let_go(&mut self, velocity: f64) {
        if !self.osk.slide.is_held() {
            self.osk_aim();
            return;
        }
        let target = if self.osk_wanted() { 1.0 } else { 0.0 };
        self.osk.slide.go(
            target,
            velocity,
            Instant::now(),
            self.recognizer.config.spring_omega,
        );
        if target == 0.0 {
            self.osk_release_held();
        }
        self.relayout();
    }

    /// Whether the keyboard comes up by itself for something to type into.
    pub fn osk_auto(&self) -> bool {
        match self.settings.chosen("keyboard.show") {
            KeyboardShow::Auto => !self.input.keyboard_attached,
            KeyboardShow::Typing => true,
            KeyboardShow::Manual => false,
        }
    }

    /// A physical keyboard came or went. Pulled out while typing, the on-screen one comes back
    /// even if it was put away.
    pub fn osk_keyboard_changed(&mut self) {
        if !self.input.keyboard_attached
            && self.settings.chosen::<KeyboardShow>("keyboard.show") == KeyboardShow::Auto
        {
            self.osk_wake();
        } else {
            self.osk_aim();
            self.relayout();
        }
        self.request_redraw();
    }

    pub(super) fn osk_release_held(&mut self) {
        self.osk.cursor = None;
        let held: Vec<u32> = self
            .osk
            .touches
            .iter_mut()
            .flat_map(|t| std::mem::take(&mut t.held))
            .collect();
        for code in held.into_iter().rev() {
            self.osk_send(code, KeyState::Released);
        }
    }

    /// The app's text input is another, or the same one anew: what was for the one before is
    /// dropped.
    pub fn text_input_changed(&mut self, was: bool, now: bool) {
        if now && !was {
            self.osk.dismissed = false;
            if !self.osk.is_up() {
                self.osk.from_side = false;
            }
        }
        self.text_inputs.renew();
        // What is typed into the shell's own field stays, and so does what a finger is about to
        // type where nothing was typed into: Qt enables only as it hears of a key.
        if (was || self.osk.cursor.is_some()) && self.field.is_none() {
            self.typed_into_over();
        }
        self.input_method_sync();
        self.osk_aim();
        self.osk_board_settle();
        self.relayout();
    }

    /// The keyboard focus moved; what was composed was finished before (`keyboard_focus_update`).
    pub fn text_input_focus(
        &mut self,
        surface: Option<smithay::reexports::wayland_server::protocol::wl_surface::WlSurface>,
    ) {
        self.text_inputs.set_focus(surface);
        self.input.keys.field_told = FieldTold::Known;
        self.input.keys.enable_due = false;
        self.input_method_sync();
        self.osk_aim();
        self.osk_board_settle();
    }

    /// Something to type into came or went: the keyboard follows, unless put away by hand.
    pub fn osk_wake(&mut self) {
        self.osk.dismissed = false;
        self.osk_aim();
        self.relayout();
    }

    /// A physical keyboard is typing: the on-screen one stays down.
    pub fn osk_put_away(&mut self) {
        self.osk.dismissed = true;
        self.osk.manual = false;
        self.osk_aim();
        self.relayout();
    }

    pub fn osk_show(&mut self) {
        self.osk.dismissed = false;
        self.osk.manual = true;
        self.osk_aim();
        self.relayout();
    }

    /// The letters the keyboard is to show: which board belongs to the language in use is said
    /// here alone.
    fn osk_board_pick(&self) -> Arc<Letters> {
        let boards = &self.osk.boards[self.languages.at()];
        let bare =
            (self.languages_secret() || self.engine_missing()) && boards.letters().shows_method();
        if bare {
            &boards.plain
        } else {
            boards.letters()
        }
        .clone()
    }

    /// A touch or key event begins: until `osk_event_end`, given what this returns, the board
    /// stays, whatever is picked.
    pub fn osk_event_begin(&mut self) -> bool {
        std::mem::replace(&mut self.osk.busy, true)
    }

    pub fn osk_event_end(&mut self, outer: bool) {
        self.osk.busy = outer;
        self.osk_board_settle();
    }

    /// The board follows the language picked and the place typed into, unless an event is being
    /// handled. When the letters change, what fingers held is let go of: they landed on other keys.
    pub fn osk_board_settle(&mut self) {
        if self.osk.busy {
            return;
        }
        self.candidates_strip_settle();
        let (letters, keys_only) = (self.osk_board_pick(), self.osk_only_keys());
        let board = &self.osk.board;
        let other = !Arc::ptr_eq(&board.letters, &letters);
        if !other && board.keys_only == keys_only {
            return;
        }
        if other || board.letters.composed() {
            self.osk_touches_drop();
        }
        let board = &mut self.osk.board;
        board.keys_only = keys_only;
        if other {
            board.show(letters);
        }
        self.request_redraw();
    }

    /// The fingers on the keys do nothing more, and what they held is released.
    pub fn osk_touches_drop(&mut self) {
        let outer = std::mem::replace(&mut self.osk.busy, true);
        self.osk_release_held();
        self.osk.busy = outer;
        for touch in &mut self.osk.touches {
            if touch.menu.is_none() {
                (touch.done, touch.swiped) = (true, true);
                (touch.popup, touch.flick) = (None, None);
            }
        }
        self.osk.board.let_go();
    }

    /// The letters show, not shifted, whatever page was up.
    pub fn osk_letters_back(&mut self) {
        self.osk.board.letters_back();
    }

    pub fn osk_latin_only(&self) -> bool {
        self.osk.board.keys_only
    }

    /// Where it types takes no text but keys. The outside input method composes from keys, so
    /// with it the letters picked stand.
    fn osk_only_keys(&self) -> bool {
        !self.typing()
            && !self.lock.locked()
            && self.text_owner() != crate::input::TextOwner::External
    }

    /// The letters follow the place typed into: one that takes no text gets keys, and the
    /// keyboard shows what those type.
    fn osk_follow_target(&mut self) {
        if self.osk.board.keys_only != self.osk_only_keys() {
            self.compose_flush();
            self.osk_board_settle();
        }
    }
}
