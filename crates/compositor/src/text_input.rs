//! text-input-v3, served by the compositor itself: it is the input method (8장), so there is no
//! zwp_input_method_v2 in between and the cursor rectangle stays at hand for the OSK shift.

use smithay::{
    reexports::{
        wayland_protocols::wp::text_input::zv3::server::{
            zwp_text_input_manager_v3::{self, ZwpTextInputManagerV3},
            zwp_text_input_v3::{self, ZwpTextInputV3},
        },
        wayland_server::{
            Client, DataInit, DisplayHandle, New, Resource, backend::ClientId, protocol::wl_surface::WlSurface,
        },
    },
    utils::{Logical, Rectangle},
    wayland::{Dispatch2, GlobalDispatch2},
};

use crate::state::Subline;

pub struct TextInputGlobal;
pub struct TextInputManagerData;
pub struct TextInputData;

#[derive(Debug, Default, Clone, Copy)]
struct Pending {
    enable: Option<bool>,
    cursor: Option<Rectangle<i32, Logical>>,
}

#[derive(Debug)]
struct Instance {
    object: ZwpTextInputV3,
    /// Number of commits received; done events echo it.
    serial: u32,
    pending: Pending,
    enabled: bool,
    cursor: Option<Rectangle<i32, Logical>>,
}

#[derive(Debug, Default)]
pub struct TextInputs {
    instances: Vec<Instance>,
    focus: Option<WlSurface>,
}

impl TextInputs {
    /// The enabled text input of the focused surface, with its cursor rectangle (surface-local).
    pub fn active(&self) -> Option<(&ZwpTextInputV3, Option<Rectangle<i32, Logical>>)> {
        let focus = self.focus.as_ref()?;
        self.instances
            .iter()
            .find(|i| i.enabled && i.object.id().same_client_as(&focus.id()))
            .map(|i| (&i.object, i.cursor))
    }

    pub fn focus(&self) -> Option<&WlSurface> {
        self.focus.as_ref()
    }

    /// Follows keyboard focus: leave the old surface's text inputs, enter the new one's.
    pub fn set_focus(&mut self, surface: Option<WlSurface>) {
        if self.focus == surface {
            return;
        }
        if let Some(old) = self.focus.take() {
            for i in self.instances.iter_mut().filter(|i| i.object.id().same_client_as(&old.id())) {
                i.object.leave(&old);
                i.enabled = false;
            }
        }
        if let Some(new) = &surface {
            for i in self.instances.iter().filter(|i| i.object.id().same_client_as(&new.id())) {
                i.object.enter(new);
            }
        }
        self.focus = surface;
    }

    /// Sends composed text to the active text input: commit, then the new preedit, then done.
    pub fn send(&self, commit: &str, preedit: &str) {
        let Some(focus) = &self.focus else { return };
        let Some(i) = self.instances.iter().find(|i| i.enabled && i.object.id().same_client_as(&focus.id())) else {
            return;
        };
        if !commit.is_empty() {
            i.object.commit_string(Some(commit.to_owned()));
        }
        let cursor = preedit.len() as i32;
        i.object.preedit_string((!preedit.is_empty()).then(|| preedit.to_owned()), cursor, cursor);
        i.object.done(i.serial);
    }
}

impl GlobalDispatch2<ZwpTextInputManagerV3, Subline> for TextInputGlobal {
    fn bind(
        &self,
        _state: &mut Subline,
        _handle: &DisplayHandle,
        _client: &Client,
        resource: New<ZwpTextInputManagerV3>,
        data_init: &mut DataInit<'_, Subline>,
    ) {
        data_init.init(resource, TextInputManagerData);
    }
}

impl Dispatch2<ZwpTextInputManagerV3, Subline> for TextInputManagerData {
    fn request(
        &self,
        state: &mut Subline,
        _client: &Client,
        _resource: &ZwpTextInputManagerV3,
        request: zwp_text_input_manager_v3::Request,
        _dhandle: &DisplayHandle,
        data_init: &mut DataInit<'_, Subline>,
    ) {
        if let zwp_text_input_manager_v3::Request::GetTextInput { id, .. } = request {
            let object = data_init.init(id, TextInputData);
            if let Some(focus) = &state.text_inputs.focus
                && object.id().same_client_as(&focus.id())
            {
                object.enter(focus);
            }
            state.text_inputs.instances.push(Instance {
                object,
                serial: 0,
                pending: Pending::default(),
                enabled: false,
                cursor: None,
            });
        }
    }
}

impl Dispatch2<ZwpTextInputV3, Subline> for TextInputData {
    fn request(
        &self,
        state: &mut Subline,
        _client: &Client,
        resource: &ZwpTextInputV3,
        request: zwp_text_input_v3::Request,
        _dhandle: &DisplayHandle,
        _data_init: &mut DataInit<'_, Subline>,
    ) {
        let before = state.text_inputs.active().is_some();
        let Some(i) = state.text_inputs.instances.iter_mut().find(|i| &i.object == resource) else { return };
        match request {
            zwp_text_input_v3::Request::Enable => {
                // Enabling starts from a clean state (text-input-v3).
                i.pending = Pending { enable: Some(true), cursor: None };
            }
            zwp_text_input_v3::Request::Disable => i.pending.enable = Some(false),
            zwp_text_input_v3::Request::SetCursorRectangle { x, y, width, height } => {
                i.pending.cursor = Some(Rectangle::new((x, y).into(), (width, height).into()));
            }
            zwp_text_input_v3::Request::Commit => {
                i.serial = i.serial.wrapping_add(1);
                let pending = std::mem::take(&mut i.pending);
                if let Some(enable) = pending.enable {
                    i.enabled = enable;
                    if !enable {
                        i.cursor = None;
                    }
                }
                if let Some(cursor) = pending.cursor {
                    i.cursor = Some(cursor);
                }
                // Only the focused client's text input counts: another client enabling or
                // disabling its own must not touch the keyboard or what is being composed.
                let after = state.text_inputs.active().is_some();
                if before != after {
                    state.text_input_changed(before, after);
                } else if after && pending.cursor.is_some() {
                    state.relayout();
                }
            }
            // Surrounding text, change cause and content type are not used yet.
            _ => {}
        }
    }

    fn destroyed(&self, state: &mut Subline, _client: ClientId, resource: &ZwpTextInputV3) {
        let was = state.text_inputs.active().is_some();
        state.text_inputs.instances.retain(|i| &i.object != resource);
        let now = state.text_inputs.active().is_some();
        if was != now {
            state.text_input_changed(was, now);
        }
    }
}
