use std::time::Instant;

use smithay::utils::{Logical, Point};
use subline_gesture::{Axis, TouchEvent, VelocityTracker, projected};
use subline_ipc::View;

use crate::{motion::Motion, state::Subline};

/// One finger on the overview or home, which belongs to the shell there (7장).
#[derive(Debug, Clone)]
pub struct ShellTouch {
    slot: u32,
    start: Point<f64, Logical>,
    last: Point<f64, Logical>,
    axis: Option<Axis>,
    base: f64,
    velocity: VelocityTracker,
}

impl Subline {
    pub fn shell_touch(&mut self, t_us: u64, event: TouchEvent) {
        match event {
            TouchEvent::Down { slot, x, y } if self.shell_touch.is_none() => {
                let Some(pos) = self.denormalized(x, y) else { return };
                let window = self.recognizer.config.velocity_window_us;
                self.shell_touch =
                    Some(ShellTouch { slot, start: pos, last: pos, axis: None, base: 0.0, velocity: VelocityTracker::new(window) });
            }
            TouchEvent::Motion { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else { return };
                let Some(mut touch) = self.shell_touch.take().filter(|t| t.slot == slot) else { return };
                touch.last = pos;
                let d = pos - touch.start;
                let home = self.shell.view == View::Home;
                if touch.axis.is_none() && d.x.hypot(d.y) > self.px_per_mm() * self.recognizer.config.move_threshold_mm {
                    let axis = if d.x.abs() >= d.y.abs() { Axis::Horizontal } else { Axis::Vertical };
                    touch.axis = Some(axis);
                    if home {
                        touch.base = self.home_drag_begin();
                    } else {
                        let motion = self.motion_mut(axis);
                        touch.base = motion.value(Instant::now());
                        *motion = Motion::Drag { offset: touch.base };
                    }
                }
                // Home scrolls up and down; sideways it stays put.
                if home {
                    if touch.axis == Some(Axis::Vertical) {
                        touch.velocity.push(t_us, d.y);
                        self.home_drag(touch.base, d.y);
                    }
                } else if let Some(axis) = touch.axis {
                    let along = along(axis, d) / self.camera.zoom(Instant::now());
                    touch.velocity.push(t_us, along);
                    if let Motion::Drag { offset } = self.motion_mut(axis) {
                        *offset = touch.base + along;
                    }
                    self.relayout();
                }
                self.shell_touch = Some(touch);
            }
            TouchEvent::Up { slot } => {
                let Some(touch) = self.shell_touch.take().filter(|t| t.slot == slot) else { return };
                match touch.axis {
                    None => self.shell_tap(touch.last),
                    Some(Axis::Vertical) if self.shell.view == View::Home => self.home_drag_end(touch.velocity.velocity()),
                    Some(_) if self.shell.view == View::Home => {}
                    Some(axis) => self.shell_pan_end(axis, &touch),
                }
            }
            TouchEvent::Cancel => self.shell_touch = None,
            _ => {}
        }
    }

    fn shell_tap(&mut self, pos: Point<f64, Logical>) {
        if self.shell.view == View::Overview
            && let Some(window) = self.window_under_camera(pos)
        {
            self.ribbon.focus_window(&window);
        }
        if self.shell.view == View::Home {
            if let Some(app) = self.home_app_at(pos) {
                self.home_launch(app);
                return;
            }
            if self.home_search_tap(pos) {
                return;
            }
        }
        // A tap beside the apps goes back to work.
        self.set_view(View::Ribbon);
        self.relayout();
    }

    /// A pan can carry over several columns or workspaces: the overview is for going far (7장).
    fn shell_pan_end(&mut self, axis: Axis, touch: &ShellTouch) {
        let config = &self.recognizer.config;
        let (decel, omega, fraction) = (config.projection_decel_s, config.spring_omega, config.commit_fraction);
        let along_now = along(axis, touch.last - touch.start) / self.camera.zoom(Instant::now());
        let velocity = touch.velocity.velocity();
        let mut remaining = projected(along_now, velocity, decel);
        let towards = if remaining < 0.0 { 1 } else { -1 };
        loop {
            let step = match axis {
                Axis::Horizontal => match self.ribbon.neighbor_column_width(towards) {
                    Some(width) => width.pixels(self.extent(axis) as i32) as f64,
                    None => break,
                },
                Axis::Vertical if self.ribbon.has_neighbor_workspace(towards) => self.extent(axis),
                Axis::Vertical => break,
            };
            if remaining.abs() < step * fraction {
                break;
            }
            match axis {
                Axis::Horizontal => self.ribbon.focus_column(towards),
                Axis::Vertical => self.ribbon.focus_workspace(towards),
            };
            remaining -= step * -(towards as f64);
        }
        self.motion_mut(axis).release(velocity, Instant::now(), omega);
        self.relayout();
    }

    fn window_under_camera(&self, pos: Point<f64, Logical>) -> Option<smithay::desktop::Window> {
        let view = self.space.outputs().next().and_then(|o| self.space.output_geometry(o))?;
        let center = view.loc.to_f64() + view.size.to_f64().to_point().downscale(2.0);
        let world = center + (pos - center).downscale(self.camera.zoom(Instant::now()));
        self.window_at(world)
    }

    fn px_per_mm(&self) -> f64 {
        self.extent(Axis::Horizontal) / self.recognizer.config.screen_mm.0
    }
}

fn along(axis: Axis, d: Point<f64, Logical>) -> f64 {
    match axis {
        Axis::Horizontal => d.x,
        Axis::Vertical => d.y,
    }
}
