//! Apps' global shortcuts: keys an app binds that it hears without the keyboard. They are given
//! without asking, when free, and kept for the app id.

use std::collections::{BTreeMap, HashMap};

use futures_channel::oneshot;
use serde::{Deserialize, Serialize};
use smithay::input::keyboard::{Keysym, ModifiersState};
use zbus::{
    ObjectServer,
    message::Header,
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

use super::{Tell, hold, sender};
use crate::{action, state::Subline};

const IFACE: &str = "org.freedesktop.impl.portal.GlobalShortcuts";

pub enum Message {
    Session {
        session: OwnedObjectPath,
        app_id: String,
        caller: String,
    },
    Bind {
        session: OwnedObjectPath,
        wanted: Vec<Wanted>,
        reply: oneshot::Sender<Option<Vec<Bound>>>,
    },
    List {
        session: OwnedObjectPath,
        reply: oneshot::Sender<Option<Vec<Bound>>>,
    },
    Configure,
}

/// A shortcut as an app asks for it.
#[derive(Debug, Clone, PartialEq)]
pub struct Wanted {
    pub id: String,
    pub description: String,
    pub preferred: Option<String>,
}

/// A shortcut as an app has it: its keys, as a combo of the shell's, or none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bound {
    pub id: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<String>,
}

/// `wanted` given keys: what the app had for the same id, else the key it asks for if `free`
/// says so (once given here, a key is no longer free). What it had and did not ask for again stays.
pub fn assign(had: &[Bound], wanted: &[Wanted], free: impl Fn(&str) -> bool) -> Vec<Bound> {
    let mut out: Vec<Bound> = Vec::new();
    for w in wanted {
        let kept = had
            .iter()
            .find(|b| b.id == w.id)
            .and_then(|b| b.trigger.clone());
        let trigger = kept.or_else(|| {
            let combo = action::app_trigger(w.preferred.as_deref()?)?;
            let taken = out
                .iter()
                .chain(had.iter().filter(|b| !wanted.iter().any(|w| w.id == b.id)))
                .any(|b| {
                    b.trigger
                        .as_deref()
                        .is_some_and(|t| action::same_combo(t, &combo))
                });
            (!taken && free(&combo)).then_some(combo)
        });
        out.push(Bound {
            id: w.id.clone(),
            description: w.description.clone(),
            trigger,
        });
    }
    out.extend(
        had.iter()
            .filter(|b| !wanted.iter().any(|w| w.id == b.id))
            .cloned(),
    );
    out
}

struct Live {
    session: OwnedObjectPath,
    app_id: String,
    caller: String,
}

#[derive(Default)]
pub struct Shortcuts {
    live: Vec<Live>,
    /// Every app's, as kept; read the first time they are needed.
    saved: Option<BTreeMap<String, Vec<Bound>>>,
    /// Keys held whose press an app's shortcut took: the key, the app and the shortcut.
    held: Vec<(u32, String, String)>,
}

fn file() -> std::path::PathBuf {
    subline_config::file::state_dir().join("shortcuts.json")
}

impl Shortcuts {
    fn saved(&mut self) -> &mut BTreeMap<String, Vec<Bound>> {
        self.saved.get_or_insert_with(|| {
            std::fs::read_to_string(file())
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_default()
        })
    }

    fn save(&mut self) {
        let text = serde_json::to_string_pretty(self.saved()).expect("plain data");
        let path = file();
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| subline_config::file::write_atomic(&path, &text));
        if let Err(err) = written {
            tracing::warn!(%err, path = %path.display(), "app shortcuts not kept");
        }
    }

    pub(super) fn sessions_of(&self, caller: &str) -> Vec<OwnedObjectPath> {
        self.live
            .iter()
            .filter(|l| l.caller == caller)
            .map(|l| l.session.clone())
            .collect()
    }

    pub(super) fn session_closed(&mut self, path: &OwnedObjectPath) {
        self.live.retain(|l| &l.session != path);
    }

    fn app_of(&self, session: &OwnedObjectPath) -> Option<String> {
        self.live
            .iter()
            .find(|l| &l.session == session)
            .map(|l| l.app_id.clone())
    }

    fn sessions(&self, app_id: &str) -> Vec<OwnedObjectPath> {
        self.live
            .iter()
            .filter(|l| l.app_id == app_id)
            .map(|l| l.session.clone())
            .collect()
    }
}

pub(super) fn text(options: &HashMap<String, OwnedValue>, key: &str) -> Option<String> {
    options
        .get(key)
        .and_then(|v| String::try_from(v.clone()).ok())
        .filter(|s| !s.is_empty())
}

/// Shortcuts as the portal hands them on: those with keys.
fn listed(bound: &[Bound]) -> Vec<(String, HashMap<String, OwnedValue>)> {
    let owned = |s: &str| OwnedValue::try_from(Value::from(s)).expect("no fds");
    bound
        .iter()
        .filter_map(|b| {
            let trigger = b.trigger.as_deref()?;
            Some((
                b.id.clone(),
                HashMap::from([
                    ("description".to_owned(), owned(&b.description)),
                    ("trigger_description".to_owned(), owned(trigger)),
                ]),
            ))
        })
        .collect()
}

fn results(bound: Option<Vec<Bound>>) -> (u32, HashMap<String, OwnedValue>) {
    match bound {
        Some(bound) => (
            0,
            HashMap::from([(
                "shortcuts".to_owned(),
                OwnedValue::try_from(Value::from(listed(&bound))).expect("no fds"),
            )]),
        ),
        None => (2, HashMap::new()),
    }
}

pub(super) struct Backend(pub(super) Tell);

#[zbus::interface(name = "org.freedesktop.impl.portal.GlobalShortcuts")]
impl Backend {
    async fn create_session(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        app_id: String,
        _options: HashMap<String, OwnedValue>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> (u32, HashMap<String, OwnedValue>) {
        if !hold(server, &session_handle, super::Session(self.0.clone())).await {
            return (2, HashMap::new());
        }
        self.0.send(super::Message::Shortcuts(Message::Session {
            session: session_handle,
            app_id,
            caller: sender(&header),
        }));
        (0, HashMap::new())
    }

    async fn bind_shortcuts(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        shortcuts: Vec<(String, HashMap<String, OwnedValue>)>,
        _parent_window: String,
        _options: HashMap<String, OwnedValue>,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let wanted = shortcuts
            .into_iter()
            .map(|(id, o)| Wanted {
                id,
                description: text(&o, "description").unwrap_or_default(),
                preferred: text(&o, "preferred_trigger"),
            })
            .collect();
        let (reply, answer) = oneshot::channel();
        self.0.send(super::Message::Shortcuts(Message::Bind {
            session: session_handle,
            wanted,
            reply,
        }));
        results(answer.await.ok().flatten())
    }

    async fn list_shortcuts(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let (reply, answer) = oneshot::channel();
        self.0.send(super::Message::Shortcuts(Message::List {
            session: session_handle,
            reply,
        }));
        results(answer.await.ok().flatten())
    }

    fn configure_shortcuts(
        &self,
        _session_handle: OwnedObjectPath,
        _parent_window: String,
        _options: HashMap<String, OwnedValue>,
    ) {
        self.0.send(super::Message::Shortcuts(Message::Configure));
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        2
    }
}

impl Subline {
    pub(super) fn portal_shortcuts(&mut self, message: Message) {
        match message {
            Message::Session {
                session,
                app_id,
                caller,
            } => {
                tracing::info!(app_id, "portal shortcuts session");
                self.portal.shortcuts.live.push(Live {
                    session,
                    app_id,
                    caller,
                });
            }
            Message::Bind {
                session,
                wanted,
                reply,
            } => {
                let bound = self
                    .portal
                    .shortcuts
                    .app_of(&session)
                    .map(|app| self.app_shortcuts_bind(&app, &wanted));
                let _ = reply.send(bound);
            }
            Message::List { session, reply } => {
                let shortcuts = &mut self.portal.shortcuts;
                let bound = shortcuts
                    .app_of(&session)
                    .map(|app| shortcuts.saved().get(&app).cloned().unwrap_or_default());
                let _ = reply.send(bound);
            }
            Message::Configure => self.open_settings(Some("keys")),
        }
    }

    /// Gives `app` the keys of `wanted` that are its or free, and keeps them.
    fn app_shortcuts_bind(&mut self, app: &str, wanted: &[Wanted]) -> Vec<Bound> {
        let bindings = &self.input.keys.bindings;
        let saved = self.portal.shortcuts.saved();
        let others: Vec<String> = saved
            .iter()
            .filter(|(a, _)| a.as_str() != app)
            .flat_map(|(_, list)| list.iter().filter_map(|b| b.trigger.clone()))
            .collect();
        let had = saved.get(app).cloned().unwrap_or_default();
        let bound = assign(&had, wanted, |combo| {
            !action::combo_bound(bindings, combo)
                && !others.iter().any(|o| action::same_combo(o, combo))
        });
        tracing::info!(app, ?bound, "app shortcuts bound");
        saved.insert(app.to_owned(), bound.clone());
        self.portal.shortcuts.save();
        bound
            .into_iter()
            .filter(|b| wanted.iter().any(|w| w.id == b.id))
            .collect()
    }

    /// A key pressed past the shell's own bindings: whether an app's shortcut took it.
    pub fn app_shortcut_pressed(
        &mut self,
        code: u32,
        mods: &ModifiersState,
        sym: Keysym,
        millis: u32,
    ) -> bool {
        let shortcuts = &mut self.portal.shortcuts;
        if shortcuts.live.is_empty() {
            return false;
        }
        let mod_key = self.input.keys.mod_key;
        let apps: Vec<String> = shortcuts.live.iter().map(|l| l.app_id.clone()).collect();
        let saved = shortcuts.saved();
        let hit = apps.iter().find_map(|app| {
            let b = saved.get(app)?.iter().find(|b| {
                b.trigger
                    .as_deref()
                    .is_some_and(|t| action::combo_pressed(t, mod_key, mods, sym))
            })?;
            Some((app.clone(), b.id.clone()))
        });
        let Some((app, id)) = hit else { return false };
        self.app_shortcut_tell(&app, &id, "Activated", millis);
        self.portal.shortcuts.held.push((code, app, id));
        true
    }

    /// A key let go: the app whose shortcut took its press hears it end.
    pub fn app_shortcut_released(&mut self, code: u32, millis: u32) {
        let held = &mut self.portal.shortcuts.held;
        let Some(i) = held.iter().position(|(c, _, _)| *c == code) else {
            return;
        };
        let (_, app, id) = held.swap_remove(i);
        self.app_shortcut_tell(&app, &id, "Deactivated", millis);
    }

    fn app_shortcut_tell(&self, app: &str, id: &str, member: &'static str, millis: u32) {
        tracing::debug!(app, id, member, "app shortcut");
        for session in self.portal.shortcuts.sessions(app) {
            self.portal_signal(
                super::PATH.try_into().unwrap(),
                IFACE,
                member,
                (
                    session,
                    id.to_owned(),
                    millis as u64,
                    HashMap::<String, OwnedValue>::new(),
                ),
            );
        }
    }

    pub fn app_shortcuts_state(&mut self) -> Vec<subline_ipc::AppShortcut> {
        let shortcuts = &mut self.portal.shortcuts;
        let live: Vec<String> = shortcuts.live.iter().map(|l| l.app_id.clone()).collect();
        let saved = shortcuts.saved();
        saved
            .iter()
            .flat_map(|(app, list)| {
                let live = live.contains(app);
                list.iter().map(move |b| subline_ipc::AppShortcut {
                    app_id: app.clone(),
                    id: b.id.clone(),
                    description: b.description.clone(),
                    trigger: b.trigger.clone(),
                    live,
                })
            })
            .collect()
    }

    /// Forgets `app`'s shortcut `id`; its live sessions hear what is left.
    pub fn app_shortcut_remove(&mut self, app: &str, id: &str) -> Result<(), String> {
        let saved = self.portal.shortcuts.saved();
        let list = saved
            .get_mut(app)
            .ok_or_else(|| format!("no shortcuts of {app:?}"))?;
        let before = list.len();
        list.retain(|b| b.id != id);
        if list.len() == before {
            return Err(format!("{app:?} has no shortcut {id:?}"));
        }
        let left = listed(list);
        if list.is_empty() {
            saved.remove(app);
        }
        self.portal
            .shortcuts
            .held
            .retain(|(_, a, i)| !(a == app && i == id));
        self.portal.shortcuts.save();
        for session in self.portal.shortcuts.sessions(app) {
            self.portal_signal(
                super::PATH.try_into().unwrap(),
                IFACE,
                "ShortcutsChanged",
                (session, left.clone()),
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(id: &str, preferred: Option<&str>) -> Wanted {
        Wanted {
            id: id.into(),
            description: format!("{id} it"),
            preferred: preferred.map(str::to_owned),
        }
    }

    fn keys(bound: &[Bound]) -> Vec<(&str, Option<&str>)> {
        bound
            .iter()
            .map(|b| (b.id.as_str(), b.trigger.as_deref()))
            .collect()
    }

    #[test]
    fn what_was_had_stays_and_the_rest_is_given_when_free() {
        let had = [
            Bound {
                id: "mute".into(),
                description: "old".into(),
                trigger: Some("Ctrl+Alt+M".into()),
            },
            Bound {
                id: "gone".into(),
                description: "".into(),
                trigger: Some("Ctrl+Alt+G".into()),
            },
        ];
        let bound = assign(
            &had,
            &[
                wanted("mute", Some("CTRL+SHIFT+m")),
                wanted("record", Some("CTRL+ALT+r")),
                wanted("taken", Some("LOGO+q")),
                wanted("letter", Some("x")),
                wanted("same", Some("CTRL+ALT+R")),
            ],
            |combo| combo != "Mod+Q",
        );
        assert_eq!(
            keys(&bound),
            [
                ("mute", Some("Ctrl+Alt+M")),
                ("record", Some("Ctrl+Alt+R")),
                ("taken", None),
                ("letter", None),
                ("same", None),
                ("gone", Some("Ctrl+Alt+G"))
            ]
        );
        assert_eq!(
            bound[0].description, "mute it",
            "the description is the app's latest"
        );
        assert_eq!(
            keys(&assign(&[], &[wanted("again", Some("CTRL+ALT+G"))], |_| {
                true
            })),
            [("again", Some("Ctrl+Alt+G"))]
        );
        assert_eq!(
            keys(&assign(
                &had,
                &[wanted("again", Some("CTRL+ALT+G"))],
                |_| true
            ))[0],
            ("again", None),
            "the app's own other shortcut has it"
        );
    }

    #[test]
    fn only_shortcuts_with_keys_are_handed_on() {
        let bound = [
            Bound {
                id: "a".into(),
                description: "A".into(),
                trigger: Some("Ctrl+Alt+A".into()),
            },
            Bound {
                id: "b".into(),
                description: "B".into(),
                trigger: None,
            },
        ];
        let list = listed(&bound);
        assert_eq!(list.len(), 1);
        assert_eq!(
            String::try_from(list[0].1["trigger_description"].clone()).unwrap(),
            "Ctrl+Alt+A"
        );
    }
}
