//! The Wayland protocols subline serves: their globals, made once at start, and the handlers
//! Smithay calls on `Subline`, a file each.

mod activation;
pub mod compositor;
mod cursor_shape;
mod data_control;
mod dmabuf;
pub mod foreign_toplevel;
pub mod fractional_scale;
pub mod gamma_control;
mod idle_inhibit;
mod idle_notify;
pub mod image_copy_capture;
pub mod input_method;
mod layer_shell;
pub mod output_management;
mod primary_selection;
pub mod screencopy;
mod seat;
mod security_context;
mod session_lock;
mod shortcuts_inhibit;
pub mod text_input;
mod virtual_keyboard;
mod virtual_pointer;
mod xdg_decoration;
mod xdg_foreign;
mod xdg_shell;

use smithay::{
    reexports::{
        wayland_protocols::wp::text_input::zv3::server::zwp_text_input_manager_v3::ZwpTextInputManagerV3,
        wayland_protocols_misc::zwp_input_method_v2::server::zwp_input_method_manager_v2::ZwpInputMethodManagerV2,
        wayland_server::DisplayHandle,
    },
    wayland::{
        compositor::CompositorState,
        content_type::ContentTypeState,
        cursor_shape::CursorShapeManagerState,
        dmabuf::DmabufState,
        fractional_scale::FractionalScaleManagerState,
        idle_inhibit::IdleInhibitManagerState,
        keyboard_shortcuts_inhibit::KeyboardShortcutsInhibitState,
        output::OutputManagerState,
        pointer_constraints::PointerConstraintsState,
        pointer_gestures::PointerGesturesState,
        presentation::PresentationState,
        relative_pointer::RelativePointerManagerState,
        security_context::SecurityContextState,
        selection::{
            data_device::DataDeviceState, ext_data_control,
            primary_selection::PrimarySelectionState, wlr_data_control,
        },
        session_lock::SessionLockManagerState,
        shell::{
            wlr_layer::WlrLayerShellState,
            xdg::{XdgShellState, decoration::XdgDecorationState, dialog::XdgDialogState},
        },
        shm::ShmState,
        single_pixel_buffer::SinglePixelBufferState,
        tablet_manager::TabletManagerState,
        viewporter::ViewporterState,
        virtual_keyboard::VirtualKeyboardManagerState,
        virtual_pointer::VirtualPointerManagerState,
        xdg_activation::XdgActivationState,
        xdg_foreign::XdgForeignState,
    },
};

pub use compositor::{ClientState, unrestricted};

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
    pub idle_notify: idle_notify::IdleNotify,
    pub primary_selection: PrimarySelectionState,
    pub shortcuts_inhibit: KeyboardShortcutsInhibitState,
    pub ext_data_control: ext_data_control::DataControlState,
    pub wlr_data_control: wlr_data_control::DataControlState,
    pub xdg_foreign: XdgForeignState,
    pub foreign_toplevels: foreign_toplevel::ForeignToplevels,
    pub image_copy_capture: image_copy_capture::ImageCopyCapture,
    pub layer_shell: WlrLayerShellState,
    pub session_lock: SessionLockManagerState,
    _security_context: SecurityContextState,
    pub gamma_control: gamma_control::GammaControls,
    pub popups: smithay::desktop::PopupManager,
    /// Remote desktop servers' pointers, while they are there.
    pub remote_pointers: Vec<smithay::wayland::virtual_pointer::VirtualPointerDevice>,
}

/// The globals served, by interface name, for `subline msg version`; linux-dmabuf besides where
/// the backend has a render node.
pub const GLOBALS: &[&str] = &[
    "wl_compositor",
    "wl_subcompositor",
    "wl_shm",
    "wl_seat",
    "wl_output",
    "zxdg_output_manager_v1",
    "wl_data_device_manager",
    "zwp_primary_selection_device_manager_v1",
    "xdg_wm_base",
    "xdg_activation_v1",
    "zxdg_decoration_manager_v1",
    "xdg_wm_dialog_v1",
    "zxdg_exporter_v2",
    "zxdg_importer_v2",
    "wp_viewporter",
    "wp_fractional_scale_manager_v1",
    "wp_presentation",
    "wp_single_pixel_buffer_manager_v1",
    "wp_content_type_manager_v1",
    "wp_cursor_shape_manager_v1",
    "zwp_idle_inhibit_manager_v1",
    "ext_idle_notifier_v1",
    "zwp_pointer_constraints_v1",
    "zwp_relative_pointer_manager_v1",
    "zwp_pointer_gestures_v1",
    "zwp_tablet_manager_v2",
    "zwp_keyboard_shortcuts_inhibit_manager_v1",
    "zwp_text_input_manager_v3",
    "zwp_input_method_manager_v2",
    "zwp_virtual_keyboard_manager_v1",
    "zwlr_virtual_pointer_manager_v1",
    "zwlr_output_manager_v1",
    "zwlr_screencopy_manager_v1",
    "zwlr_gamma_control_manager_v1",
    "ext_image_copy_capture_manager_v1",
    "ext_output_image_capture_source_manager_v1",
    "ext_foreign_toplevel_image_capture_source_manager_v1",
    "ext_foreign_toplevel_list_v1",
    "zwlr_foreign_toplevel_manager_v1",
    "ext_data_control_manager_v1",
    "zwlr_data_control_manager_v1",
    "zwlr_layer_shell_v1",
    "ext_session_lock_manager_v1",
    "wp_security_context_manager_v1",
];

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
        let presentation = PresentationState::new::<Subline>(
            dh,
            <smithay::utils::Monotonic as smithay::utils::ClockSource>::ID as u32,
        );
        output_management::init(dh);
        FractionalScaleManagerState::new::<Subline>(dh);
        dh.create_global::<Subline, ZwpTextInputManagerV3, _>(1, text_input::TextInputGlobal);
        dh.create_global::<Subline, ZwpInputMethodManagerV2, _>(1, input_method::InputMethodGlobal);
        VirtualKeyboardManagerState::new::<Subline, _>(dh, unrestricted);
        VirtualPointerManagerState::new::<Subline, _>(dh, unrestricted);
        XdgDecorationState::new::<Subline>(dh);
        XdgDialogState::new::<Subline>(dh);
        SinglePixelBufferState::new::<Subline>(dh);
        ContentTypeState::new::<Subline>(dh);
        CursorShapeManagerState::new::<Subline>(dh);
        PointerConstraintsState::new::<Subline>(dh);
        RelativePointerManagerState::new::<Subline>(dh);
        PointerGesturesState::new::<Subline>(dh);
        TabletManagerState::new::<Subline>(dh);
        screencopy::init(dh);
        gamma_control::init(dh);
        idle_notify::init(dh);
        let primary_selection = PrimarySelectionState::new::<Subline>(dh);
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
            idle_notify: Default::default(),
            ext_data_control: ext_data_control::DataControlState::new::<Subline, _>(
                dh,
                Some(&primary_selection),
                unrestricted,
            ),
            wlr_data_control: wlr_data_control::DataControlState::new::<Subline, _>(
                dh,
                Some(&primary_selection),
                unrestricted,
            ),
            primary_selection,
            shortcuts_inhibit: KeyboardShortcutsInhibitState::new::<Subline>(dh),
            xdg_foreign: XdgForeignState::new::<Subline>(dh),
            foreign_toplevels: foreign_toplevel::ForeignToplevels::new(dh),
            image_copy_capture: image_copy_capture::ImageCopyCapture::new(dh),
            layer_shell: WlrLayerShellState::new_with_filter::<Subline, _>(dh, unrestricted),
            session_lock: SessionLockManagerState::new::<Subline, _>(dh, unrestricted),
            _security_context: SecurityContextState::new::<Subline, _>(dh, unrestricted),
            gamma_control: Default::default(),
            popups: Default::default(),
            remote_pointers: Vec::new(),
        }
    }
}

smithay::delegate_dispatch2!(Subline);
