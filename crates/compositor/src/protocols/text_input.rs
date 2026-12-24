//! text-input-v3, served by the compositor itself so the cursor rectangle stays at hand for the
//! OSK shift. Text comes from the built-in composition or, when it owns text input, from the
//! input-method-v2 client (`input_method.rs`), which hears of the active text input from here.

use smithay::{
    reexports::{
        wayland_protocols::wp::text_input::zv3::server::{
            zwp_text_input_manager_v3::{self, ZwpTextInputManagerV3},
            zwp_text_input_v3::{self, ChangeCause, ContentHint, ContentPurpose, ZwpTextInputV3},
        },
        wayland_server::{
            Client, DataInit, DisplayHandle, New, Resource, backend::ClientId,
            protocol::wl_surface::WlSurface,
        },
    },
    utils::{Logical, Rectangle},
    wayland::{Dispatch2, GlobalDispatch2},
};

use crate::state::Subline;

pub struct TextInputGlobal;
pub struct TextInputManagerData;
pub struct TextInputData;

#[derive(Debug, Default, Clone)]
pub struct Pending {
    enable: Option<bool>,
    pub cursor: Option<Rectangle<i32, Logical>>,
    pub surrounding: Option<(String, u32, u32)>,
    pub cause: Option<ChangeCause>,
    pub content: Option<(ContentHint, ContentPurpose)>,
}

/// The focused client's text inputs, and the enabled one's cursor and content.
pub struct Report {
    pub inputs: u32,
    pub enabled: bool,
    pub cursor: Option<Rectangle<i32, Logical>>,
    pub content: Option<(ContentHint, ContentPurpose)>,
}

#[derive(Debug)]
struct Instance {
    object: ZwpTextInputV3,
    /// Number of commits received; done events echo it.
    serial: u32,
    pending: Pending,
    enabled: bool,
    cursor: Option<Rectangle<i32, Logical>>,
    /// What the app last said of itself, for an input method activated later.
    surrounding: Option<(String, u32, u32)>,
    content: Option<(ContentHint, ContentPurpose)>,
    /// It has said what changed its text (set_text_change_cause).
    says_cause: bool,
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

    /// For IPC: the focused client's text inputs, and the enabled one's cursor and content.
    pub fn report(&self) -> Option<Report> {
        let focus = self.focus.as_ref()?;
        let mine = || {
            self.instances
                .iter()
                .filter(|i| i.object.id().same_client_as(&focus.id()))
        };
        let enabled = mine().find(|i| i.enabled);
        Some(Report {
            inputs: mine().count() as u32,
            enabled: enabled.is_some(),
            cursor: enabled.and_then(|i| i.cursor),
            content: enabled.and_then(|i| i.content),
        })
    }

    pub fn set_focus(&mut self, surface: Option<WlSurface>) {
        if self.focus == surface {
            return;
        }
        if let Some(old) = self.focus.take() {
            for i in self
                .instances
                .iter_mut()
                .filter(|i| i.object.id().same_client_as(&old.id()))
            {
                i.object.leave(&old);
                i.enabled = false;
            }
        }
        if let Some(new) = &surface {
            for i in self
                .instances
                .iter()
                .filter(|i| i.object.id().same_client_as(&new.id()))
            {
                i.object.enter(new);
            }
        }
        self.focus = surface;
    }

    /// What the active text input said of its text, to tell an input method activated for it.
    pub fn state_of(&self, object: &ZwpTextInputV3) -> Pending {
        let Some(i) = self.instances.iter().find(|i| &i.object == object) else {
            return Pending::default();
        };
        Pending {
            enable: None,
            cursor: i.cursor,
            surrounding: i.surrounding.clone(),
            cause: None,
            content: i.content,
        }
    }

    /// The active text input's text up to its cursor, of an app that keeps it told: one with
    /// something selected gives none. Chrome tells its text late and deletes from the wrong
    /// place; it is known by never saying what changed the text, as GTK and Firefox do.
    pub fn text_before(&self) -> Option<&str> {
        let (active, _) = self.active()?;
        let i = self.instances.iter().find(|i| &i.object == active)?;
        let (text, cursor, anchor) = i.surrounding.as_ref().filter(|_| i.says_cause)?;
        text.get(..*cursor as usize).filter(|_| cursor == anchor)
    }

    /// Sends composed text to the active text input: commit, then the new preedit, then done.
    pub fn send(&self, commit: &str, preedit: &str) {
        let cursor = preedit.len() as i32;
        self.deliver(None, commit, preedit, (cursor, cursor));
    }

    /// One done's worth of text for the active text input: the surrounding text to delete
    /// (before, after the cursor, in bytes), the text to commit, and the new preedit with its
    /// cursor.
    pub fn deliver(
        &self,
        delete: Option<(u32, u32)>,
        commit: &str,
        preedit: &str,
        (begin, end): (i32, i32),
    ) {
        let Some(focus) = &self.focus else { return };
        let Some(i) = self
            .instances
            .iter()
            .find(|i| i.enabled && i.object.id().same_client_as(&focus.id()))
        else {
            return;
        };
        if let Some((before, after)) = delete {
            i.object.delete_surrounding_text(before, after);
        }
        if !commit.is_empty() {
            i.object.commit_string(Some(commit.to_owned()));
        }
        i.object.preedit_string(
            (!preedit.is_empty()).then(|| preedit.to_owned()),
            begin,
            end,
        );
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
                surrounding: None,
                content: None,
                says_cause: false,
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
        let Some(i) = state
            .text_inputs
            .instances
            .iter_mut()
            .find(|i| &i.object == resource)
        else {
            return;
        };
        match request {
            zwp_text_input_v3::Request::Enable => {
                // Enabling starts from a clean state (text-input-v3).
                i.pending = Pending {
                    enable: Some(true),
                    ..Pending::default()
                };
            }
            zwp_text_input_v3::Request::Disable => i.pending.enable = Some(false),
            zwp_text_input_v3::Request::SetCursorRectangle {
                x,
                y,
                width,
                height,
            } => {
                i.pending.cursor = Some(Rectangle::new((x, y).into(), (width, height).into()));
            }
            zwp_text_input_v3::Request::SetSurroundingText {
                text,
                cursor,
                anchor,
            } => {
                i.pending.surrounding = Some((text, cursor.max(0) as u32, anchor.max(0) as u32));
            }
            zwp_text_input_v3::Request::SetTextChangeCause { cause } => {
                i.pending.cause = Some(cause.into_result().unwrap_or(ChangeCause::Other));
            }
            zwp_text_input_v3::Request::SetContentType { hint, purpose } => {
                let hint = ContentHint::from_bits_truncate(u32::from(hint));
                i.pending.content = Some((
                    hint,
                    purpose.into_result().unwrap_or(ContentPurpose::Normal),
                ));
            }
            zwp_text_input_v3::Request::Commit => {
                i.serial = i.serial.wrapping_add(1);
                let pending = std::mem::take(&mut i.pending);
                if let Some(enable) = pending.enable {
                    i.enabled = enable;
                    if !enable {
                        i.cursor = None;
                        i.surrounding = None;
                        i.content = None;
                    }
                }
                if let Some(cursor) = pending.cursor {
                    i.cursor = Some(cursor);
                }
                i.says_cause |= pending.cause.is_some();
                if pending.surrounding.is_some() {
                    i.surrounding.clone_from(&pending.surrounding);
                }
                if pending.content.is_some() {
                    i.content = pending.content;
                }
                // Only the focused client's text input counts: another client enabling or
                // disabling its own must not touch the keyboard or what is being composed.
                let after = state.text_inputs.active().is_some();
                if before != after {
                    state.text_input_changed(before, after);
                } else if after {
                    // Enabled again while enabled: its field was tapped, which calls back a
                    // keyboard put away.
                    if pending.enable == Some(true) && state.osk.dismissed() {
                        state.osk_wake();
                    }
                    if pending.cursor.is_some() {
                        state.relayout();
                    }
                    state.input_method_text_input(resource, &pending);
                }
            }
            _ => {}
        }
    }

    fn destroyed(&self, state: &mut Subline, _client: ClientId, resource: &ZwpTextInputV3) {
        let was = state.text_inputs.active().is_some();
        state
            .text_inputs
            .instances
            .retain(|i| &i.object != resource);
        let now = state.text_inputs.active().is_some();
        if was != now {
            state.text_input_changed(was, now);
        }
    }
}

impl Subline {
    pub fn text_input_state(&self) -> Option<subline_ipc::TextInputState> {
        let report = self.text_inputs.report()?;
        let focus = self.text_inputs.focus()?;
        let app_id = self
            .window_for_surface(focus)
            .and_then(|w| crate::state::window_app_id(&w));
        let (hints, purpose) = match report.content {
            Some((hint, purpose)) => (
                hint.iter_names().map(|(n, _)| n.to_lowercase()).collect(),
                Some(format!("{purpose:?}").to_lowercase()),
            ),
            None => (Vec::new(), None),
        };
        Some(subline_ipc::TextInputState {
            app_id,
            inputs: report.inputs,
            enabled: report.enabled,
            cursor: report
                .cursor
                .map(|c| [c.loc.x, c.loc.y, c.size.w, c.size.h]),
            purpose,
            hints,
            lift: self.text_lift,
        })
    }

    /// The app's field typed into now is a password, as its content type says.
    pub fn text_input_secret(&self) -> bool {
        self.text_inputs.active().is_some_and(|(ti, _)| {
            self.text_inputs
                .state_of(ti)
                .content
                .is_some_and(|(hint, purpose)| {
                    purpose == ContentPurpose::Password || hint.contains(ContentHint::SensitiveData)
                })
        })
    }
}
