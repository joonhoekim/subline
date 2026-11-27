//! Fullscreen: a window covers its whole display wherever its cell shows in the cell view, over the
//! top bar, the resting dock's handle and top layer surfaces, under what is pulled over it. The
//! layout is not told; the window's tile stays where it was, and it goes back there.

use smithay::{
    backend::renderer::element::utils::RescaleRenderElement,
    desktop::Window,
    output::Output,
    utils::{Logical, Point, Rectangle, Scale},
};
use subline_ipc::View;

use crate::{
    render::ShellElement,
    state::{Subline, parent_of},
    surfaces::Here,
};

/// On a window while it is in `Subline::fullscreen`, for what sees only the window (the
/// overview's scene).
#[derive(Default)]
struct Full(std::cell::Cell<bool>);

/// Whether `window` is one of the fullscreen windows.
pub fn marked(window: &Window) -> bool {
    window.user_data().get::<Full>().is_some_and(|f| f.0.get())
}

fn mark(window: &Window, on: bool) {
    window.user_data().insert_if_missing(Full::default);
    if let Some(full) = window.user_data().get::<Full>() {
        full.0.set(on);
    }
}

impl Subline {
    pub fn is_fullscreen(&self, window: &Window) -> bool {
        self.fullscreen.contains(window)
    }

    /// `window` is fullscreen no longer, if it was.
    pub fn fullscreen_forget(&mut self, window: &Window) {
        mark(window, false);
        self.fullscreen.retain(|w| w != window);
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
            if self.fullscreen.contains(window) {
                self.window_morph(window);
            }
            self.fullscreen_forget(window);
            self.relayout();
            return;
        }
        let there = output.and_then(|o| self.displays.index(&o));
        let moves = there.is_some_and(|i| {
            self.grid_of_window(window) == Some(self.grid_at_hand())
                && self.output_of(window).and_then(|o| self.displays.index(&o)) != Some(i)
        });
        if !self.fullscreen.contains(window) && !moves {
            self.window_morph(window);
        }
        if !self.fullscreen.contains(window) {
            self.fullscreen.push(window.clone());
            mark(window, true);
        }
        if let Some(i) = there.filter(|_| moves) {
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

    /// Focus going to another tile of its cell (a new window there too) takes a
    /// window out of fullscreen; so does leaving the grids, closed or made a dialog.
    pub fn fullscreen_settle(&mut self) {
        let grids = &self.grids;
        self.fullscreen.retain(|w| {
            let stays = grids.numbers().any(|g| {
                grids
                    .get(g)
                    .cells()
                    .iter()
                    .any(|ws| ws.active_window().and_then(crate::tile::Tile::window) == Some(w))
            });
            if !stays {
                mark(w, false);
            }
            stays
        });
    }

    /// The view at hand went to or from the cell view: fullscreen windows of its grid are laid out
    /// anew, whole or as their tiles.
    pub fn fullscreen_view_changed(&mut self) {
        let cell_view = self.desk().shell.view == View::Cell;
        if self.desk().fullscreen_laid != cell_view
            && self.layout().windows().any(|w| self.fullscreen.contains(w))
        {
            for window in self
                .layout()
                .windows()
                .filter(|w| self.fullscreen.contains(w))
                .cloned()
                .collect::<Vec<_>>()
            {
                self.window_morph(&window);
            }
            self.desk_mut().fullscreen_laid = cell_view;
            self.loop_handle.insert_idle(|state| state.relayout());
        }
    }

    /// What display `i` draws over its shell, front first: the fullscreen windows laid out
    /// there and their dialogs, while it rests in the cell view.
    pub fn fullscreen_in_front(&self, i: usize) -> Vec<Window> {
        let Some(display) = self.displays.list.get(i) else {
            return Vec::new();
        };
        let Some(view) = self.space.output_geometry(&display.output) else {
            return Vec::new();
        };
        let desk = &display.desk;
        let now = self.frame;
        if self.fullscreen.is_empty()
            || desk.shell.view != View::Cell
            || desk.scene.camera.zoom(now) < 0.999
            || desk.scene.camera.presence(now) < 0.999
        {
            return Vec::new();
        }
        let full = |w: &Window| {
            self.fullscreen.contains(w)
                || parent_of(w).is_some_and(|p| {
                    self.fullscreen
                        .iter()
                        .any(|f| f.toplevel().unwrap().wl_surface() == &p)
                })
        };
        self.space
            .elements()
            .rev()
            .filter(|w| full(w))
            .filter(|w| {
                self.space
                    .element_geometry(w)
                    .is_some_and(|g| g.overlaps(view))
            })
            .cloned()
            .collect()
    }

    /// A fullscreen window is over `pos`: above top layer surfaces, the top bar and the lines
    /// between tiles.
    pub fn fullscreen_over(&self, pos: Point<f64, Logical>) -> bool {
        let Some(i) = self.output_at(pos).and_then(|o| self.displays.index(&o)) else {
            return false;
        };
        self.fullscreen_in_front(i).iter().any(|w| {
            self.fullscreen.contains(w)
                && self
                    .space
                    .element_geometry(w)
                    .is_some_and(|g| g.to_f64().contains(pos))
        })
    }

    /// The top bar of display `i` gives way to a fullscreen window over it, until a panel is
    /// pulled out from under it.
    pub fn top_bar_covered(&self, i: usize) -> bool {
        let Some(display) = self.displays.list.get(i) else {
            return false;
        };
        let Some(view) = self.space.output_geometry(&display.output) else {
            return false;
        };
        let top_bar = Rectangle::<i32, Logical>::new(
            view.loc,
            (view.size.w, self.top_bar_reserve().max(1)).into(),
        );
        display.desk.shell.panel.kind.is_none()
            && self.fullscreen_in_front(i).iter().any(|w| {
                self.fullscreen.contains(w)
                    && self
                        .space
                        .element_geometry(w)
                        .is_some_and(|g| g.contains_rect(top_bar))
            })
    }

    /// The fullscreen windows in front, as the cell view draws its windows: faded with a grid
    /// change, moved as they spring and morphing; behind them what closed ones left.
    pub fn fullscreen_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let windows = self.fullscreen_in_front(here.display);
        let popup_window = self.input_popup_window();
        let now = here.frame;
        let view = here.viewport;
        let desk = &self.displays.list[here.display].desk;
        let (lean, alpha) = desk
            .moves
            .fade
            .as_ref()
            .map_or((1.0, 1.0), |f| (f.lean(now), f.progress(now) as f32));
        let center = view.loc.to_f64() + view.size.to_f64().to_point().downscale(2.0);
        let offset = (
            desk.scene.motion.0.value(now).round(),
            desk.scene.motion.1.value(now).round(),
        )
            .into();
        let mut elements = Vec::new();
        for window in windows {
            let Some(geometry) = self.space.element_geometry(&window).map(|g| g.to_f64()) else {
                continue;
            };
            let shift = self.displays.list[here.display]
                .desk
                .tiles
                .shift(crate::state::window_id(&window), now);
            let content = Rectangle::new(
                center + (geometry.loc - center).upscale(lean) + shift,
                geometry.size.upscale(lean),
            );
            if self.window_fades.morphs(&window)
                && let Some(rect) = self.window_fades.morphed(
                    &window,
                    Rectangle::new(
                        content.loc,
                        crate::window_fades::laid_size(&window).upscale(lean),
                    ),
                    now,
                )
            {
                elements.extend(crate::window_fades::morphed_elements(
                    renderer, &window, rect, scale, alpha,
                ));
                continue;
            }
            let origin = (content.loc - window.geometry().loc.to_f64().upscale(lean))
                .to_physical_precise_round(scale);
            if popup_window.as_ref() == Some(&window) {
                elements.extend(self.input_method.popup_elements(
                    renderer,
                    origin,
                    Scale::from(scale),
                    lean,
                    alpha,
                ));
            }
            for element in crate::render::surface_elements(
                renderer,
                &window,
                origin,
                Scale::from(scale),
                alpha,
            ) {
                elements.push(ShellElement::Window(RescaleRenderElement::from_element(
                    element, origin, lean,
                )));
            }
        }
        let grow = self.settings.number("gesture.window_grow");
        elements.extend(self.window_fades.ghost_elements(
            renderer,
            &here.output,
            true,
            now,
            scale,
            alpha,
            offset,
            grow,
        ));
        elements
    }
}
