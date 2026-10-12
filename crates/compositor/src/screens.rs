//! Every display: where it sits among the others, which is the space the pointer moves in, and
//! where its own view lies in the space of windows. Views lie far apart there, so the cells laid
//! out around one display never reach another.

use std::time::Duration;

use smithay::{
    backend::renderer::element::{
        AsRenderElements, Kind,
        solid::{SolidColorBuffer, SolidColorRenderElement},
        surface::WaylandSurfaceRenderElement,
        utils::RescaleRenderElement,
    },
    output::Output,
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        wayland_server::backend::GlobalId,
    },
    utils::{Logical, Point, Rectangle},
};

use crate::{render::ShellElement, state::Subline};

/// Further apart than any grid of cells reaches.
pub const VIEW_STRIDE: i32 = 1 << 20;
const BACKDROP: [f32; 4] = [0.11, 0.12, 0.14, 1.0];

pub struct Screen {
    pub output: Output,
    /// The panel the touchscreen lies on (eDP, DSI, LVDS).
    pub builtin: bool,
    /// The view's place in the space: the first display's is the origin.
    slot: i32,
    pub global: Option<GlobalId>,
    backdrop: SolidColorBuffer,
    /// In grid mode, the cell it shows; the main display's is the ribbon's own.
    pub cell: Option<usize>,
}

impl Screen {
    /// What a monitor is known by when it comes back: its EDID, and the connector.
    fn key(&self) -> String {
        let p = self.output.physical_properties();
        format!("{}|{}|{}|{}", p.make, p.model, p.serial_number, self.output.name())
    }
}

/// The first is the main display: the built-in panel, or else the first connected.
#[derive(Default)]
pub struct Screens {
    pub list: Vec<Screen>,
    /// The display the keyboard is on, when not the main one.
    focused: Option<Output>,
    /// The cell each monitor showed when it went.
    remembered: Vec<(String, usize)>,
    /// The grid the cells were given in.
    grid: Option<(usize, usize)>,
    pub several: bool,
}

impl Screens {
    pub fn find(&self, output: &Output) -> Option<&Screen> {
        self.list.iter().find(|s| &s.output == output)
    }
}

pub fn is_builtin(connector_name: &str) -> bool {
    ["eDP", "DSI", "LVDS"].iter().any(|p| connector_name.starts_with(p))
}

/// A guess for a monitor's scale from its density, until the user picks one: 1 per 110 ppi in
/// quarters, between 1 and 3.
pub fn guess_scale(width_px: i32, width_mm: i32) -> f64 {
    if width_mm <= 0 || width_px <= 0 {
        return 1.0;
    }
    let ppi = width_px as f64 / (width_mm as f64 / 25.4);
    ((ppi / 110.0) * 4.0).round().clamp(4.0, 12.0) / 4.0
}

/// The point of `rects` nearest `p`.
fn clamp_to(rects: &[Rectangle<i32, Logical>], p: Point<f64, Logical>) -> Option<Point<f64, Logical>> {
    rects
        .iter()
        .map(|r| {
            let (x0, y0) = (r.loc.x as f64, r.loc.y as f64);
            Point::from((p.x.clamp(x0, x0 + r.size.w as f64 - 1.0), p.y.clamp(y0, y0 + r.size.h as f64 - 1.0)))
        })
        .min_by(|a: &Point<f64, Logical>, b| {
            let d = |q: &Point<f64, Logical>| (q.x - p.x).powi(2) + (q.y - p.y).powi(2);
            d(a).total_cmp(&d(b))
        })
}

impl Subline {
    pub fn primary_output(&self) -> Option<&Output> {
        self.screens.list.first().map(|s| &s.output)
    }

    pub fn is_primary(&self, output: &Output) -> bool {
        self.primary_output() == Some(output)
    }

    /// A display that came: the built-in panel goes first, the rest to the right in the order
    /// they came.
    pub fn add_screen(&mut self, output: Output, builtin: bool, global: Option<GlobalId>) {
        let slot = (0..).find(|n| !self.screens.list.iter().any(|s| s.slot == *n)).unwrap();
        self.space.map_output(&output, (slot * VIEW_STRIDE, 0));
        tracing::info!(name = output.name(), builtin, slot, "display added");
        let mut screen = Screen { output, builtin, slot, global, backdrop: SolidColorBuffer::new((1, 1), BACKDROP), cell: None };
        if builtin || self.screens.list.is_empty() {
            screen.cell = Some(self.ribbon.shown());
            self.screens.list.insert(0, screen);
        } else {
            let key = screen.key();
            let remembered = self.screens.remembered.iter().find(|(k, _)| *k == key).map(|(_, c)| *c);
            screen.cell = remembered.filter(|&c| self.cell_free(c)).or_else(|| self.free_cell());
            self.screens.list.push(screen);
        }
        self.relayout();
    }

    /// A display that went. Nothing on the others moves; a pointer that was on it comes back to
    /// the nearest place that is still shown.
    pub fn remove_screen(&mut self, output: &Output) {
        let Some(i) = self.screens.list.iter().position(|s| &s.output == output) else { return };
        let pointer = self.pointer_global();
        let screen = self.screens.list.remove(i);
        let key = screen.key();
        self.screens.remembered.retain(|(k, _)| *k != key);
        if let Some(cell) = screen.cell {
            self.screens.remembered.push((key, cell));
        }
        if self.screens.focused.as_ref() == Some(output) {
            self.screens.focused = None;
            let main = self.screens.list.first().and_then(|s| s.cell);
            if let Some(main) = main {
                self.ribbon.focus_workspace_at(main);
            }
        }
        self.space.unmap_output(output);
        tracing::info!(name = output.name(), "display removed");
        self.relayout();
        if let Some(pointer) = pointer {
            self.pointer_warp(pointer);
        }
        // Clients binding it just now must not find it gone: hidden first, removed later.
        if let Some(global) = screen.global {
            self.display_handle.disable_global::<Subline>(global.clone());
            let _ = self.loop_handle.insert_source(Timer::from_duration(Duration::from_secs(10)), move |_, _, state| {
                state.display_handle.remove_global::<Subline>(global.clone());
                TimeoutAction::Drop
            });
        }
    }

    /// Places the displays side by side from the main one at the origin, tops aligned, and tells
    /// clients where each lies.
    pub fn arrange_screens(&mut self) {
        let mut x = 0;
        for screen in &self.screens.list {
            let Some(size) = self.space.output_geometry(&screen.output).map(|g| g.size) else { continue };
            let at = Point::from((x, 0));
            if screen.output.current_location() != at {
                screen.output.change_current_state(None, None, None, Some(at));
            }
            x += size.w;
        }
    }

    fn cell_free(&self, cell: usize) -> bool {
        cell < self.ribbon.workspaces().len() && cell != self.ribbon.shown() && cell != self.ribbon.active_workspace() && !self.screens.list.iter().any(|s| s.cell == Some(cell))
    }

    /// The first cell no display shows, in grid order from the one after the main display's.
    fn free_cell(&self) -> Option<usize> {
        self.ribbon.grid()?;
        let n = self.ribbon.workspaces().len();
        let from = self.ribbon.shown() + 1;
        (0..n).map(|i| (from + i) % n).find(|&c| self.cell_free(c))
    }

    fn focused_index(&self) -> usize {
        self.screens.focused.as_ref().and_then(|f| self.screens.list.iter().position(|s| &s.output == f)).unwrap_or(0)
    }

    /// Keeps each display on its cell as the active cell moves: the display the keyboard is on
    /// follows it, unless another display shows that cell, which then takes the keyboard. Only a
    /// grid is shared out; on a ribbon the monitors show nothing yet.
    pub fn displays_follow(&mut self) {
        if self.screens.list.is_empty() {
            return;
        }
        let grid = self.ribbon.grid();
        if grid != self.screens.grid {
            self.screens.grid = grid;
            self.screens.focused = None;
            self.ribbon.set_anchor(None);
            self.screens.list[0].cell = Some(self.ribbon.active_workspace());
            for i in 1..self.screens.list.len() {
                self.screens.list[i].cell = None;
                self.screens.list[i].cell = self.free_cell();
            }
        }
        if grid.is_none() {
            return;
        }
        let active = self.ribbon.active_workspace();
        let focused = self.focused_index();
        if self.screens.list[focused].cell != Some(active) {
            match self.screens.list.iter().position(|s| s.cell == Some(active)) {
                Some(other) => self.screens.focused = (other != 0).then(|| self.screens.list[other].output.clone()),
                None => self.screens.list[focused].cell = Some(active),
            }
        }
        let main = self.screens.list[0].cell;
        self.ribbon.set_anchor(if self.focused_index() == 0 { None } else { main });
    }

    /// Gives the monitors cells anew from the main display's, as when the grid changes.
    pub fn displays_replace(&mut self) {
        self.screens.grid = None;
    }

    /// The keyboard goes to the display `output`, to the focused tile of its cell.
    pub fn focus_display(&mut self, output: &Output) {
        let Some(i) = self.screens.list.iter().position(|s| &s.output == output) else { return };
        if i == self.focused_index() {
            return;
        }
        if let Some(cell) = self.screens.list[i].cell
            && self.ribbon.focus_workspace_at(cell)
        {
            self.relayout();
        }
    }

    pub fn focus_main(&mut self) {
        if let Some(main) = self.primary_output().cloned() {
            self.focus_display(&main);
        }
    }

    /// The display a window is on.
    pub fn output_of(&self, window: &smithay::desktop::Window) -> Option<Output> {
        let at = self.space.element_location(window)?;
        self.output_at(at.to_f64())
    }

    /// Cell `index`'s tiles as a monitor showing it lays them out.
    pub fn monitor_cell_tiles(&self, index: usize) -> Option<Vec<crate::bsp::Rect>> {
        let screen = self.screens.list.iter().skip(1).find(|s| s.cell == Some(index))?;
        let view = self.space.output_geometry(&screen.output)?;
        Some(self.ribbon.cell_tiles(index, view.size.w, view.size.h).into_iter().map(|(_, r)| r).collect())
    }

    /// Windows of cells shown on monitors, placed on them: each with its tile and the view it is in.
    pub fn monitor_tiles(&self) -> Vec<(smithay::desktop::Window, crate::bsp::Rect, Rectangle<i32, Logical>)> {
        let mut tiles = Vec::new();
        for screen in self.screens.list.iter().skip(1) {
            let (Some(cell), Some(view)) = (screen.cell, self.space.output_geometry(&screen.output)) else { continue };
            for (window, rect) in self.ribbon.cell_tiles(cell, view.size.w, view.size.h) {
                tiles.push((window.clone(), rect, view));
            }
        }
        tiles
    }

    /// Each display's place in the arrangement and its view in the space.
    fn screen_rects(&self) -> Vec<(Rectangle<i32, Logical>, Rectangle<i32, Logical>)> {
        self.screens
            .list
            .iter()
            .filter_map(|s| {
                let view = self.space.output_geometry(&s.output)?;
                Some((Rectangle::new(s.output.current_location(), view.size), view))
            })
            .collect()
    }

    /// Where a point of the space lies in the arrangement, if a display shows it.
    pub fn global_of(&self, pos: Point<f64, Logical>) -> Option<Point<f64, Logical>> {
        self.screen_rects().into_iter().find(|(_, view)| view.to_f64().contains(pos)).map(|(at, view)| pos - view.loc.to_f64() + at.loc.to_f64())
    }

    /// The point of the space shown at a point of the arrangement, or at the nearest shown one.
    pub fn scene_of(&self, global: Point<f64, Logical>) -> Option<Point<f64, Logical>> {
        let rects = self.screen_rects();
        let global = clamp_to(&rects.iter().map(|(at, _)| *at).collect::<Vec<_>>(), global)?;
        let (at, view) = rects.iter().find(|(at, _)| at.to_f64().contains(global))?;
        Some(global - at.loc.to_f64() + view.loc.to_f64())
    }

    pub fn pointer_global(&self) -> Option<Point<f64, Logical>> {
        let pos = self.seat.get_pointer()?.current_location();
        self.global_of(pos).or_else(|| Some(pos))
    }

    /// The display a point of the space is on.
    pub fn output_at(&self, pos: Point<f64, Logical>) -> Option<Output> {
        self.screens
            .list
            .iter()
            .find(|s| self.space.output_geometry(&s.output).is_some_and(|g| g.to_f64().contains(pos)))
            .map(|s| s.output.clone())
    }

    /// What a display other than the main one shows: the windows of its cell over the plain
    /// backdrop, and the cursor while the pointer is on it.
    pub fn screen_elements<R>(&mut self, renderer: &mut R, output: &Output, scale: f64) -> Vec<ShellElement<R>>
    where
        R: crate::home::Bake,
        R::TextureId: Clone + Send + 'static,
    {
        let Some(view) = self.space.output_geometry(output) else { return Vec::new() };
        let mut elements = self.cursor_elements(renderer, scale, view);
        let s = smithay::utils::Scale::from(scale);
        let windows: Vec<_> = self.space.elements().rev().filter(|w| self.space.element_geometry(w).is_some_and(|g| g.overlaps(view))).cloned().collect();
        for window in windows {
            let Some(loc) = self.space.element_location(&window) else { continue };
            let origin = (loc - window.geometry().loc - view.loc).to_physical_precise_round(s);
            for element in window.render_elements::<WaylandSurfaceRenderElement<R>>(renderer, origin, s, 1.0) {
                elements.push(ShellElement::Window(RescaleRenderElement::from_element(element, origin, 1.0)));
            }
        }
        let Some(screen) = self.screens.list.iter_mut().find(|s| &s.output == output) else { return elements };
        screen.backdrop.update(view.size, BACKDROP);
        elements.push(ShellElement::Solid(SolidColorRenderElement::from_buffer(&screen.backdrop, (0, 0), scale, 1.0, Kind::Unspecified)));
        elements
    }

    /// The elements of whatever display `output` is.
    pub fn output_elements<R>(&mut self, renderer: &mut R, output: &Output, scale: f64) -> Vec<ShellElement<R>>
    where
        R: crate::home::Bake,
        R::TextureId: Clone + Send + 'static,
    {
        if self.is_primary(output) { self.render_elements(renderer, scale) } else { self.screen_elements(renderer, output, scale) }
    }

    pub fn displays_state(&self) -> Vec<subline_ipc::DisplayCell> {
        let focused = self.focused_index();
        self.screens
            .list
            .iter()
            .enumerate()
            .map(|(i, s)| subline_ipc::DisplayCell { output: s.output.name(), cell: s.cell, focused: i == focused })
            .collect()
    }

    pub fn outputs_state(&self) -> subline_ipc::Outputs {
        let pointer = self.pointer_global().unwrap_or_default();
        let pointer_output = self.seat.get_pointer().and_then(|p| self.output_at(p.current_location())).map(|o| o.name());
        subline_ipc::Outputs {
            outputs: self
                .screens
                .list
                .iter()
                .enumerate()
                .filter_map(|(i, s)| {
                    let o = &s.output;
                    let mode = o.current_mode()?;
                    let size = self.space.output_geometry(o)?.size;
                    let at = o.current_location();
                    let props = o.physical_properties();
                    Some(subline_ipc::OutputInfo {
                        name: o.name(),
                        make: props.make,
                        model: props.model,
                        serial: props.serial_number,
                        builtin: s.builtin,
                        primary: i == 0,
                        mode: [mode.size.w, mode.size.h],
                        refresh_mhz: mode.refresh,
                        scale: o.current_scale().fractional_scale(),
                        transform: format!("{:?}", o.current_transform()).to_lowercase(),
                        logical: [at.x, at.y, size.w, size.h],
                    })
                })
                .collect(),
            pointer: [pointer.x, pointer.y],
            pointer_output,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_from_density() {
        assert_eq!(guess_scale(1920, 527), 1.0, "24-inch 1080p");
        assert_eq!(guess_scale(3840, 597), 1.5, "27-inch 4K");
        assert_eq!(guess_scale(3840, 698), 1.25, "32-inch 4K");
        assert_eq!(guess_scale(2560, 0), 1.0, "no size known");
    }

    #[test]
    fn clamps_to_the_nearest_display() {
        let rects = [Rectangle::new((0, 0).into(), (100, 60).into()), Rectangle::new((100, 0).into(), (200, 120).into())];
        let p = |x: f64, y: f64| Point::<f64, Logical>::from((x, y));
        assert_eq!(clamp_to(&rects, p(50.0, 30.0)), Some(p(50.0, 30.0)));
        assert_eq!(clamp_to(&rects, p(50.0, 100.0)), Some(p(50.0, 59.0)), "below the smaller one");
        assert_eq!(clamp_to(&rects, p(150.0, 100.0)), Some(p(150.0, 100.0)), "the taller one goes further down");
        assert_eq!(clamp_to(&rects, p(400.0, -5.0)), Some(p(299.0, 0.0)));
    }
}
