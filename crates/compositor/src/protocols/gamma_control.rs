//! wlr-gamma-control-unstable-v1: wlsunset, gammastep and redshift set a display's gamma ramp.
//! Only displays with a gamma LUT take one; on the others a control fails at once. One client
//! per display; its ramp goes to the LUT (`color/`) until it lets go or dies. Shaped after
//! niri's.

use std::{fs::File, os::unix::fs::FileExt};

use smithay::{
    output::Output,
    reexports::{
        wayland_protocols_wlr::gamma_control::v1::server::{
            zwlr_gamma_control_manager_v1::{self, ZwlrGammaControlManagerV1},
            zwlr_gamma_control_v1::{self, ZwlrGammaControlV1},
        },
        wayland_server::{Client, DataInit, DisplayHandle, New, backend::ClientId},
    },
    wayland::{Dispatch2, GlobalDispatch2},
};

use crate::state::Subline;

pub const VERSION: u32 = 1;

pub struct GammaGlobal;

pub struct ManagerData;

/// Entries per channel; 0 for a control that failed.
pub struct ControlData(u32);

/// The controls held, a display each.
#[derive(Default)]
pub struct GammaControls {
    held: Vec<(Output, ZwlrGammaControlV1)>,
}

impl GammaControls {
    /// The display went: its control fails.
    pub fn output_removed(&mut self, output: &Output) {
        self.held.retain(|(o, control)| {
            if o == output {
                control.failed();
            }
            o != output
        });
    }

    fn of(&self, control: &ZwlrGammaControlV1) -> Option<Output> {
        self.held
            .iter()
            .find(|(_, c)| c == control)
            .map(|(o, _)| o.clone())
    }
}

pub fn init(dh: &DisplayHandle) {
    dh.create_global::<Subline, ZwlrGammaControlManagerV1, _>(VERSION, GammaGlobal);
}

impl GlobalDispatch2<ZwlrGammaControlManagerV1, Subline> for GammaGlobal {
    fn bind(
        &self,
        _: &mut Subline,
        _: &DisplayHandle,
        _: &Client,
        manager: New<ZwlrGammaControlManagerV1>,
        data_init: &mut DataInit<'_, Subline>,
    ) {
        data_init.init(manager, ManagerData);
    }

    fn can_view(&self, client: &Client) -> bool {
        super::unrestricted(client)
    }
}

impl Dispatch2<ZwlrGammaControlManagerV1, Subline> for ManagerData {
    fn request(
        &self,
        state: &mut Subline,
        _: &Client,
        _: &ZwlrGammaControlManagerV1,
        request: zwlr_gamma_control_manager_v1::Request,
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, Subline>,
    ) {
        let zwlr_gamma_control_manager_v1::Request::GetGammaControl { id, output } = request else {
            return;
        };
        let output = Output::from_resource(&output);
        let free = output.as_ref().filter(|o| {
            !state
                .protocols
                .gamma_control
                .held
                .iter()
                .any(|(held, _)| held == *o)
        });
        match free.and_then(|o| Some((o.clone(), state.color.hardware(o).lut?))) {
            Some((output, size)) => {
                let control = data_init.init(id, ControlData(size));
                control.gamma_size(size);
                tracing::info!(output = output.name(), size, "gamma control");
                state.protocols.gamma_control.held.push((output, control));
            }
            None => data_init.init(id, ControlData(0)).failed(),
        }
    }
}

impl Dispatch2<ZwlrGammaControlV1, Subline> for ControlData {
    fn request(
        &self,
        state: &mut Subline,
        _: &Client,
        control: &ZwlrGammaControlV1,
        request: zwlr_gamma_control_v1::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Subline>,
    ) {
        let zwlr_gamma_control_v1::Request::SetGamma { fd } = request else {
            return;
        };
        let Some(output) = state.protocols.gamma_control.of(control) else {
            return;
        };
        let mut ramp = vec![0u16; self.0 as usize * 3];
        let file = File::from(fd);
        let read = {
            // Safety: u16s are plain bytes, and the slice covers exactly them.
            let bytes = unsafe {
                std::slice::from_raw_parts_mut(
                    ramp.as_mut_ptr().cast::<u8>(),
                    std::mem::size_of_val(ramp.as_slice()),
                )
            };
            file.read_exact_at(bytes, 0)
                .and_then(|()| file.read_at(&mut [0], bytes.len() as u64))
        };
        match read {
            Ok(0) => {
                state.color.set_ramp(&output, Some(ramp));
                state.request_redraw();
            }
            other => {
                tracing::warn!(
                    ?other,
                    output = output.name(),
                    "gamma control: not a ramp of its size"
                );
                control.failed();
                state
                    .protocols
                    .gamma_control
                    .held
                    .retain(|(_, c)| c != control);
                state.color.set_ramp(&output, None);
                state.request_redraw();
            }
        }
    }

    fn destroyed(&self, state: &mut Subline, _: ClientId, control: &ZwlrGammaControlV1) {
        let Some(output) = state.protocols.gamma_control.of(control) else {
            return;
        };
        state
            .protocols
            .gamma_control
            .held
            .retain(|(_, c)| c != control);
        state.color.set_ramp(&output, None);
        state.request_redraw();
    }
}
