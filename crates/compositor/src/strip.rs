use std::{
    fs,
    time::{Duration, Instant},
};

use smithay::{
    backend::renderer::{
        ImportAll, ImportMem, Renderer,
        element::{
            Kind,
            memory::MemoryRenderBufferRenderElement,
            solid::{SolidColorBuffer, SolidColorRenderElement},
        },
    },
    utils::{Logical, Point, Rectangle, Size},
};

use crate::{
    render::ShellElement,
    state::Subline,
    text::{Label, Text},
};

/// Height of the strip, which reserves this much at the top while shown (5장).
pub const STRIP_H: i32 = 32;
const PAD: i32 = 16;
const FONT: f32 = 15.0;
const WHITE: [u8; 4] = [235, 235, 235, 255];
const DIM: [u8; 4] = [170, 170, 170, 255];
const STRIP_BG: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
// Premultiplied alpha.
const PANEL_BG: [f32; 4] = [0.13, 0.14, 0.16, 0.97];
const TOGGLE_BG: [f32; 4] = [0.24, 0.25, 0.28, 1.0];
const TOGGLES: [&str; 4] = ["Wi-Fi", "밝기", "회전 잠금", "키보드"];
const TOGGLE: (i32, i32) = (112, 64);

#[derive(Default)]
pub struct Strip {
    text: Text,
    clock: Option<Label>,
    status: Option<Label>,
    toggles: [Option<Label>; 4],
    notifications: Option<Label>,
    solids: Vec<SolidColorBuffer>,
    battery: Option<u8>,
    wifi: bool,
    read_at: Option<Instant>,
}

impl Strip {
    /// The shell's one text rasterizer (font loading is not cheap), shared with the OSK.
    pub fn text_mut(&mut self) -> &mut Text {
        &mut self.text
    }

    fn refresh(&mut self) {
        if self.read_at.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
            return;
        }
        self.read_at = Some(Instant::now());
        self.battery = fs::read_dir("/sys/class/power_supply").ok().and_then(|dir| {
            dir.filter_map(Result::ok)
                .filter(|e| fs::read_to_string(e.path().join("type")).is_ok_and(|t| t.trim() == "Battery"))
                .find_map(|e| fs::read_to_string(e.path().join("capacity")).ok()?.trim().parse().ok())
        });
        self.wifi = fs::read_dir("/sys/class/net").ok().is_some_and(|dir| {
            dir.filter_map(Result::ok).any(|e| {
                e.file_name().to_string_lossy().starts_with("wl")
                    && fs::read_to_string(e.path().join("operstate")).is_ok_and(|s| s.trim() == "up")
            })
        })
    }
}

fn clock() -> String {
    // Safety: localtime_r only writes the tm we pass it.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm = std::mem::zeroed::<libc::tm>();
        libc::localtime_r(&now, &mut tm);
        format!("{:02}:{:02}", tm.tm_hour, tm.tm_min)
    }
}

impl Subline {
    /// Space reserved at the top for the strip.
    // TODO(P6): the hidden setting, where nothing is reserved and a top-edge pull peeks the strip.
    pub fn strip_reserve(&self) -> i32 {
        STRIP_H
    }

    pub fn control_center_rect(&self) -> Option<Rectangle<i32, Logical>> {
        if !self.shell.control_center {
            return None;
        }
        let view = self.space.outputs().next().and_then(|o| self.space.output_geometry(o))?;
        let w = (4 * TOGGLE.0 + 5 * PAD).min(view.size.w - 2 * PAD);
        let h = TOGGLE.1 + 3 * PAD + 2 * STRIP_H;
        Some(Rectangle::new((view.loc.x + (view.size.w - w) / 2, view.loc.y + STRIP_H + PAD / 2).into(), (w, h).into()))
    }

    /// While control center is open one finger belongs to it; a touch outside closes it.
    pub fn control_center_touch(&mut self, event: subline_gesture::TouchEvent) {
        let subline_gesture::TouchEvent::Down { x, y, .. } = event else { return };
        let Some(pos) = self.denormalized(x, y) else { return };
        let Some(panel) = self.control_center_rect().filter(|r| r.to_f64().contains(pos)) else {
            self.shell.control_center = false;
            return;
        };
        // The keyboard tile calls up the OSK by hand (8장, for a physical keyboard session).
        if control_center_tiles(panel).get(3).is_some_and(|t| t.to_f64().contains(pos)) {
            self.shell.control_center = false;
            self.osk_toggle_manual();
        }
        // TODO(P5): the other toggles act on Wi-Fi, brightness and rotation lock.
    }

    pub fn strip_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let Some(view) = self.space.outputs().next().and_then(|o| self.space.output_geometry(o)) else {
            return Vec::new();
        };
        let cc = self.control_center_rect();
        let strip = &mut self.strip;
        strip.refresh();
        let status = format!(
            "{}{}",
            if strip.wifi { "Wi-Fi   " } else { "" },
            strip.battery.map(|b| format!("{b}%")).unwrap_or_default()
        );
        strip.text.label(&mut strip.clock, &clock(), FONT, WHITE, scale);
        strip.text.label(&mut strip.status, &status, FONT, WHITE, scale);

        let mut labels: Vec<(&Label, Point<i32, Logical>)> = Vec::new();
        let mut solids: Vec<(Rectangle<i32, Logical>, [f32; 4])> = Vec::new();
        let center_y = |h: i32| view.loc.y + (STRIP_H - h) / 2;
        let clock_label = strip.clock.as_ref().unwrap();
        labels.push((clock_label, (view.loc.x + PAD, center_y(clock_label.size.h)).into()));
        let status_label = strip.status.as_ref().unwrap();
        labels.push((status_label, (view.loc.x + view.size.w - PAD - status_label.size.w, center_y(status_label.size.h)).into()));

        if let Some(panel) = cc {
            for (slot, name) in strip.toggles.iter_mut().zip(TOGGLES) {
                strip.text.label(slot, name, FONT, WHITE, scale);
            }
            strip.text.label(&mut strip.notifications, "알림 없음", FONT, DIM, scale);
            let gap = (panel.size.w - 4 * TOGGLE.0) / 5;
            for (slot, tile) in strip.toggles.iter().zip(control_center_tiles(panel)) {
                let label = slot.as_ref().unwrap();
                labels.push((label, (tile.loc.x + (tile.size.w - label.size.w) / 2, tile.loc.y + (tile.size.h - label.size.h) / 2).into()));
                solids.push((tile, TOGGLE_BG));
            }
            let notes = strip.notifications.as_ref().unwrap();
            labels.push((notes, (panel.loc.x + gap, panel.loc.y + 2 * PAD + TOGGLE.1 + (STRIP_H - notes.size.h) / 2).into()));
            solids.push((panel, PANEL_BG));
        }
        solids.push((Rectangle::new(view.loc, (view.size.w, STRIP_H).into()), STRIP_BG));

        let mut elements = Vec::new();
        for (label, loc) in labels {
            let loc = loc.to_f64().to_physical(scale);
            if let Ok(e) =
                MemoryRenderBufferRenderElement::from_buffer(renderer, loc, &label.buffer, None, None, Some(label.size), Kind::Unspecified)
            {
                elements.push(ShellElement::Memory(e));
            }
        }
        strip.solids.resize_with(solids.len(), || SolidColorBuffer::new((1, 1), [0.0; 4]));
        for ((rect, color), buffer) in solids.into_iter().zip(strip.solids.iter_mut()) {
            buffer.update(rect.size, color);
            elements.push(ShellElement::Solid(SolidColorRenderElement::from_buffer(
                buffer,
                rect.loc.to_physical_precise_round(scale),
                scale,
                1.0,
                Kind::Unspecified,
            )));
        }
        elements
    }
}

fn control_center_tiles(panel: Rectangle<i32, Logical>) -> Vec<Rectangle<i32, Logical>> {
    let gap = (panel.size.w - 4 * TOGGLE.0) / 5;
    (0..4)
        .map(|i| Rectangle::new((panel.loc.x + gap + i * (TOGGLE.0 + gap), panel.loc.y + PAD).into(), Size::from(TOGGLE)))
        .collect()
}
