use smithay::{
    backend::renderer::utils::with_renderer_surface_state,
    desktop::{Window, find_popup_root_surface},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Rectangle},
    wayland::{
        compositor::{TraversalAction, with_states, with_surface_tree_downward},
        fractional_scale::{FractionalScaleHandler, with_fractional_scale},
        shell::xdg::SurfaceCachedState,
    },
};

use crate::{protocols::compositor::root_surface, state::Subline};

impl FractionalScaleHandler for Subline {
    fn new_fractional_scale(&mut self, surface: WlSurface) {
        let Some(scale) = self
            .current_output()
            .or(self.main_output())
            .map(|o| o.current_scale().fractional_scale())
        else {
            return;
        };
        let scale = match self.window_of_surface(&surface) {
            Some(window) => told_scale(&window, scale),
            None => scale,
        };
        with_states(&surface, |states| {
            with_fractional_scale(states, |f| f.set_preferred_scale(scale));
        });
    }
}

impl Subline {
    /// The window `surface` belongs to: its own, a subsurface's or a popup's.
    fn window_of_surface(&self, surface: &WlSurface) -> Option<Window> {
        let mut root = root_surface(surface);
        if let Some(popup) = self.protocols.popups.find_popup(&root) {
            root = root_surface(&find_popup_root_surface(&popup).ok()?);
        }
        self.window_for_surface(&root)
    }

    /// A popup about to be configured the first time: of a window that cannot draw below 1, it
    /// is told so too, having been made before the popup was known to be that window's.
    pub fn popup_scale(&self, popup: &WlSurface) {
        let Some(window) = self.window_of_surface(popup) else {
            return;
        };
        with_surface_tree_downward(
            popup,
            (),
            |_, _, _| TraversalAction::DoChildren(()),
            |_, states, _| {
                with_fractional_scale(states, |f| {
                    if let Some(scale) = f.preferred_scale() {
                        f.set_preferred_scale(told_scale(&window, scale))
                    }
                })
            },
            |_, _, _| true,
        );
    }
}

/// Marks a window that cannot draw below scale 1.
struct DrawsAtOne;

/// The scale `window` is told on a display of `scale`.
fn told_scale(window: &Window, scale: f64) -> f64 {
    match window.user_data().get::<DrawsAtOne>() {
        Some(DrawsAtOne) => scale.max(1.0),
        None => scale,
    }
}

/// Every surface of `window` told the scale of a display of `scale`.
pub fn tell_scale(window: &Window, scale: f64) {
    let scale = told_scale(window, scale);
    window
        .with_surfaces(|_, states| with_fractional_scale(states, |f| f.set_preferred_scale(scale)));
}

/// How far (logical px) a drawn size may be from the declared size times the scale and still
/// match it: rounding of the buffer and its edges.
const SLACK: f64 = 4.0;

/// After `window`'s commit: told a scale below 1, its surface is the size it declares times
/// that scale. Electron does so, drawing in physical pixels with no viewport destination; such a
/// window is told 1 from then on.
pub fn mark_if_draws_small(window: &Window) {
    if window.user_data().get::<DrawsAtOne>().is_some() {
        return;
    }
    let Some(toplevel) = window.toplevel() else {
        return;
    };
    let surface = toplevel.wl_surface();
    let (told, geometry) = with_states(surface, |states| {
        (
            with_fractional_scale(states, |f| f.preferred_scale()),
            states
                .cached_state
                .get::<SurfaceCachedState>()
                .current()
                .geometry,
        )
    });
    let declared: Option<Rectangle<i32, Logical>> = geometry.or_else(|| {
        toplevel
            .with_committed_state(|s| s.and_then(|s| s.size))
            .map(Rectangle::from_size)
    });
    let drawn = with_renderer_surface_state(surface, |s| s.surface_size()).flatten();
    let (Some(told), Some(declared), Some(drawn)) = (told, declared, drawn) else {
        return;
    };
    // A shadow around the declared rectangle is as wide on the far side.
    let scaled = |loc: i32, size: i32, drawn: i32| {
        let whole = (2 * loc + size) as f64;
        whole - drawn as f64 > SLACK && (whole * told - drawn as f64).abs() <= SLACK
    };
    if told >= 1.0
        || !scaled(declared.loc.x, declared.size.w, drawn.w)
        || !scaled(declared.loc.y, declared.size.h, drawn.h)
    {
        return;
    }
    window.user_data().insert_if_missing(|| DrawsAtOne);
    tell_scale(window, told);
    tracing::info!(
        app = crate::state::window_app_id(window),
        "draws small below scale 1, told 1"
    );
}
