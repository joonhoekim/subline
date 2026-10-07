use smithay::backend::renderer::element::{
    Kind,
    solid::{SolidColorBuffer, SolidColorRenderElement},
};
use subline_gesture::Axis;

use crate::state::Subline;

const DOT: i32 = 8;
const GAP: i32 = 10;
const PAD: i32 = 8;
const MARGIN: i32 = 20;
// Premultiplied alpha.
const ACTIVE: [f32; 4] = [0.95, 0.95, 0.95, 0.95];
const IDLE: [f32; 4] = [0.35, 0.35, 0.35, 0.35];
const BACKDROP: [f32; 4] = [0.0, 0.0, 0.0, 0.45];

#[derive(Default)]
pub struct Indicator {
    buffers: Vec<SolidColorBuffer>,
}

impl Subline {
    /// The page indicator shown only while a swipe is held (3장 Peek): where a release would land.
    pub fn indicator_elements(&mut self, scale: f64) -> Vec<SolidColorRenderElement> {
        let Some(drag) = self.drag else { return Vec::new() };
        let Some(view) = self.space.outputs().next().and_then(|o| self.space.output_geometry(o)) else {
            return Vec::new();
        };
        let (count, current) = match drag.axis {
            Axis::Horizontal => {
                let ws = &self.ribbon.workspaces()[self.ribbon.active_workspace()];
                (ws.columns().len(), ws.active_column())
            }
            Axis::Vertical => (self.ribbon.workspaces().len(), self.ribbon.active_workspace()),
        };
        if count < 2 {
            return Vec::new();
        }
        let target = current.saturating_add_signed(drag.landing).min(count - 1);

        let length = count as i32 * DOT + (count as i32 - 1) * GAP + 2 * PAD;
        let thickness = DOT + 2 * PAD;
        let (backdrop, step, first) = match drag.axis {
            Axis::Horizontal => {
                let origin = ((view.size.w - length) / 2, view.size.h - MARGIN - thickness);
                ((origin, (length, thickness)), (DOT + GAP, 0), (origin.0 + PAD, origin.1 + PAD))
            }
            Axis::Vertical => {
                let origin = (view.size.w - MARGIN - thickness, (view.size.h - length) / 2);
                ((origin, (thickness, length)), (0, DOT + GAP), (origin.0 + PAD, origin.1 + PAD))
            }
        };

        let mut rects = vec![(backdrop.0, backdrop.1, BACKDROP)];
        for i in 0..count as i32 {
            let color = if i as usize == target { ACTIVE } else { IDLE };
            rects.push(((first.0 + step.0 * i, first.1 + step.1 * i), (DOT, DOT), color));
        }
        let buffers = &mut self.indicator.buffers;
        buffers.resize_with(rects.len(), || SolidColorBuffer::new((1, 1), [0.0; 4]));
        // Dots first: the first element is drawn on top.
        rects
            .iter()
            .rev()
            .zip(buffers.iter_mut())
            .map(|(&(loc, size, color), buffer)| {
                buffer.update(size, color);
                let loc = (view.loc.x + loc.0, view.loc.y + loc.1);
                let physical = ((loc.0 as f64 * scale).round() as i32, (loc.1 as f64 * scale).round() as i32);
                SolidColorRenderElement::from_buffer(buffer, physical, scale, 1.0, Kind::Unspecified)
            })
            .collect()
    }
}
