//! Fullscreen: a window covers its whole display wherever its cell shows in the ribbon, over the
//! strip, the resting dock's handle and top layer surfaces, under what is pulled over it. The
//! layout is not told; the window's tile stays where it was, and it goes back there.

use smithay::{
    backend::renderer::element::{AsRenderElements, surface::WaylandSurfaceRenderElement, utils::RescaleRenderElement},
    desktop::Window,
    output::Output,
    utils::{Logical, Point, Rectangle, Scale},
};
use subline_ipc::View;

use crate::{render::ShellElement, state::{Subline, parent_of}, surfaces::Here};

impl Subline {
    pub fn is_fullscreen(&self, window: &Window) -> bool {
        self.fullscreen.contains(window)
    }

    /// A window going fullscreen takes its cell's focus; with `output`, a window of the grid at
    /// hand goes to that display's grid first. A dialog stays over its parent.
    pub fn set_fullscreen(&mut self, window: &Window, on: bool, output: Option<Output>) {
        if parent_of(window).is_some() || self.grid_of_window(window).is_none() {
            let toplevel = window.toplevel().unwrap();
            if toplevel.is_initial_configure_sent() {
                toplevel.send_configure();
            }
            return;
        }
        tracing::debug!(on, "fullscreen");
        if !on {
            self.fullscreen.retain(|w| w != window);
            self.relayout();
            return;
        }
        if !self.fullscreen.contains(window) {
            self.fullscreen.push(window.clone());
        }
        let there = output.and_then(|o| self.displays.index(&o));
        if let Some(i) = there
            && self.grid_of_window(window) == Some(self.grid_at_hand())
            && self.output_of(window).and_then(|o| self.displays.index(&o)) != Some(i)
        {
            self.move_window_to_grid(window, self.grid_of_display(i));
        }
        if let Some(grid) = self.grid_of_window(window) {
            self.grids.get_mut(grid).focus_window(window);
        }
        self.relayout();
    }

    pub fn toggle_fullscreen(&mut self) {
        if let Some(window) = self.layout().active_window().cloned() {
            let on = !self.is_fullscreen(&window);
            self.set_fullscreen(&window, on, None);
        }
    }

    /// Focus going to another tile or column of its cell (a new window there too) takes a
    /// window out of fullscreen; so does leaving the grids, closed or made a dialog.
    pub fn fullscreen_settle(&mut self) {
        let grids = &self.grids;
        self.fullscreen.retain(|w| {
            grids.numbers().any(|g| grids.get(g).workspaces().iter().any(|ws| ws.columns().get(ws.active_column()).is_some_and(|c| &c.window == w)))
        });
    }

    /// The view at hand went to or from the ribbon: fullscreen windows of its grid are laid out
    /// anew, whole or as their tiles.
    pub fn fullscreen_view_changed(&mut self) {
        let ribbon = self.desk().shell.view == View::Ribbon;
        if self.desk().fullscreen_laid != ribbon && self.layout().windows().any(|w| self.fullscreen.contains(w)) {
            self.desk_mut().fullscreen_laid = ribbon;
            self.loop_handle.insert_idle(|state| state.relayout());
        }
    }

    /// What display `i` draws over its shell, front first: the fullscreen windows laid out
    /// there and their dialogs, while it rests in the ribbon.
    pub fn fullscreen_in_front(&self, i: usize) -> Vec<Window> {
        let Some(display) = self.displays.list.get(i) else { return Vec::new() };
        let Some(view) = self.space.output_geometry(&display.output) else { return Vec::new() };
        let desk = &display.desk;
        let now = self.frame;
        if self.fullscreen.is_empty() || desk.shell.view != View::Ribbon || desk.camera.zoom(now) < 0.999 || desk.camera.presence(now) < 0.999 {
            return Vec::new();
        }
        let full = |w: &Window| self.fullscreen.contains(w) || parent_of(w).is_some_and(|p| self.fullscreen.iter().any(|f| f.toplevel().unwrap().wl_surface() == &p));
        self.space
            .elements()
            .rev()
            .filter(|w| full(w))
            .filter(|w| self.space.element_geometry(w).is_some_and(|g| g.overlaps(view)))
            .cloned()
            .collect()
    }

    /// A fullscreen window is over `pos`: above top layer surfaces, the strip and the lines
    /// between tiles.
    pub fn fullscreen_over(&self, pos: Point<f64, Logical>) -> bool {
        let Some(i) = self.output_at(pos).and_then(|o| self.displays.index(&o)) else { return false };
        self.fullscreen_in_front(i).iter().any(|w| self.fullscreen.contains(w) && self.space.element_geometry(w).is_some_and(|g| g.to_f64().contains(pos)))
    }

    /// The strip of display `i` gives way to a fullscreen window over it, until a panel is
    /// pulled out from under it.
    pub fn strip_covered(&self, i: usize) -> bool {
        let Some(display) = self.displays.list.get(i) else { return false };
        let Some(view) = self.space.output_geometry(&display.output) else { return false };
        let strip = Rectangle::<i32, Logical>::new(view.loc, (view.size.w, self.strip_reserve().max(1)).into());
        display.desk.shell.panel.kind.is_none()
            && self.fullscreen_in_front(i).iter().any(|w| self.fullscreen.contains(w) && self.space.element_geometry(w).is_some_and(|g| g.contains_rect(strip)))
    }

    pub fn fullscreen_elements<R>(&mut self, here: &Here, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
        R::TextureId: Clone + Send + 'static,
    {
        let windows = self.fullscreen_in_front(here.display);
        let popup_window = self.input_popup_window();
        let scale = Scale::from(scale);
        let mut elements = Vec::new();
        for window in windows {
            let Some(at) = self.space.element_location(&window) else { continue };
            let origin = (at - window.geometry().loc).to_physical_precise_round(scale);
            if popup_window.as_ref() == Some(&window) {
                elements.extend(self.input_method.popup_elements(renderer, origin, scale, 1.0, 1.0));
            }
            for element in window.render_elements::<WaylandSurfaceRenderElement<R>>(renderer, origin, scale, 1.0) {
                elements.push(ShellElement::Window(RescaleRenderElement::from_element(element, origin, 1.0)));
            }
        }
        elements
    }
}
