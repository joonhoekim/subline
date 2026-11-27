//! wlr-layer-shell: a surface goes on the display it asks for (else the one with the keyboard)
//! and is laid out there; its exclusive zone moves the windows aside. Popups of a layer surface
//! stay on its display.

use smithay::{
    desktop::{
        LayerSurface, PopupKind, WindowSurfaceType, get_popup_toplevel_coords, layer_map_for_output,
    },
    output::Output,
    reexports::wayland_server::protocol::{wl_output::WlOutput, wl_surface::WlSurface},
    wayland::{
        compositor::{get_parent, send_surface_state, with_states},
        fractional_scale::with_fractional_scale,
        shell::{
            wlr_layer::{
                Layer, LayerSurface as WlrLayerSurface, LayerSurfaceData, WlrLayerShellHandler,
                WlrLayerShellState,
            },
            xdg::PopupSurface,
        },
    },
};

use crate::state::Subline;

impl WlrLayerShellHandler for Subline {
    fn shell_state(&mut self) -> &mut WlrLayerShellState {
        &mut self.protocols.layer_shell
    }

    fn new_layer_surface(
        &mut self,
        surface: WlrLayerSurface,
        output: Option<WlOutput>,
        _layer: Layer,
        namespace: String,
    ) {
        let output = output
            .as_ref()
            .and_then(Output::from_resource)
            .or_else(|| self.current_output().or(self.main_output()).cloned());
        let Some(output) = output else {
            surface.send_close();
            return;
        };
        tracing::debug!(output = output.name(), namespace, "layer surface");
        let mapped =
            layer_map_for_output(&output).map_layer(&LayerSurface::new(surface, namespace));
        if let Err(err) = mapped {
            tracing::warn!(%err, "layer surface");
        }
    }

    fn new_popup(&mut self, parent: WlrLayerSurface, popup: PopupSurface) {
        self.unconstrain_layer_popup(parent.wl_surface(), &popup);
    }

    fn layer_destroyed(&mut self, surface: WlrLayerSurface) {
        for output in self
            .displays
            .outputs()
            .into_iter()
            .chain(self.displays.mirrors.iter().map(|m| m.output.clone()))
        {
            let mut map = layer_map_for_output(&output);
            let layer = map
                .layers()
                .find(|l| l.layer_surface() == &surface)
                .cloned();
            if let Some(layer) = layer {
                map.unmap_layer(&layer);
            }
        }
        if self.key_focus.layer.as_ref() == Some(surface.wl_surface()) {
            self.key_focus.layer = None;
        }
        self.layers_changed();
    }
}

impl Subline {
    /// A commit of a layer surface or one of its subsurfaces: the first one is answered with a
    /// configure, later ones lay its display's layers out again. False for other surfaces,
    /// popups of layer surfaces among them (they are mapped as any popup).
    pub fn layer_commit(&mut self, surface: &WlSurface) -> bool {
        let mut root = surface.clone();
        while let Some(parent) = get_parent(&root) {
            root = parent;
        }
        let Some((output, _)) = self
            .layer_of(&root)
            .filter(|(_, l)| *l.wl_surface() == root)
        else {
            return false;
        };
        self.queue_redraw(&output);
        if *surface != root {
            return true;
        }
        let before = layer_map_for_output(&output).non_exclusive_zone();
        let mut map = layer_map_for_output(&output);
        map.arrange();
        let Some(layer) = map
            .layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)
            .cloned()
        else {
            return true;
        };
        let after = map.non_exclusive_zone();
        drop(map);
        let configured = with_states(surface, |states| {
            states
                .data_map
                .get::<LayerSurfaceData>()
                .is_some_and(|d| d.lock().unwrap().initial_configure_sent)
        });
        if !configured {
            let scale = output.current_scale();
            with_states(surface, |states| {
                send_surface_state(
                    surface,
                    states,
                    scale.integer_scale(),
                    output.current_transform(),
                );
                with_fractional_scale(states, |f| f.set_preferred_scale(scale.fractional_scale()));
            });
            layer.layer_surface().send_configure();
        }
        if before != after {
            self.relayout();
        }
        self.keyboard_focus_update();
        true
    }

    /// A layer surface came or went, or its zone changed: windows make room, the keyboard is
    /// decided again.
    pub fn layers_changed(&mut self) {
        self.request_redraw();
        self.relayout();
    }

    fn unconstrain_layer_popup(&self, parent: &WlSurface, popup: &PopupSurface) {
        let Some((output, layer)) = self.layer_of(parent) else {
            return;
        };
        let Some(view) = self.popup_room(&output) else {
            return;
        };
        let Some(at) = self
            .layers_on(&output, &[layer.layer()])
            .into_iter()
            .find(|(l, _)| *l == layer)
            .map(|(_, at)| at)
        else {
            return;
        };
        let mut target = view;
        target.loc -= get_popup_toplevel_coords(&PopupKind::Xdg(popup.clone()));
        target.loc -= at;
        popup.with_pending_state(|state| {
            state.geometry = state.positioner.get_unconstrained_geometry(target);
        });
    }
}
