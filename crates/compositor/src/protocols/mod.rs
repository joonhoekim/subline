//! The Wayland protocols subline serves: their globals, made once at start, and the handlers
//! Smithay calls on `Subline`, a file each.

mod activation;
mod compositor;
mod dmabuf;
mod fractional_scale;
mod idle_inhibit;
pub mod output_management;
mod seat;
pub mod text_input;
mod xdg_shell;

use smithay::{
    reexports::{
        wayland_protocols::wp::text_input::zv3::server::zwp_text_input_manager_v3::ZwpTextInputManagerV3,
        wayland_server::DisplayHandle,
    },
    wayland::{
        compositor::CompositorState,
        dmabuf::DmabufState,
        fractional_scale::FractionalScaleManagerState,
        idle_inhibit::IdleInhibitManagerState,
        output::OutputManagerState,
        presentation::PresentationState,
        selection::data_device::DataDeviceState,
        shell::xdg::XdgShellState,
        shm::ShmState,
        viewporter::ViewporterState,
        xdg_activation::XdgActivationState,
    },
};

pub use compositor::ClientState;

use crate::state::Subline;

/// What Smithay keeps of each protocol. The dmabuf global is made by the backend that can
/// import buffers (udev); the others are here from the start.
pub struct Protocols {
    pub compositor: CompositorState,
    pub xdg_shell: XdgShellState,
    pub shm: ShmState,
    _output_manager: OutputManagerState,
    pub seat: smithay::input::SeatState<Subline>,
    pub data_device: DataDeviceState,
    pub activation: XdgActivationState,
    pub dmabuf: DmabufState,
    _presentation: PresentationState,
    /// What wlr-output-management clients were last told.
    pub output_management: output_management::OutputManagement,
}

impl Protocols {
    pub fn new(dh: &DisplayHandle) -> Self {
        let compositor = CompositorState::new::<Subline>(dh);
        let xdg_shell = XdgShellState::new::<Subline>(dh);
        let shm = ShmState::new::<Subline>(dh, vec![]);
        let output_manager = OutputManagerState::new_with_xdg_output::<Subline>(dh);
        let data_device = DataDeviceState::new::<Subline>(dh);
        IdleInhibitManagerState::new::<Subline>(dh);
        ViewporterState::new::<Subline>(dh);
        let activation = XdgActivationState::new::<Subline>(dh);
        let presentation = PresentationState::new::<Subline>(dh, <smithay::utils::Monotonic as smithay::utils::ClockSource>::ID as u32);
        output_management::init(dh);
        FractionalScaleManagerState::new::<Subline>(dh);
        dh.create_global::<Subline, ZwpTextInputManagerV3, _>(1, text_input::TextInputGlobal);
        Self {
            compositor,
            xdg_shell,
            shm,
            _output_manager: output_manager,
            seat: smithay::input::SeatState::new(),
            data_device,
            activation,
            dmabuf: DmabufState::new(),
            _presentation: presentation,
            output_management: Default::default(),
        }
    }
}

smithay::delegate_dispatch2!(Subline);
