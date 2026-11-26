use smithay::{
    backend::renderer::element::{
        Kind,
        solid::{SolidColorBuffer, SolidColorRenderElement},
    },
    utils::{Logical, Point},
};
use subline_ipc::View;

use super::Dock;
use crate::look::{Role, role_f32};
use crate::{
    scene::Scene,
    state::Subline,
    surfaces::{Cx, Here},
};

const HANDLE: (i32, i32) = (120, 5);
const HANDLE_GAP: i32 = 8;
const KEYBOARD_HINT: (i32, i32) = (5, 72);

impl Dock {
    /// A visual cue only: the bottom-edge gesture works along the whole edge.
    pub fn handle_element(
        &mut self,
        cx: &Cx,
        scene: &Scene,
        edge: bool,
        scale: f64,
    ) -> Option<SolidColorRenderElement> {
        if !cx.settings.flag("hints.handle") || scene.view != View::Cell || scene.dock || edge {
            return None;
        }
        let view = cx.viewport;
        let loc = (
            view.loc.x + (view.size.w - HANDLE.0) / 2,
            view.loc.y + view.size.h - HANDLE_GAP - HANDLE.1,
        );
        let buffer = self.handle.get_or_insert_with(SolidColorBuffer::default);
        buffer.update(HANDLE, role_f32(Role::DockHandle));
        let loc: Point<i32, Logical> = loc.into();
        Some(SolidColorRenderElement::from_buffer(
            buffer,
            loc.to_physical_precise_round(scale),
            scale,
            1.0,
            Kind::Unspecified,
        ))
    }

    pub fn keyboard_hint_element(
        &mut self,
        cx: &Cx,
        scene: &Scene,
        keyboard_up: bool,
        edge: bool,
        scale: f64,
    ) -> Option<SolidColorRenderElement> {
        if !cx.settings.flag("hints.keyboard") || scene.view != View::Cell || keyboard_up || edge {
            return None;
        }
        let zone = subline_gesture::EdgeZone::RIGHT_BOTTOM;
        if cx.config.action_of(zone) != Some(subline_gesture::EdgeAction::Keyboard) {
            return None;
        }
        let view = cx.viewport;
        let (from, to) = cx.config.zones.span(zone);
        let zone_top = view.loc.y + (view.size.h as f64 * from) as i32;
        let zone_h = (view.size.h as f64 * (to - from)) as i32;
        let loc: Point<i32, Logical> = (
            view.loc.x + view.size.w - HANDLE_GAP - KEYBOARD_HINT.0,
            zone_top + (zone_h - KEYBOARD_HINT.1) / 2,
        )
            .into();
        let buffer = self
            .keyboard_hint
            .get_or_insert_with(SolidColorBuffer::default);
        buffer.update(KEYBOARD_HINT, role_f32(Role::DockHandle));
        Some(SolidColorRenderElement::from_buffer(
            buffer,
            loc.to_physical_precise_round(scale),
            scale,
            1.0,
            Kind::Unspecified,
        ))
    }
}

impl Subline {
    /// The handle and the keyboard's hint along display `here`'s edges.
    pub fn hint_elements(&mut self, here: &Here, scale: f64) -> Vec<SolidColorRenderElement> {
        self.with_dock(here, |dock, cx, scene, kit, _, _| {
            let edge = kit.edge.is_some();
            let mut hints: Vec<SolidColorRenderElement> = dock
                .handle_element(cx, scene, edge, scale)
                .into_iter()
                .collect();
            hints.extend(dock.keyboard_hint_element(cx, scene, kit.keyboard_up, edge, scale));
            hints
        })
    }
}
