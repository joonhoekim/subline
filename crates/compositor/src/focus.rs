//! The focused window marked when more than one window is on screen: a thin line just inside
//! its tile, and the other windows dimmed. Both follow focus with springs.

use std::time::Instant;

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            ImportAll, ImportMem, Renderer,
            element::{Id, Kind, memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement}, solid::SolidColorRenderElement},
            utils::CommitCounter,
        },
    },
    desktop::Window,
    utils::{Logical, Physical, Rectangle, Size, Transform},
};
use subline_ipc::View;

use crate::{
    motion::{Motion, SETTLED_PX, Slide},
    render::ShellElement,
    state::Subline,
};

/// The line's width and the curve of its inner corners, logical px.
pub const BORDER: f64 = 3.0;
const INNER_RADIUS: f64 = 10.0;
const SHADE: f64 = 0.001;

/// A solid piece whose colour (alpha included) counts as a change for damage tracking.
struct Piece {
    id: Id,
    commit: CommitCounter,
    color: [f32; 4],
}

impl Default for Piece {
    fn default() -> Self {
        Self { id: Id::new(), commit: CommitCounter::default(), color: [0.0; 4] }
    }
}

impl Piece {
    fn element(&mut self, geometry: Rectangle<i32, Physical>, color: [f32; 4]) -> SolidColorRenderElement {
        if color != self.color {
            self.color = color;
            self.commit.increment();
        }
        SolidColorRenderElement::new(self.id.clone(), geometry, self.commit, color, Kind::Unspecified)
    }
}

#[derive(Default)]
pub struct Highlight {
    /// How much of the highlight is drawn, 0 to 1.
    shown: Slide,
    /// The window the line is around.
    focus: Option<Window>,
    /// The line's offset from its window's rect while it moves over: x, y, w, h (logical px of the layout).
    rect: [Motion; 4],
    edges: [Piece; 4],
    /// How dimmed each window is, 0 to 1 (times the strength).
    dims: Vec<(Window, Slide, Piece)>,
    /// Corner pieces for (colour, physical side, physical width): top-left, top-right, bottom-left, bottom-right.
    corners: Option<(([u8; 3], i32, i32), [MemoryRenderBuffer; 4])>,
    /// The accent last told to GTK apps; telling waits for the session (never the greeter).
    pub told: Option<&'static str>,
    pub tell: bool,
}

impl Subline {
    fn highlight_wanted(&self) -> bool {
        let s = &self.settings;
        s.flag("focus.highlight") && (s.flag("focus.border") || s.flag("focus.dim"))
    }

    /// Called with each layout: `visible` is how many windows the view shows once at rest.
    pub fn highlight_update(&mut self, visible: usize) {
        let now = Instant::now();
        let omega = self.recognizer.config.spring_omega;
        let many = match self.shell.view {
            View::Overview => self.ribbon.windows().nth(1).is_some(),
            _ => visible >= 2,
        };
        let shown = if self.highlight_wanted() && many { 1.0 } else { 0.0 };
        let h = &mut self.highlight;
        if h.shown.target != shown {
            h.shown.go(shown, 0.0, now, omega);
        }

        let focus = self.ribbon.active_window().cloned();
        if focus != h.focus {
            let geometry = |w: &Option<Window>| w.as_ref().and_then(|w| self.space.element_geometry(w)).map(|g| g.to_f64());
            match (geometry(&h.focus), geometry(&focus)) {
                (Some(old), Some(new)) => {
                    let delta = [old.loc.x - new.loc.x, old.loc.y - new.loc.y, old.size.w - new.size.w, old.size.h - new.size.h];
                    for (m, d) in h.rect.iter_mut().zip(delta) {
                        m.shift(d, now, omega);
                    }
                }
                _ => h.rect = Default::default(),
            }
            h.focus = focus.clone();
        }

        let windows: Vec<Window> = self.ribbon.windows().cloned().collect();
        h.dims.retain(|(w, ..)| windows.contains(w));
        for window in windows {
            let target = if Some(&window) == focus.as_ref() { 0.0 } else { 1.0 };
            match h.dims.iter_mut().find(|(w, ..)| *w == window) {
                Some((_, slide, _)) if slide.target != target => slide.go(target, 0.0, now, omega),
                Some(_) => {}
                None => h.dims.push((window, Slide::at(target), Piece::default())),
            }
        }
    }

    pub fn highlight_tick(&mut self, now: Instant) {
        let h = &mut self.highlight;
        h.shown.settled(now, SHADE);
        for m in &mut h.rect {
            m.tick(now, SETTLED_PX);
        }
        for (_, slide, _) in &mut h.dims {
            slide.settled(now, SHADE);
        }
    }

    pub fn highlight_animating(&self) -> bool {
        let h = &self.highlight;
        h.shown.motion.is_moving() || h.rect.iter().any(Motion::is_moving) || h.dims.iter().any(|(_, s, _)| s.motion.is_moving())
    }

    /// What goes over `window`, whose content the camera shows at `rect`: the line if it has
    /// focus (to go over every window, as it slides over others), and its dimming. `alpha` is
    /// the window's own fade.
    pub fn highlight_elements<R>(&mut self, renderer: &mut R, window: &Window, rect: Rectangle<f64, Logical>, zoom: f64, alpha: f32, scale: f64) -> (Vec<ShellElement<R>>, Option<ShellElement<R>>)
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let now = self.frame;
        let shown = self.highlight.shown.value(now).clamp(0.0, 1.0) as f32 * alpha;
        if shown < 0.002 {
            return (Vec::new(), None);
        }
        let (mut line, mut dim) = (Vec::new(), None);
        let border = self.settings.flag("focus.border");
        if border && self.highlight.focus.as_ref() == Some(window) {
            let [x, y, w, h] = self.highlight.rect.map(|m| m.value(now) * zoom);
            let at = Rectangle::new(rect.loc + smithay::utils::Point::from((x, y)), (rect.size.w + w, rect.size.h + h).into());
            line = self.border_elements(renderer, at, shown, scale);
        }
        if self.settings.flag("focus.dim") {
            // Dimming is for working beside other windows; the overview shows every window alike.
            let overview = self.overview_zoom();
            let near = ((zoom - overview) / (1.0 - overview).max(0.01)).clamp(0.0, 1.0);
            let strength = self.settings.number("focus.dim_strength");
            if let Some((_, slide, piece)) = self.highlight.dims.iter_mut().find(|(w, ..)| w == window) {
                let a = (slide.value(now).clamp(0.0, 1.0) * strength * near) as f32 * shown;
                if a > 0.002 {
                    let geometry = rect.to_physical_precise_round(scale);
                    dim = Some(ShellElement::Solid(piece.element(geometry, [0.0, 0.0, 0.0, a])));
                }
            }
        }
        (line, dim)
    }

    fn border_elements<R>(&mut self, renderer: &mut R, rect: Rectangle<f64, Logical>, alpha: f32, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let color = self.settings.focus_border_color();
        let r = rect.to_physical_precise_round::<_, i32>(scale);
        let (x0, y0, x1, y1) = (r.loc.x, r.loc.y, r.loc.x + r.size.w, r.loc.y + r.size.h);
        let width = ((BORDER * scale).round() as i32).max(1);
        let side = (((BORDER + INNER_RADIUS) * scale).round() as i32).min(r.size.w / 2).min(r.size.h / 2);
        if side < width {
            return Vec::new();
        }
        let h = &mut self.highlight;
        let key = (color, side, width);
        if h.corners.as_ref().is_none_or(|(k, _)| *k != key) {
            h.corners = Some((key, corners(color, side, width)));
        }
        let rgba = color.map(|c| c as f32 / 255.0);
        let solid = [rgba[0] * alpha, rgba[1] * alpha, rgba[2] * alpha, alpha];
        let mut elements = Vec::new();
        let edges = [
            Rectangle::new((x0 + side, y0).into(), (x1 - x0 - 2 * side, width).into()),
            Rectangle::new((x0 + side, y1 - width).into(), (x1 - x0 - 2 * side, width).into()),
            Rectangle::new((x0, y0 + side).into(), (width, y1 - y0 - 2 * side).into()),
            Rectangle::new((x1 - width, y0 + side).into(), (width, y1 - y0 - 2 * side).into()),
        ];
        for (piece, edge) in h.edges.iter_mut().zip(edges) {
            if edge.size.w > 0 && edge.size.h > 0 {
                elements.push(ShellElement::Solid(piece.element(edge, solid)));
            }
        }
        let size: Size<i32, Logical> = Size::from(((side as f64 / scale).round() as i32, (side as f64 / scale).round() as i32));
        let src = Rectangle::from_size((side as f64, side as f64).into());
        let at = [(x0, y0), (x1 - side, y0), (x0, y1 - side), (x1 - side, y1 - side)];
        for (buffer, (x, y)) in h.corners.as_ref().unwrap().1.iter().zip(at) {
            let loc = smithay::utils::Point::<f64, Physical>::from((x as f64, y as f64));
            if let Ok(e) = MemoryRenderBufferRenderElement::from_buffer(renderer, loc, buffer, Some(alpha), Some(src), Some(size), Kind::Unspecified) {
                elements.push(ShellElement::Memory(e));
            }
        }
        elements
    }

    /// Tells GTK apps subline's accent, by its nearest named colour, when it changed.
    pub fn accent_tell(&mut self) {
        if !self.highlight.tell || !self.settings.flag("appearance.sync_apps") {
            return;
        }
        let name = self.settings.accent_name();
        if self.highlight.told == Some(name) {
            return;
        }
        self.highlight.told = Some(name);
        std::thread::spawn(move || {
            let program = std::env::var_os("SUBLINE_GSETTINGS").unwrap_or_else(|| "gsettings".into());
            let run = |args: &[&str]| std::process::Command::new(&program).args(args).stderr(std::process::Stdio::null()).output();
            let key = ["org.gnome.desktop.interface", "accent-color"];
            let current = match run(&["get", key[0], key[1]]) {
                Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).trim().trim_matches('\'').to_owned(),
                other => {
                    tracing::debug!(?other, "accent: no accent-color to set");
                    return;
                }
            };
            if current != name {
                match run(&["set", key[0], key[1], name]) {
                    Ok(out) if out.status.success() => tracing::info!(name, "accent told to apps"),
                    other => tracing::debug!(?other, "accent: not set"),
                }
            }
        });
    }
}

/// The four corners of the line, `side` physical px square, `width` thick, the inside curved.
fn corners(color: [u8; 3], side: i32, width: i32) -> [MemoryRenderBuffer; 4] {
    let n = side as usize;
    let radius = (side - width) as f64;
    let mut top_left = vec![0.0f64; n * n];
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = (side as f64 - (x as f64 + 0.5), side as f64 - (y as f64 + 0.5));
            top_left[y * n + x] = (dx.hypot(dy) - radius + 0.5).clamp(0.0, 1.0);
        }
    }
    let make = |flip_x: bool, flip_y: bool| {
        let mut pixels = vec![0u8; n * n * 4];
        for y in 0..n {
            for x in 0..n {
                let (sx, sy) = (if flip_x { n - 1 - x } else { x }, if flip_y { n - 1 - y } else { y });
                let coverage = top_left[sy * n + sx];
                let [r, g, b] = color.map(|c| (c as f64 * coverage).round() as u8);
                let i = (y * n + x) * 4;
                pixels[i..i + 4].copy_from_slice(&[b, g, r, (255.0 * coverage).round() as u8]);
            }
        }
        MemoryRenderBuffer::from_slice(&pixels, Fourcc::Argb8888, (side, side), 1, Transform::Normal, None)
    };
    [make(false, false), make(true, false), make(false, true), make(true, true)]
}
