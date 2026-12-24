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
            Client, DataInit, DisplayHandle, New, Resource,
            backend::{ClientId, ObjectId},
            protocol::wl_surface::WlSurface,
        },
    },
    utils::{Logical, Rectangle},
    wayland::{Dispatch2, GlobalDispatch2},
};

use crate::{input::FieldTold, state::Subline};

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
    epoch: u64,
}

/// What the app says is typed into its field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Content {
    /// A password, a PIN, or what the app hides or calls sensitive.
    Secret,
    /// Whatever a terminal runs, a password's prompt among it, which it does not tell.
    Terminal,
    Text,
}

impl Content {
    fn of(told: Option<(ContentHint, ContentPurpose)>) -> Self {
        let Some((hint, purpose)) = told else {
            return Self::Text;
        };
        if hint.intersects(ContentHint::SensitiveData | ContentHint::HiddenText) {
            return Self::Secret;
        }
        match purpose {
            ContentPurpose::Password | ContentPurpose::Pin => Self::Secret,
            ContentPurpose::Terminal => Self::Terminal,
            _ => Self::Text,
        }
    }
}

impl Instance {
    /// As of a text input just made: neither enabling nor leaving keeps what was told before.
    fn clear(&mut self) {
        self.cursor = None;
        self.surrounding = None;
        self.content = None;
    }

    /// What `pending` says holds from here on. Text told of a secret is not kept, for the field may
    /// stop being one while it stays (a password shown).
    fn merge(&mut self, pending: &Pending) {
        if let Some(enable) = pending.enable {
            self.enabled = enable;
            self.clear();
        }
        if pending.cursor.is_some() {
            self.cursor = pending.cursor;
        }
        self.says_cause |= pending.cause.is_some();
        if pending.surrounding.is_some() {
            self.surrounding.clone_from(&pending.surrounding);
        }
        if pending.content.is_some() {
            self.content = pending.content;
        }
        if Content::of(self.content) == Content::Secret {
            self.surrounding = None;
        }
    }
}

/// The most of one string: a wayland message has 4096 bytes in all.
const STRING_MOST: usize = 4000;

/// `text` as it may be sent: a NUL in it would end this process.
fn sendable(text: &str) -> String {
    text.chars().filter(|c| *c != '\0').collect()
}

/// `text` in pieces that each fit one message.
fn pieces(mut text: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    while !text.is_empty() {
        let (first, rest) = text.split_at(text.floor_char_boundary(STRING_MOST));
        pieces.push(first);
        text = rest;
    }
    pieces
}

/// The preedit as it may be sent, with its cursor in it. A cursor of -1 is a hidden one.
fn preedit_sendable(text: &str, (begin, end): (i32, i32)) -> (String, i32, i32) {
    let mut shown = sendable(text);
    shown.truncate(shown.floor_char_boundary(STRING_MOST));
    let at = |at: i32| match usize::try_from(at) {
        Ok(at) => {
            let before = sendable(&text[..text.floor_char_boundary(at)]);
            before.len().min(shown.len()) as i32
        }
        Err(_) => at,
    };
    let (begin, end) = (at(begin), at(end));
    (shown, begin, end)
}

impl TextInputs {
    /// Counts the text inputs' lifetimes: a new one begins as the app enables, disables or changes
    /// its text input, or says that something else is typed into it, a secret or a terminal's, and
    /// as the focus moves. What is to be typed later is for the one it began in alone.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn renew(&mut self) {
        self.epoch += 1;
    }

    pub fn content(&self) -> Option<Content> {
        let (active, _) = self.active()?;
        let i = self.instances.iter().find(|i| &i.object == active)?;
        Some(Content::of(i.content))
    }

    /// What tells one lifetime of the active text input from the next, enabling anew aside.
    fn life(&self) -> Option<(ObjectId, Content)> {
        let (active, _) = self.active()?;
        Some((active.id(), self.content()?))
    }

    /// Another text input of the same client is enabled. One at a time is (text-input-v3).
    fn rivalled(&self, object: &ZwpTextInputV3) -> bool {
        let rival = |i: &&Instance| i.enabled && &i.object != object;
        let mut rivals = self.instances.iter().filter(rival);
        rivals.any(|i| i.object.id().same_client_as(&object.id()))
    }

    fn focused(&self, object: &ZwpTextInputV3) -> bool {
        self.focus
            .as_ref()
            .is_some_and(|f| object.id().same_client_as(&f.id()))
    }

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
                i.pending = Pending::default();
                i.clear();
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
        self.epoch += 1;
    }

    /// What the active text input said of its text, to tell an input method activated for it.
    pub fn state_of(&self, object: &ZwpTextInputV3) -> Pending {
        let Some(i) = self.instances.iter().find(|i| &i.object == object) else {
            return Pending::default();
        };
        // Enabled anew, and still to say what: what it said is of the field before.
        if i.pending.enable == Some(true) {
            return Pending::default();
        }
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
        cursor: (i32, i32),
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
        let commit = sendable(commit);
        for (nth, piece) in pieces(&commit).into_iter().enumerate() {
            // A second commit_string before done stands in the first one's place.
            if nth > 0 {
                i.object.done(i.serial);
            }
            i.object.commit_string(Some(piece.to_owned()));
        }
        let (shown, begin, end) = preedit_sendable(preedit, cursor);
        i.object
            .preedit_string((!shown.is_empty()).then_some(shown), begin, end);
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
        let before = state.text_inputs.life();
        let focused = state.text_inputs.focused(resource);
        let rivalled = state.text_inputs.rivalled(resource);
        let Some(i) = state
            .text_inputs
            .instances
            .iter_mut()
            .find(|i| &i.object == resource)
        else {
            return;
        };
        // Sent before it heard that the focus left: only counted (text-input-v3). It enables again
        // as the focus comes back.
        if !focused {
            if let zwp_text_input_v3::Request::Commit = request {
                i.serial = i.serial.wrapping_add(1);
            }
            return;
        }
        match request {
            zwp_text_input_v3::Request::Enable => {
                let disabled = i.pending.enable == Some(false);
                // Enabling starts from a clean state (text-input-v3).
                i.pending = Pending {
                    enable: Some(true),
                    ..Pending::default()
                };
                // Its commit may come only with the next change (Firefox's comes with the first
                // letter typed): what is composed by then belongs to the lifetime that begins here.
                // But a word begun before a slow app answered a click goes on: the click ended the
                // one before it. Each click of two is answered. Disabled first, the field may be
                // another.
                let begun = state.input.keys.enable_due && state.languages.is_open();
                state.input.keys.enable_due = begun;
                if i.enabled && (disabled || !begun) {
                    state.text_input_changed(true, true);
                }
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
                let mut pending = std::mem::take(&mut i.pending);
                if rivalled {
                    pending.enable = pending.enable.filter(|enable| !enable);
                }
                i.merge(&pending);
                let after = state.text_inputs.life();
                let active = after.as_ref().is_some_and(|(id, _)| *id == resource.id());
                // Of the client's others nothing is learned about the field.
                if active || before != after {
                    state.input.keys.field_told = FieldTold::Known;
                }
                let anew = active && pending.enable == Some(true);
                // Enabled again while enabled: its field was tapped, which calls back a keyboard
                // put away.
                if before.is_some() && anew && state.osk.dismissed() {
                    state.osk_wake();
                }
                if before != after {
                    state.text_input_changed(before.is_some(), after.is_some());
                } else if active {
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
        let was = state.text_inputs.life();
        state
            .text_inputs
            .instances
            .retain(|i| &i.object != resource);
        let now = state.text_inputs.life();
        if was != now {
            state.text_input_changed(was.is_some(), now.is_some());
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

    /// The app's field typed into now is a password or the like, as its content type says.
    pub fn text_input_secret(&self) -> bool {
        self.text_inputs.content() == Some(Content::Secret)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_string_is_sent_with_a_nul_or_longer_than_a_message() {
        assert_eq!(sendable("a\0b\0"), "ab");
        assert!(pieces("").is_empty());
        let long = "가".repeat(3000);
        let sent = pieces(&long);
        assert!(sent.iter().all(|piece| piece.len() <= STRING_MOST));
        assert_eq!(sent.concat(), long);

        let end = long.len() as i32;
        let (shown, begin, cut) = preedit_sendable(&long, (3, end));
        assert!(shown.len() <= STRING_MOST && long.starts_with(&shown));
        assert_eq!((begin, cut), (3, shown.len() as i32));
        assert_eq!(preedit_sendable("a\0가", (2, 5)), ("a가".into(), 1, 4));
        assert_eq!(preedit_sendable("가", (-1, -1)), ("가".into(), -1, -1));
        assert_eq!(preedit_sendable("가", (1, 9)), ("가".into(), 0, 3));
    }
}
