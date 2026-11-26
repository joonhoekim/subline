//! wlr-output-management-unstable-v1: kanshi, wlr-randr and shells like DankMaterialShell read
//! the displays and apply set-ups through it, as the settings app does through IPC. What they
//! apply is remembered for the monitors plugged in. Shaped after niri's.

use std::collections::HashMap;

use smithay::reexports::{
    wayland_protocols_wlr::output_management::v1::server::{
        zwlr_output_configuration_head_v1::{self, ZwlrOutputConfigurationHeadV1},
        zwlr_output_configuration_v1::{self, ZwlrOutputConfigurationV1},
        zwlr_output_head_v1::{self, ZwlrOutputHeadV1},
        zwlr_output_manager_v1::{self, ZwlrOutputManagerV1},
        zwlr_output_mode_v1::{self, ZwlrOutputModeV1},
    },
    wayland_server::{
        Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
        backend::{ClientId, ObjectId},
    },
};
use subline_config::displays::ModeSpec;
use subline_ipc::{OutputChange, OutputInfo};

use crate::{
    state::Subline,
    transform::{conf_transform, wl_transform},
};

pub const VERSION: u32 = 4;

#[derive(Default)]
pub struct OutputManagement {
    serial: u32,
    clients: HashMap<ClientId, BoundManager>,
    current: Vec<OutputInfo>,
    /// A notice to clients is waiting for the loop to be idle.
    queued: bool,
}

/// A client's manager and the heads it was sent.
struct BoundManager {
    manager: ZwlrOutputManagerV1,
    heads: Vec<(String, ZwlrOutputHeadV1, Vec<ZwlrOutputModeV1>)>,
    /// Each configuration's changes so far; `None` once applied or tested.
    confs: HashMap<ObjectId, Option<Vec<OutputChange>>>,
}

pub struct ModeData {
    head: String,
    size: (i32, i32),
    refresh: i32,
}

pub struct ConfData {
    serial: u32,
}

/// The head a configuration head sets up, unless it came too late.
pub struct ConfHeadData(Option<(String, ZwlrOutputConfigurationV1)>);

fn current_mode(info: &OutputInfo) -> Option<usize> {
    info.modes
        .iter()
        .position(|m| m.size == info.mode && m.refresh_mhz == info.refresh_mhz)
}

fn send_state(head: &ZwlrOutputHeadV1, modes: &[ZwlrOutputModeV1], info: &OutputInfo) {
    head.enabled(info.enabled as i32);
    if !info.enabled {
        return;
    }
    if let Some(mode) = current_mode(info).and_then(|i| modes.get(i)) {
        head.current_mode(mode);
    }
    head.position(info.logical[0], info.logical[1]);
    head.transform(wl_transform(&info.transform));
    head.scale(info.scale);
}

fn send_head(dh: &DisplayHandle, client: &Client, bound: &mut BoundManager, info: &OutputInfo) {
    let version = bound.manager.version();
    let Ok(head) =
        client.create_resource::<ZwlrOutputHeadV1, String, Subline>(dh, version, info.name.clone())
    else {
        return;
    };
    bound.manager.head(&head);
    head.name(info.name.clone());
    head.description(format!("{} {} ({})", info.make, info.model, info.name));
    if info.size_mm[0] > 0 && info.size_mm[1] > 0 {
        head.physical_size(info.size_mm[0], info.size_mm[1]);
    }
    let mut modes = Vec::new();
    for m in &info.modes {
        let data = ModeData {
            head: info.name.clone(),
            size: (m.size[0], m.size[1]),
            refresh: m.refresh_mhz,
        };
        let Ok(mode) =
            client.create_resource::<ZwlrOutputModeV1, ModeData, Subline>(dh, version, data)
        else {
            continue;
        };
        head.mode(&mode);
        mode.size(m.size[0], m.size[1]);
        if m.refresh_mhz > 0 {
            mode.refresh(m.refresh_mhz);
        }
        if m.preferred {
            mode.preferred();
        }
        modes.push(mode);
    }
    if version >= zwlr_output_head_v1::EVT_MAKE_SINCE {
        head.make(info.make.clone());
        head.model(info.model.clone());
        head.serial_number(info.serial.clone());
    }
    send_state(&head, &modes, info);
    bound.heads.push((info.name.clone(), head, modes));
}

pub fn init(dh: &DisplayHandle) {
    dh.create_global::<Subline, ZwlrOutputManagerV1, _>(VERSION, ());
}

impl smithay::wayland::output::OutputHandler for Subline {}

impl Subline {
    /// Tells clients what changed once the loop is idle, after any reply to an apply.
    pub fn output_management_changed(&mut self) {
        if self.protocols.output_management.queued
            || self.protocols.output_management.clients.is_empty()
        {
            return;
        }
        self.protocols.output_management.queued = true;
        self.loop_handle.insert_idle(|state| {
            state.protocols.output_management.queued = false;
            state.output_management_notify();
        });
    }

    fn output_management_notify(&mut self) {
        let new = self.heads_info();
        let dh = self.display_handle.clone();
        let m = &mut self.protocols.output_management;
        if new == m.current {
            return;
        }
        let old = std::mem::replace(&mut m.current, new);
        m.serial = m.serial.wrapping_add(1);
        for bound in m.clients.values_mut() {
            let Some(client) = bound.manager.client() else {
                continue;
            };
            // A head whose modes changed is sent anew.
            bound.heads.retain(|(name, head, modes)| {
                let same = old
                    .iter()
                    .find(|o| &o.name == name)
                    .zip(m.current.iter().find(|n| &n.name == name))
                    .is_some_and(|(o, n)| o.modes == n.modes);
                if !same {
                    modes.iter().for_each(|m| m.finished());
                    head.finished();
                }
                same
            });
            for info in &m.current {
                match bound.heads.iter().find(|(name, _, _)| *name == info.name) {
                    Some((_, head, modes)) => {
                        if old.iter().find(|o| o.name == info.name) != Some(info) {
                            send_state(head, modes, info);
                        }
                    }
                    None => send_head(&dh, &client, bound, info),
                }
            }
            bound.manager.done(m.serial);
            for (id, conf) in &bound.confs {
                if conf.is_some()
                    && let Ok(conf) = ZwlrOutputConfigurationV1::from_id(&dh, id.clone())
                {
                    conf.cancelled();
                }
            }
        }
    }
}

impl GlobalDispatch<ZwlrOutputManagerV1, ()> for Subline {
    fn bind(
        state: &mut Self,
        dh: &DisplayHandle,
        client: &Client,
        resource: New<ZwlrOutputManagerV1>,
        _: &(),
        data_init: &mut DataInit<'_, Self>,
    ) {
        let manager = data_init.init(resource, ());
        state.output_management_notify();
        let m = &mut state.protocols.output_management;
        let mut bound = BoundManager {
            manager: manager.clone(),
            heads: Vec::new(),
            confs: HashMap::new(),
        };
        let infos = m.current.clone();
        for info in &infos {
            send_head(dh, client, &mut bound, info);
        }
        manager.done(m.serial);
        m.clients.insert(client.id(), bound);
    }

    fn can_view(client: Client, _: &()) -> bool {
        super::unrestricted(&client)
    }
}

impl Dispatch<ZwlrOutputManagerV1, ()> for Subline {
    fn request(
        state: &mut Self,
        client: &Client,
        manager: &ZwlrOutputManagerV1,
        request: zwlr_output_manager_v1::Request,
        _: &(),
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        let m = &mut state.protocols.output_management;
        match request {
            zwlr_output_manager_v1::Request::CreateConfiguration { id, serial } => {
                let conf = data_init.init(id, ConfData { serial });
                if let Some(bound) = m.clients.get_mut(&client.id()) {
                    bound.confs.insert(conf.id(), Some(Vec::new()));
                }
                if serial != m.serial {
                    conf.cancelled();
                }
            }
            zwlr_output_manager_v1::Request::Stop => {
                m.clients.remove(&client.id());
                manager.finished();
            }
            _ => {}
        }
    }

    fn destroyed(state: &mut Self, client: ClientId, _: &ZwlrOutputManagerV1, _: &()) {
        state.protocols.output_management.clients.remove(&client);
    }
}

impl Dispatch<ZwlrOutputHeadV1, String> for Subline {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwlrOutputHeadV1,
        _: zwlr_output_head_v1::Request,
        _: &String,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(state: &mut Self, client: ClientId, resource: &ZwlrOutputHeadV1, _: &String) {
        if let Some(bound) = state.protocols.output_management.clients.get_mut(&client) {
            bound.heads.retain(|(_, h, _)| h != resource);
        }
    }
}

impl Dispatch<ZwlrOutputModeV1, ModeData> for Subline {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwlrOutputModeV1,
        _: zwlr_output_mode_v1::Request,
        _: &ModeData,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Dispatch<ZwlrOutputConfigurationV1, ConfData> for Subline {
    fn request(
        state: &mut Self,
        client: &Client,
        conf: &ZwlrOutputConfigurationV1,
        request: zwlr_output_configuration_v1::Request,
        data: &ConfData,
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        let m = &mut state.protocols.output_management;
        let outdated = data.serial != m.serial;
        let changes = m
            .clients
            .get_mut(&client.id())
            .and_then(|b| b.confs.get_mut(&conf.id()));
        match request {
            zwlr_output_configuration_v1::Request::EnableHead { id, head } => {
                let name = head.data::<String>().cloned();
                let ok = add(conf, changes, name.as_deref(), true, outdated);
                data_init.init(
                    id,
                    ConfHeadData(ok.then(|| (name.unwrap_or_default(), conf.clone()))),
                );
            }
            zwlr_output_configuration_v1::Request::DisableHead { head } => {
                add(
                    conf,
                    changes,
                    head.data::<String>().map(String::as_str),
                    false,
                    outdated,
                );
            }
            zwlr_output_configuration_v1::Request::Apply
            | zwlr_output_configuration_v1::Request::Test => {
                let test = matches!(request, zwlr_output_configuration_v1::Request::Test);
                let Some(changes) = changes else { return };
                let Some(list) = changes.take() else {
                    conf.post_error(
                        zwlr_output_configuration_v1::Error::AlreadyUsed,
                        "configuration already used",
                    );
                    return;
                };
                if outdated {
                    conf.cancelled();
                    return;
                }
                // The backend turns displays on and off: done once this dispatch is.
                let conf = conf.clone();
                state.loop_handle.insert_idle(move |state| {
                    if !conf.is_alive() {
                        return;
                    }
                    match state.outputs_set(&list, test) {
                        Ok(()) => conf.succeeded(),
                        Err(err) => {
                            tracing::warn!(%err, test, "output configuration failed");
                            conf.failed();
                        }
                    }
                    state.flush_clients();
                });
            }
            zwlr_output_configuration_v1::Request::Destroy => {
                if let Some(bound) = m.clients.get_mut(&client.id()) {
                    bound.confs.remove(&conf.id());
                }
            }
            _ => {}
        }
    }

    fn destroyed(
        state: &mut Self,
        client: ClientId,
        resource: &ZwlrOutputConfigurationV1,
        _: &ConfData,
    ) {
        if let Some(bound) = state.protocols.output_management.clients.get_mut(&client) {
            bound.confs.remove(&resource.id());
        }
    }
}

/// A head enabled or disabled in a configuration: false if it cannot be.
fn add(
    conf: &ZwlrOutputConfigurationV1,
    changes: Option<&mut Option<Vec<OutputChange>>>,
    name: Option<&str>,
    enabled: bool,
    outdated: bool,
) -> bool {
    let (Some(Some(list)), Some(name)) = (changes, name) else {
        conf.post_error(
            zwlr_output_configuration_v1::Error::AlreadyUsed,
            "configuration already used",
        );
        return false;
    };
    if outdated {
        return false;
    }
    if list.iter().any(|c| c.name == name) {
        conf.post_error(
            zwlr_output_configuration_v1::Error::AlreadyConfiguredHead,
            "head configured twice",
        );
        return false;
    }
    list.push(OutputChange {
        name: name.to_owned(),
        enabled: Some(enabled),
        ..Default::default()
    });
    true
}

impl Dispatch<ZwlrOutputConfigurationHeadV1, ConfHeadData> for Subline {
    fn request(
        state: &mut Self,
        client: &Client,
        conf_head: &ZwlrOutputConfigurationHeadV1,
        request: zwlr_output_configuration_head_v1::Request,
        data: &ConfHeadData,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let Some((name, conf)) = &data.0 else { return };
        let Some(Some(list)) = state
            .protocols
            .output_management
            .clients
            .get_mut(&client.id())
            .and_then(|b| b.confs.get_mut(&conf.id()))
        else {
            return;
        };
        let Some(change) = list.iter_mut().find(|c| &c.name == name) else {
            return;
        };
        use zwlr_output_configuration_head_v1::{Error, Request};
        match request {
            Request::SetMode { mode } => {
                match mode.data::<ModeData>().filter(|m| &m.head == name) {
                    Some(m) => {
                        change.mode = Some(
                            ModeSpec {
                                width: m.size.0,
                                height: m.size.1,
                                refresh_mhz: m.refresh,
                            }
                            .text(),
                        )
                    }
                    None => conf_head.post_error(Error::InvalidMode, "not a mode of this head"),
                }
            }
            Request::SetCustomMode {
                width,
                height,
                refresh,
            } => {
                change.mode = Some(
                    ModeSpec {
                        width,
                        height,
                        refresh_mhz: refresh.max(0),
                    }
                    .text(),
                );
            }
            Request::SetPosition { x, y } => change.position = Some([x, y]),
            Request::SetTransform { transform } => {
                match transform.into_result().ok().and_then(conf_transform) {
                    Some(t) => change.transform = Some(t.name().into()),
                    None => conf_head.post_error(Error::InvalidTransform, "unknown transform"),
                }
            }
            Request::SetScale { scale } => match scale > 0.0 {
                true => change.scale = Some(scale),
                false => conf_head.post_error(Error::InvalidScale, "scale must be above 0"),
            },
            Request::SetAdaptiveSync {
                state: WEnum::Value(_),
            } => {}
            Request::SetAdaptiveSync { .. } => conf_head.post_error(
                Error::InvalidAdaptiveSyncState,
                "unknown adaptive sync state",
            ),
            _ => {}
        }
    }
}
