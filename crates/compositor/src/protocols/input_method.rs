//! input-method-v2: an outside input method (fcitx5) composing for the app's text input.
//! One per seat. While it owns text input (`keyboard.input_method`) it is activated for the
//! active text input, its keyboard grab gets the keys no shortcut took (`input.rs`), and its
//! popup stands under the text cursor, drawn just in front of the window typed into.

use smithay::{
    backend::renderer::{
        ImportAll, ImportMem, Renderer,
        element::{
            Kind,
            surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
            utils::RescaleRenderElement,
        },
    },
    desktop::{
        Window,
        utils::{bbox_from_surface_tree, send_frames_surface_tree},
    },
    input::keyboard::{KeymapFile, ModifiersState, SerializedMods},
    output::Output,
    reexports::{
        wayland_protocols::wp::text_input::zv3::server::zwp_text_input_v3::ZwpTextInputV3,
        wayland_protocols_misc::zwp_input_method_v2::server::{
            zwp_input_method_keyboard_grab_v2::{self, ZwpInputMethodKeyboardGrabV2},
            zwp_input_method_manager_v2::{self, ZwpInputMethodManagerV2},
            zwp_input_method_v2::{self, ZwpInputMethodV2},
            zwp_input_popup_surface_v2::{self, ZwpInputPopupSurfaceV2},
        },
        wayland_server::{
            Client, DataInit, DisplayHandle, New, Resource,
            backend::ClientId,
            protocol::{
                wl_keyboard::{KeyState, KeymapFormat},
                wl_surface::WlSurface,
            },
        },
    },
    utils::{Logical, Physical, Point, Rectangle, SERIAL_COUNTER, Scale},
    wayland::{Dispatch2, GlobalDispatch2, compositor},
};

use crate::{render::ShellElement, state::Subline};
use subline_config::Composer;

const POPUP_ROLE: &str = "zwp_input_popup_surface_v2";

pub struct InputMethodGlobal;
pub struct InputMethodManagerData;
pub struct InputMethodData;
pub struct KeyboardGrabData;
pub struct PopupData;

/// What the input method asked for since its last commit.
#[derive(Debug, Default)]
struct Incoming {
    commit: Option<String>,
    preedit: Option<(String, i32, i32)>,
    delete: Option<(u32, u32)>,
}

#[derive(Debug)]
struct BoundMethod {
    object: ZwpInputMethodV2,
    /// Done events sent.
    done: u32,
    active: Option<Active>,
    incoming: Incoming,
    /// What it shows of the word it composes.
    shown: String,
    grab: Option<ZwpInputMethodKeyboardGrabV2>,
    /// What the grab was last told of the modifiers.
    mods: Option<SerializedMods>,
}

/// What the input method composes for.
#[derive(Debug)]
struct Active {
    text_input: ZwpTextInputV3,
    /// The text input's lifetime (`TextInputs::epoch`).
    epoch: u64,
    /// The first of its done events that was about this: text for one before is not for here.
    since: u32,
}

#[derive(Debug)]
struct Popup {
    object: ZwpInputPopupSurfaceV2,
    surface: WlSurface,
    /// Where it stands, from the origin of the text input's surface.
    at: Point<i32, Logical>,
    /// The text cursor last told, popup-local.
    told: Option<Rectangle<i32, Logical>>,
    entered: Option<Output>,
}

#[derive(Debug, Default)]
pub struct InputMethod {
    bound: Option<BoundMethod>,
    popups: Vec<Popup>,
}

impl BoundMethod {
    fn tell_mods(&mut self, mods: SerializedMods) {
        if let Some(grab) = &self.grab
            && self.mods != Some(mods)
        {
            grab.modifiers(
                SERIAL_COUNTER.next_serial().into(),
                mods.depressed,
                mods.latched,
                mods.locked,
                mods.layout_effective,
            );
            self.mods = Some(mods);
        }
    }
}

impl InputMethod {
    pub fn is_bound(&self) -> bool {
        self.bound.is_some()
    }

    /// Active with its keyboard grabbed: the keys are its.
    pub fn grabbing(&self) -> bool {
        self.bound
            .as_ref()
            .is_some_and(|b| b.active.is_some() && b.grab.is_some())
    }

    /// The client that holds it.
    pub fn client(&self) -> Option<smithay::reexports::wayland_server::backend::ClientId> {
        self.bound
            .as_ref()
            .and_then(|b| b.object.client())
            .map(|c| c.id())
    }

    fn active(&self) -> bool {
        self.bound.as_ref().is_some_and(|b| b.active.is_some())
    }
}

/// Where a popup by the text cursor may go: the display and its view, the corner of the window's
/// surface, and the line it ends over.
struct TextPlace {
    output: Output,
    view: Rectangle<i32, Logical>,
    origin: Point<i32, Logical>,
    bottom: i32,
    /// From the surface's corner, where the app tells it.
    cursor: Option<Rectangle<i32, Logical>>,
}

/// The text cursor on the screen, and the room around it under the top bar and over the on-screen
/// keyboard.
#[derive(Clone)]
pub struct TextCursor {
    pub output: Output,
    pub at: Rectangle<i32, Logical>,
    pub room: Rectangle<i32, Logical>,
}

impl Subline {
    /// Whether the outside input method composes for apps rather than the built-in one.
    pub fn input_method_external(&self) -> bool {
        match self.settings.chosen("keyboard.input_method") {
            Composer::Builtin => false,
            Composer::External => true,
            Composer::Auto => self.input_method.is_bound(),
        }
    }

    /// Activates the input method for the active text input, or deactivates it, as who owns text
    /// input and the focus say.
    pub fn input_method_sync(&mut self) {
        let target = match self.input_method_external() && !self.text_input_secret() {
            true => self.text_inputs.active().map(|(ti, _)| ti.clone()),
            false => None,
        };
        let epoch = self.text_inputs.epoch();
        let Some(bound) = &mut self.input_method.bound else {
            return;
        };
        let same = match (&bound.active, &target) {
            (Some(active), Some(ti)) => active.text_input == *ti && active.epoch == epoch,
            (None, None) => true,
            (Some(_), None) | (None, Some(_)) => false,
        };
        if same {
            return;
        }
        bound.shown.clear();
        if bound.active.take().is_some() {
            bound.object.deactivate();
            bound.object.done();
            bound.done = bound.done.wrapping_add(1);
        }
        if let Some(ti) = target {
            tracing::debug!("input method activated");
            bound.incoming = Incoming::default();
            bound.object.activate();
            let state = self.text_inputs.state_of(&ti);
            let bound = self.input_method.bound.as_mut().unwrap();
            if let Some((text, cursor, anchor)) = state.surrounding {
                bound.object.surrounding_text(text, cursor, anchor);
            }
            if let Some((hint, purpose)) = state.content {
                bound.object.content_type(hint, purpose);
            }
            bound.object.done();
            bound.done = bound.done.wrapping_add(1);
            bound.active = Some(Active {
                text_input: ti,
                epoch,
                since: bound.done,
            });
            self.input_popups_place();
        }
        self.request_redraw();
    }

    /// The active text input committed new state: the input method hears of it.
    pub fn input_method_text_input(
        &mut self,
        ti: &ZwpTextInputV3,
        pending: &crate::protocols::text_input::Pending,
    ) {
        let Some(bound) = self
            .input_method
            .bound
            .as_mut()
            .filter(|b| b.active.as_ref().is_some_and(|a| a.text_input == *ti))
        else {
            return;
        };
        if let Some((text, cursor, anchor)) = pending.surrounding.clone() {
            bound.object.surrounding_text(text, cursor, anchor);
        }
        if let Some(cause) = pending.cause {
            bound.object.text_change_cause(cause);
        }
        if let Some((hint, purpose)) = pending.content {
            bound.object.content_type(hint, purpose);
        }
        bound.object.done();
        bound.done = bound.done.wrapping_add(1);
        if pending.cursor.is_some() {
            self.input_popups_place();
        }
    }

    /// A key for the input method's grab; its release follows it there.
    pub fn input_method_key(&mut self, code: u32, pressed: bool, mods: &ModifiersState, time: u32) {
        let Some(bound) = &mut self.input_method.bound else {
            return;
        };
        let Some(grab) = &bound.grab else { return };
        let state = if pressed {
            KeyState::Pressed
        } else {
            KeyState::Released
        };
        grab.key(
            SERIAL_COUNTER.next_serial().into(),
            time,
            code.saturating_sub(8),
            state,
        );
        bound.tell_mods(mods.serialized);
    }

    /// The layout changed, not by a key the grab has: it reads the next one with it.
    pub fn input_method_mods(&mut self) {
        let mods = self.keyboard().modifier_state().serialized;
        if let Some(bound) = &mut self.input_method.bound {
            bound.tell_mods(mods);
        }
    }

    /// Where `window`, holding the active text input, is for a popup by its text cursor.
    fn text_place(&self, window: &Window) -> Option<TextPlace> {
        let output = self.display_showing(window)?;
        let view = self.space.output_geometry(&output)?;
        let origin = self.space.element_geometry(window)?.loc - window.geometry().loc;
        let cursor = self.text_inputs.active().and_then(|(_, c)| c);
        let at_cursor = origin + cursor.unwrap_or_default().loc;
        let mut bottom = view.loc.y + view.size.h;
        if self.osk.is_up()
            && let Some(top) = self
                .osk_top()
                .filter(|_| self.osk_view().is_some_and(|v| v.contains(at_cursor)))
        {
            bottom = bottom.min(top);
        }
        Some(TextPlace {
            output,
            view,
            origin,
            bottom,
            cursor,
        })
    }

    /// Of an app that does not tell its cursor, the middle of the room's bottom.
    pub fn text_cursor_place(&self) -> Option<TextCursor> {
        let window = self.window_for_surface(self.text_inputs.focus()?)?;
        let place = self.text_place(&window)?;
        let top = place.view.loc.y + self.insets_of(&place.output).top;
        let room = Rectangle::new(
            (place.view.loc.x, top).into(),
            (place.view.size.w, (place.bottom - top).max(0)).into(),
        );
        let at = match place.cursor {
            Some(cursor) => Rectangle::new(place.origin + cursor.loc, cursor.size),
            None => Rectangle::new(
                (room.loc.x + room.size.w / 2, place.bottom).into(),
                Default::default(),
            ),
        };
        Some(TextCursor {
            output: place.output,
            at,
            room,
        })
    }

    /// Puts each of the input method's popups under the text cursor, above it if there is no room
    /// below (the display's bottom or the on-screen keyboard), kept inside the display sideways.
    pub fn input_popups_place(&mut self) {
        let Some(window) = self.input_popup_window() else {
            return;
        };
        let Some(TextPlace {
            output,
            view,
            origin,
            bottom,
            cursor,
        }) = self.text_place(&window)
        else {
            return;
        };
        let cursor = cursor.unwrap_or_default();
        for popup in &mut self.input_method.popups {
            let size = bbox_from_surface_tree(&popup.surface, (0, 0)).size;
            let mut at = Point::from((cursor.loc.x, cursor.loc.y + cursor.size.h));
            if origin.y + at.y + size.h > bottom {
                at.y = cursor.loc.y - size.h;
            }
            let right = view.loc.x + view.size.w - size.w;
            at.x = (origin.x + at.x).min(right).max(view.loc.x) - origin.x;
            popup.at = at;
            let told = Rectangle::new(cursor.loc - at, cursor.size);
            if popup.told != Some(told) {
                popup
                    .object
                    .text_input_rectangle(told.loc.x, told.loc.y, told.size.w, told.size.h);
                popup.told = Some(told);
            }
            if popup.entered.as_ref() != Some(&output) {
                if let Some(old) = popup.entered.replace(output.clone()) {
                    old.leave(&popup.surface);
                }
                output.enter(&popup.surface);
            }
        }
        self.queue_redraw(&output);
    }

    /// A surface committed: if it is a popup's, it is placed again for its new size.
    pub fn input_popup_commit(&mut self, surface: &WlSurface) {
        if self
            .input_method
            .popups
            .iter()
            .any(|p| &p.surface == surface)
        {
            self.input_popups_place();
        }
    }

    /// The window the input method's popups belong to: the one holding the active text input.
    pub fn input_popup_window(&self) -> Option<Window> {
        if !self.input_method.active() || self.input_method.popups.is_empty() {
            return None;
        }
        self.window_for_surface(self.text_inputs.focus()?)
    }
}

impl InputMethod {
    /// The popups, over a window whose surface starts at `origin`, front first.
    pub fn popup_elements<R>(
        &self,
        renderer: &mut R,
        origin: Point<i32, Physical>,
        scale: Scale<f64>,
        zoom: f64,
        alpha: f32,
    ) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + 'static,
    {
        let mut elements = Vec::new();
        for popup in self.popups.iter().rev() {
            let at = origin + popup.at.to_f64().to_physical_precise_round(scale);
            for element in render_elements_from_surface_tree::<R, WaylandSurfaceRenderElement<R>>(
                renderer,
                &popup.surface,
                at,
                scale,
                alpha,
                Kind::Unspecified,
            ) {
                elements.push(ShellElement::Window(RescaleRenderElement::from_element(
                    element, origin, zoom,
                )));
            }
        }
        elements
    }
}

impl Subline {
    /// Frame callbacks for the popups shown on `output`.
    pub fn input_popup_frames(
        &self,
        output: &Output,
        time: std::time::Duration,
        throttle: std::time::Duration,
    ) {
        let Some(window) = self.input_popup_window() else {
            return;
        };
        if self.display_showing(&window).as_ref() != Some(output) {
            return;
        }
        for popup in &self.input_method.popups {
            send_frames_surface_tree(&popup.surface, output, time, Some(throttle), |_, _| {
                Some(output.clone())
            });
        }
    }

    fn input_method_commit(&mut self, serial: u32) {
        let Some(bound) = &mut self.input_method.bound else {
            return;
        };
        let incoming = std::mem::take(&mut bound.incoming);
        let Some(active) = &bound.active else {
            return;
        };
        // The count wraps: behind is less than half of it back.
        if serial.wrapping_sub(active.since) > u32::MAX / 2 {
            tracing::debug!("input method commit for a text input that is gone");
            return;
        }
        if serial != bound.done {
            tracing::debug!(
                serial,
                done = bound.done,
                "input method commit for an older state"
            );
        }
        let (preedit, begin, end) = incoming.preedit.unwrap_or_default();
        bound.shown.clone_from(&preedit);
        self.text_inputs.deliver(
            incoming.delete,
            incoming.commit.as_deref().unwrap_or(""),
            &preedit,
            (begin, end),
        );
    }

    /// What the input method composes is typed as it shows, and it starts anew.
    pub fn input_method_finish(&mut self) {
        let Some(bound) = &mut self.input_method.bound else {
            return;
        };
        let shown = std::mem::take(&mut bound.shown);
        if !shown.is_empty() {
            self.text_inputs.send(&shown, "");
            self.text_inputs.renew();
            self.input_method_sync();
        }
    }

    /// The keymap changed: the grab reads its keys with the new one.
    pub fn input_method_keymap(&mut self) {
        let grab = self.input_method.bound.as_mut().and_then(|bound| {
            bound.mods = None;
            bound.grab.clone()
        });
        if let Some(grab) = grab {
            self.input_method_keymap_send(&grab);
            self.input_method_mods();
        }
    }

    fn input_method_keymap_send(&mut self, grab: &ZwpInputMethodKeyboardGrabV2) {
        // Safety: the keymap is only read into a file within the call.
        let keymap = self.keyboard().with_xkb_state(self, |context| unsafe {
            KeymapFile::new(context.xkb().lock().unwrap().keymap())
        });
        if let Err(err) = keymap.with_fd(false, |fd, size| {
            grab.keymap(KeymapFormat::XkbV1, fd, size as u32)
        }) {
            tracing::warn!(?err, "input method: keymap not sent");
        }
    }

    fn input_method_grab(&mut self, grab: ZwpInputMethodKeyboardGrabV2) {
        self.input_method_keymap_send(&grab);
        let s = &self.settings;
        grab.repeat_info(
            s.number("keyboard.repeat_rate") as i32,
            s.number("keyboard.repeat_delay_ms") as i32,
        );
        if let Some(bound) = &mut self.input_method.bound {
            bound.mods = None;
            bound.grab = Some(grab);
        }
        self.input_method_mods();
    }

    fn input_method_gone(&mut self) {
        self.input_method.bound = None;
        self.input_method.popups.clear();
        self.input.keys.grab_lost();
        self.input_method_sync_builtin();
        self.request_redraw();
    }

    /// Who composes changed hands: what the built-in composition held is finished, and the
    /// input method is activated or let go.
    pub fn input_method_sync_builtin(&mut self) {
        if self.input_method_external() {
            self.compose_flush();
        }
        self.input_method_sync();
    }
}

impl GlobalDispatch2<ZwpInputMethodManagerV2, Subline> for InputMethodGlobal {
    fn bind(
        &self,
        _state: &mut Subline,
        _handle: &DisplayHandle,
        _client: &Client,
        resource: New<ZwpInputMethodManagerV2>,
        data_init: &mut DataInit<'_, Subline>,
    ) {
        data_init.init(resource, InputMethodManagerData);
    }

    fn can_view(&self, client: &Client) -> bool {
        super::unrestricted(client)
    }
}

impl Dispatch2<ZwpInputMethodManagerV2, Subline> for InputMethodManagerData {
    fn request(
        &self,
        state: &mut Subline,
        _client: &Client,
        _resource: &ZwpInputMethodManagerV2,
        request: zwp_input_method_manager_v2::Request,
        _dhandle: &DisplayHandle,
        data_init: &mut DataInit<'_, Subline>,
    ) {
        if let zwp_input_method_manager_v2::Request::GetInputMethod { input_method, .. } = request {
            let object = data_init.init(input_method, InputMethodData);
            if state.input_method.bound.is_some()
                || state.settings.chosen::<Composer>("keyboard.input_method") == Composer::Builtin
            {
                object.unavailable();
                return;
            }
            tracing::info!("input method bound");
            state.input_method.bound = Some(BoundMethod {
                object,
                done: 0,
                active: None,
                incoming: Incoming::default(),
                shown: String::new(),
                grab: None,
                mods: None,
            });
            state.input_method_sync_builtin();
        }
    }
}

impl Dispatch2<ZwpInputMethodV2, Subline> for InputMethodData {
    fn request(
        &self,
        state: &mut Subline,
        _client: &Client,
        resource: &ZwpInputMethodV2,
        request: zwp_input_method_v2::Request,
        _dhandle: &DisplayHandle,
        data_init: &mut DataInit<'_, Subline>,
    ) {
        let ours = state
            .input_method
            .bound
            .as_ref()
            .is_some_and(|b| &b.object == resource);
        match request {
            zwp_input_method_v2::Request::GetInputPopupSurface { id, surface } => {
                if compositor::give_role(&surface, POPUP_ROLE).is_err()
                    && compositor::get_role(&surface) != Some(POPUP_ROLE)
                {
                    resource.post_error(0u32, "the surface already has a role");
                    return;
                }
                let object = data_init.init(id, PopupData);
                if ours {
                    state.input_method.popups.push(Popup {
                        object,
                        surface,
                        at: Point::default(),
                        told: None,
                        entered: None,
                    });
                    state.input_popups_place();
                }
            }
            zwp_input_method_v2::Request::GrabKeyboard { keyboard } => {
                let grab = data_init.init(keyboard, KeyboardGrabData);
                if ours {
                    state.input_method_grab(grab);
                }
            }
            _ if !ours => {}
            zwp_input_method_v2::Request::CommitString { text } => {
                state.input_method.bound.as_mut().unwrap().incoming.commit = Some(text);
            }
            zwp_input_method_v2::Request::SetPreeditString {
                text,
                cursor_begin,
                cursor_end,
            } => {
                state.input_method.bound.as_mut().unwrap().incoming.preedit =
                    Some((text, cursor_begin, cursor_end));
            }
            zwp_input_method_v2::Request::DeleteSurroundingText {
                before_length,
                after_length,
            } => {
                state.input_method.bound.as_mut().unwrap().incoming.delete =
                    Some((before_length, after_length));
            }
            zwp_input_method_v2::Request::Commit { serial } => state.input_method_commit(serial),
            _ => {}
        }
    }

    fn destroyed(&self, state: &mut Subline, _client: ClientId, resource: &ZwpInputMethodV2) {
        if state
            .input_method
            .bound
            .as_ref()
            .is_some_and(|b| &b.object == resource)
        {
            tracing::info!("input method gone");
            state.input_method_gone();
        }
    }
}

impl Dispatch2<ZwpInputMethodKeyboardGrabV2, Subline> for KeyboardGrabData {
    fn request(
        &self,
        _state: &mut Subline,
        _client: &Client,
        _resource: &ZwpInputMethodKeyboardGrabV2,
        _request: zwp_input_method_keyboard_grab_v2::Request,
        _dhandle: &DisplayHandle,
        _data_init: &mut DataInit<'_, Subline>,
    ) {
    }

    fn destroyed(
        &self,
        state: &mut Subline,
        _client: ClientId,
        resource: &ZwpInputMethodKeyboardGrabV2,
    ) {
        if let Some(bound) = state
            .input_method
            .bound
            .as_mut()
            .filter(|b| b.grab.as_ref() == Some(resource))
        {
            bound.grab = None;
            bound.mods = None;
            state.input.keys.grab_lost();
        }
    }
}

impl Dispatch2<ZwpInputPopupSurfaceV2, Subline> for PopupData {
    fn request(
        &self,
        _state: &mut Subline,
        _client: &Client,
        _resource: &ZwpInputPopupSurfaceV2,
        _request: zwp_input_popup_surface_v2::Request,
        _dhandle: &DisplayHandle,
        _data_init: &mut DataInit<'_, Subline>,
    ) {
    }

    fn destroyed(&self, state: &mut Subline, _client: ClientId, resource: &ZwpInputPopupSurfaceV2) {
        state.input_method.popups.retain(|p| &p.object != resource);
        state.request_redraw();
    }
}
