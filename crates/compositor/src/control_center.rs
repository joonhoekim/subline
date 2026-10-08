//! The control center: GNOME's quick settings in shape, dropping from the top right. A
//! header (battery, screenshot, settings, power), the toggles, brightness and volume, and the
//! player when one is playing; the power button turns the body into the power menu.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer},
    reexports::calloop::timer::{TimeoutAction, Timer},
    utils::{Logical, Point, Rectangle, Size},
};

use crate::{
    render::ShellElement,
    shell::PanelKind,
    state::Subline,
    system::{System, SystemCommand, SystemLink, duration_words},
    text::Block,
};

const W: i32 = 380;
pub const MARGIN: i32 = 8;
const PAD: i32 = 16;
const FONT: f32 = 15.0;
const SMALL: f32 = 12.0;
const HEADER_H: i32 = 40;
const BUTTON: i32 = 40;
const BUTTON_ICON: i32 = 20;
const GAP: i32 = 10;
const PILL_H: i32 = 56;
const SLIDER_H: i32 = 44;
const SLIDER_LABEL: i32 = 56;
const KNOB_D: i32 = 22;
const TRACK_H: i32 = 6;
const MEDIA_H: i32 = 64;
const MEDIA_BUTTON: i32 = 40;
const POWER_H: i32 = 52;

const WHITE: [u8; 4] = [235, 235, 235, 255];
const DIM: [u8; 4] = [170, 170, 170, 255];
const PILL_OFF: [u8; 4] = [56, 59, 66, 255];
const PILL_ON: [u8; 4] = [53, 132, 228, 255];
/// The small line under a toggle's name, readable on the blue of a toggle that is on.
const DETAIL_ON: [u8; 4] = [222, 234, 250, 255];
const PILL_NONE: [u8; 4] = [44, 47, 53, 255];
const TRACK: [u8; 4] = [70, 72, 78, 255];
const KNOB: [u8; 4] = [235, 235, 235, 255];
const CARD: [u8; 4] = [46, 49, 56, 255];
const DANGER: [u8; 4] = [120, 40, 34, 255];
/// What a held power item fills with, toward acting.
const HOLD_FILL: [u8; 4] = [53, 132, 228, 255];
const HOLD_DANGER: [u8; 4] = [214, 64, 50, 255];
/// The power menu's items act after a press this long, not on a tap.
const LONG_PRESS: Duration = Duration::from_millis(500);

const TOGGLES: [&str; 6] = ["Wi-Fi", "블루투스", "회전 잠금", "키보드", "방해 금지", "절전"];
const SLIDERS: [&str; 2] = ["밝기", "음량"];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hit {
    Screenshot,
    Settings,
    Power,
    Toggle(usize),
    Slider(usize),
    Media(&'static str),
    Logout,
    Reboot,
    PowerOff,
    Cancel,
}

#[derive(Default)]
pub struct ControlCenter {
    pub system: System,
    link: Option<SystemLink>,
    power_menu: bool,
    /// A slider held by the finger, and where.
    slider: Option<(usize, f64)>,
    /// A power item held since then.
    hold: Option<(Hit, Instant)>,
    /// A screenshot waits for the panel to be out of the picture.
    screenshot: bool,
}

struct Layout {
    size: Size<i32, Logical>,
    header: Point<i32, Logical>,
    hits: Vec<(Rectangle<i32, Logical>, Hit)>,
    /// Label anchor and track per slider.
    sliders: Vec<(Point<i32, Logical>, Rectangle<i32, Logical>)>,
    media: Option<Rectangle<i32, Logical>>,
}

/// Where screenshots go: the pictures directory's Screenshots, as GNOME keeps them.
fn screenshot_path() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let pictures = std::process::Command::new("xdg-user-dir")
        .arg("PICTURES")
        .output()
        .ok()
        .map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()))
        .filter(|p| p.is_absolute() && *p != home)
        .unwrap_or_else(|| home.join("Pictures"));
    // Safety: localtime_r only writes the tm we pass it.
    let stamp = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm = std::mem::zeroed::<libc::tm>();
        libc::localtime_r(&now, &mut tm);
        format!("{}-{:02}-{:02} {:02}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
    };
    pictures.join("Screenshots").join(format!("Screenshot from {stamp}.png"))
}

impl Subline {
    pub fn cc_start(&mut self) {
        self.cc.link = Some(crate::system::start(&self.loop_handle));
    }

    pub fn system_update(&mut self, system: System) {
        if self.cc.system != system {
            self.cc.system = system;
            self.request_redraw();
        }
    }

    /// A screenshot of the screen once no panel is in the way.
    pub fn screenshot_soon(&mut self) {
        self.cc.screenshot = true;
        self.request_redraw();
    }

    pub fn cc_command(&self, command: SystemCommand) {
        self.system(command);
    }

    fn system(&self, command: SystemCommand) {
        if let Some(link) = &self.cc.link {
            link.send(command);
        }
    }

    /// Per frame: keep values fresh while out; a screenshot once the panel is gone.
    pub fn cc_tick(&mut self) {
        let shown = self.shell.panel.shown(PanelKind::ControlCenter);
        if let Some(link) = &self.cc.link {
            link.set_open(shown);
        }
        if !shown {
            self.cc.power_menu = false;
            self.cc.slider = None;
        }
        if self.cc.screenshot && self.shell.panel.kind.is_none() {
            self.cc.screenshot = false;
            let path = screenshot_path();
            if self.rotation.can_animate {
                // On the device windows are GPU buffers: the backend reads the next frame back.
                self.screenshot_request = Some(path);
            } else {
                let result = self.screenshot_to(&path);
                self.screenshot_done(path, result);
            }
            self.request_redraw();
        }
    }

    fn screenshot_to(&mut self, path: &std::path::Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        self.screenshot(path)
    }

    pub fn screenshot_done(&mut self, path: PathBuf, result: Result<(), String>) {
        match result {
            Ok(()) => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.notes_post("스크린샷", "스크린샷을 저장했어요", &name, Some(path.to_string_lossy().into_owned()));
            }
            Err(err) => {
                tracing::warn!(%err, "screenshot");
                self.notes_post("스크린샷", "스크린샷을 저장하지 못했어요", &err, None);
            }
        }
    }

    fn cc_battery_text(&self) -> String {
        match &self.cc.system.battery {
            Some(b) if b.full => format!("{:.0}% · 충전 완료", b.percent),
            Some(b) if b.charging && b.seconds > 0 => format!("{:.0}% · 충전 중 · {} 후 완료", b.percent, duration_words(b.seconds)),
            Some(b) if b.charging => format!("{:.0}% · 충전 중", b.percent),
            Some(b) if b.seconds > 0 => format!("{:.0}% · {} 남음", b.percent, duration_words(b.seconds)),
            Some(b) => format!("{:.0}%", b.percent),
            None => self.strip_battery().map(|b| format!("배터리 {b}%")).unwrap_or_default(),
        }
    }

    fn cc_toggles(&self) -> [(Option<bool>, String); 6] {
        let s = &self.cc.system;
        let word = |on: Option<bool>| match on {
            Some(true) => "켜짐".to_owned(),
            Some(false) => "꺼짐".to_owned(),
            None => "없음".to_owned(),
        };
        let wifi = match (s.wifi, &s.network) {
            (Some(true), Some(name)) => name.clone(),
            (on, _) => word(on),
        };
        [
            (s.wifi, wifi),
            (s.bluetooth, word(s.bluetooth)),
            (Some(self.rotation.lock), word(Some(self.rotation.lock))),
            (Some(self.osk.is_up()), word(Some(self.osk.is_up()))),
            (Some(self.notes.quiet), word(Some(self.notes.quiet))),
            (s.power_saver, word(s.power_saver)),
        ]
    }

    fn cc_layout(&self, loc: Point<i32, Logical>, width: i32) -> Layout {
        let (x, inner) = (loc.x + PAD, width - 2 * PAD);
        let mut hits = Vec::new();
        let mut y = loc.y + PAD;
        let header = Point::from((x, y + HEADER_H / 2));
        for (i, hit) in [Hit::Power, Hit::Settings, Hit::Screenshot].into_iter().enumerate() {
            let bx = loc.x + width - PAD - BUTTON - i as i32 * (BUTTON + GAP);
            hits.push((Rectangle::new((bx, y).into(), (BUTTON, BUTTON).into()), hit));
        }
        y += HEADER_H + GAP;
        let mut sliders = Vec::new();
        let mut media = None;
        if self.cc.power_menu {
            for hit in [Hit::Logout, Hit::Reboot, Hit::PowerOff, Hit::Cancel] {
                hits.push((Rectangle::new((x, y).into(), (inner, POWER_H).into()), hit));
                y += POWER_H + GAP;
            }
        } else {
            let pill_w = (inner - GAP) / 2;
            for i in 0..TOGGLES.len() as i32 {
                let rect = Rectangle::new((x + (i % 2) * (pill_w + GAP), y + (i / 2) * (PILL_H + GAP)).into(), (pill_w, PILL_H).into());
                hits.push((rect, Hit::Toggle(i as usize)));
            }
            y += 3 * (PILL_H + GAP);
            for i in 0..SLIDERS.len() {
                let row = Rectangle::new((x, y).into(), (inner, SLIDER_H).into());
                let track = Rectangle::new((x + SLIDER_LABEL, y + (SLIDER_H - TRACK_H) / 2).into(), (inner - SLIDER_LABEL - KNOB_D / 2, TRACK_H).into());
                sliders.push((Point::from((x, y + SLIDER_H / 2)), track));
                hits.push((row, Hit::Slider(i)));
                y += SLIDER_H;
            }
            if self.cc.system.media.is_some() {
                y += GAP;
                let card = Rectangle::new((x, y).into(), (inner, MEDIA_H).into());
                let mut bx = x + inner - GAP - MEDIA_BUTTON;
                for method in ["Next", "PlayPause", "Previous"] {
                    hits.push((Rectangle::new((bx, y + (MEDIA_H - MEDIA_BUTTON) / 2).into(), (MEDIA_BUTTON, MEDIA_BUTTON).into()), Hit::Media(method)));
                    bx -= MEDIA_BUTTON + 4;
                }
                media = Some(card);
                y += MEDIA_H + GAP;
            }
        }
        Layout { size: (width, y - loc.y + PAD - GAP).into(), header, hits, sliders, media }
    }

    fn cc_width(&self) -> i32 {
        self.view().map_or(W, |v| W.min(v.size.w - 2 * MARGIN))
    }

    pub fn cc_size(&self) -> Size<i32, Logical> {
        self.cc_layout(Point::from((0, 0)), self.cc_width()).size
    }

    fn cc_hit(&mut self, pos: Point<f64, Logical>) -> Option<Hit> {
        let panel = self.control_center_rect()?;
        let layout = self.cc_layout(panel.loc, panel.size.w);
        layout.hits.iter().find(|(r, _)| r.to_f64().contains(pos)).map(|(_, h)| *h)
    }

    fn slider_value(&mut self, index: usize, x: f64) -> Option<f64> {
        let panel = self.control_center_rect()?;
        let (_, track) = *self.cc_layout(panel.loc, panel.size.w).sliders.get(index)?;
        Some(((x - track.loc.x as f64) / track.size.w as f64).clamp(0.0, 1.0))
    }

    /// A finger came down in the panel; a slider takes it at once, where it landed.
    pub fn cc_down(&mut self, pos: Point<f64, Logical>) {
        match self.cc_hit(pos) {
            Some(Hit::Slider(i)) => {
                if let Some(v) = self.slider_value(i, pos.x) {
                    self.cc_slide(i, v);
                }
            }
            Some(hit @ (Hit::Logout | Hit::Reboot | Hit::PowerOff)) => {
                let at = Instant::now();
                self.cc.hold = Some((hit, at));
                let _ = self.loop_handle.insert_source(Timer::from_duration(LONG_PRESS), move |_, _, state| {
                    state.cc_held(at);
                    TimeoutAction::Drop
                });
            }
            _ => {}
        }
    }

    /// The power item pressed at `at` is still held: it acts.
    fn cc_held(&mut self, at: Instant) {
        let Some((hit, since)) = self.cc.hold else { return };
        if since != at {
            return;
        }
        self.cc.hold = None;
        self.haptic("tick");
        match hit {
            Hit::Logout => self.loop_signal.stop(),
            Hit::Reboot => self.system(SystemCommand::Reboot),
            Hit::PowerOff => self.system(SystemCommand::PowerOff),
            _ => {}
        }
    }

    pub fn cc_animating(&self) -> bool {
        self.cc.hold.is_some()
    }

    /// True while a slider or a held power item has the finger (and so the panel stays put).
    pub fn cc_motion(&mut self, pos: Point<f64, Logical>) -> bool {
        if self.cc.hold.is_some() {
            return true;
        }
        let Some((i, _)) = self.cc.slider else { return false };
        if let Some(v) = self.slider_value(i, pos.x) {
            self.cc_slide(i, v);
        }
        true
    }

    fn cc_slide(&mut self, index: usize, value: f64) {
        self.cc.slider = Some((index, value));
        match index {
            0 => {
                self.strip_set_brightness(value);
                self.system(SystemCommand::Brightness(value));
            }
            _ => {
                self.cc.system.volume = Some(value);
                self.system(SystemCommand::Volume(value));
            }
        }
        self.request_redraw();
    }

    /// The finger lifted; `tap` if it never moved the panel.
    pub fn cc_up(&mut self, start: Point<f64, Logical>, tap: bool) -> bool {
        if self.cc.slider.take().is_some() || self.cc.hold.take().is_some() {
            return true;
        }
        if !tap {
            return false;
        }
        let Some(hit) = self.cc_hit(start) else { return true };
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let close = |state: &mut Self| state.shell.panel.settle(PanelKind::ControlCenter, false, now, omega);
        match hit {
            Hit::Screenshot => {
                close(self);
                self.screenshot_soon();
            }
            Hit::Settings => {
                close(self);
                self.open_settings();
            }
            Hit::Power => self.cc.power_menu = !self.cc.power_menu,
            Hit::Cancel => self.cc.power_menu = false,
            Hit::Logout | Hit::Reboot | Hit::PowerOff => {}
            Hit::Media(method) => self.system(SystemCommand::Media(method)),
            Hit::Slider(_) => {}
            Hit::Toggle(i) => {
                let s = &mut self.cc.system;
                match i {
                    0 => {
                        if let Some(on) = s.wifi {
                            s.wifi = Some(!on);
                            self.system(SystemCommand::Wifi(!on));
                        }
                    }
                    1 => {
                        if let Some(on) = s.bluetooth {
                            s.bluetooth = Some(!on);
                            self.system(SystemCommand::Bluetooth(!on));
                        }
                    }
                    2 => self.toggle_rotation_lock(),
                    // The keyboard tile calls up the OSK by hand.
                    3 => {
                        close(self);
                        self.osk_toggle_manual(false);
                    }
                    4 => self.notes.quiet = !self.notes.quiet,
                    _ => {
                        if let Some(on) = s.power_saver {
                            s.power_saver = Some(!on);
                            self.system(SystemCommand::PowerSaver(!on));
                        }
                    }
                }
            }
        }
        self.request_redraw();
        true
    }

    /// The settings app, or the file itself where it is not installed.
    pub fn open_settings(&mut self) {
        let installed = std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("subline-settings").is_file()));
        if installed {
            self.launch("subline-settings", None);
            return;
        }
        let path = crate::settings::path();
        if !path.exists() {
            let _ = path.parent().map(std::fs::create_dir_all);
            let _ = std::fs::write(&path, "version = 1\n# subline config schema 으로 모든 설정을 볼 수 있다.\n");
        }
        self.launch(&format!("xdg-open '{}'", path.display()), None);
    }

    pub fn cc_elements<R>(&mut self, renderer: &mut R, scale: f64, panel: Rectangle<i32, Logical>) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let layout = self.cc_layout(panel.loc, panel.size.w);
        // Front to back: text and icons, then knobs and fills, then pills and tracks.
        let mut texts: Vec<(String, f32, Point<i32, Logical>, [u8; 4], bool)> = Vec::new();
        let mut icons: Vec<(&'static str, Rectangle<i32, Logical>)> = Vec::new();
        let mut shapes: Vec<(Rectangle<i32, Logical>, i32, [u8; 4])> = Vec::new();
        let mut fills: Vec<(Rectangle<i32, Logical>, [u8; 4], f64)> = Vec::new();
        let hold = self.cc.hold.map(|(hit, at)| (hit, (self.frame.saturating_duration_since(at).as_secs_f64() / LONG_PRESS.as_secs_f64()).min(1.0)));
        texts.push((self.cc_battery_text(), FONT, layout.header, WHITE, true));
        let toggles = self.cc_toggles();
        let media = self.cc.system.media.clone();
        let center = |r: &Rectangle<i32, Logical>, side: i32| Rectangle::new((r.loc.x + (r.size.w - side) / 2, r.loc.y + (r.size.h - side) / 2).into(), (side, side).into());
        for (rect, hit) in &layout.hits {
            match *hit {
                Hit::Screenshot | Hit::Settings | Hit::Power => {
                    let icon = match hit {
                        Hit::Screenshot => "camera-photo-symbolic",
                        Hit::Settings => "preferences-system-symbolic",
                        _ => "system-shutdown-symbolic",
                    };
                    icons.push((icon, center(rect, BUTTON_ICON)));
                    let on = *hit == Hit::Power && self.cc.power_menu;
                    shapes.push((*rect, BUTTON / 2, if on { PILL_ON } else { PILL_OFF }));
                }
                Hit::Toggle(i) => {
                    let (on, detail) = &toggles[i];
                    let name_at = rect.loc + Point::from((PAD, rect.size.h / 2 - 9));
                    texts.push((TOGGLES[i].to_owned(), FONT, name_at, if on.is_some() { WHITE } else { DIM }, true));
                    let detail_color = if *on == Some(true) { DETAIL_ON } else { DIM };
                    texts.push((detail.clone(), SMALL, rect.loc + Point::from((PAD, rect.size.h / 2 + 10)), detail_color, true));
                    let color = match on {
                        Some(true) => PILL_ON,
                        Some(false) => PILL_OFF,
                        None => PILL_NONE,
                    };
                    shapes.push((*rect, PILL_H / 2, color));
                }
                Hit::Media(method) => {
                    let icon = match method {
                        "Previous" => "media-skip-backward-symbolic",
                        "Next" => "media-skip-forward-symbolic",
                        _ if media.as_ref().is_some_and(|m| m.playing) => "media-playback-pause-symbolic",
                        _ => "media-playback-start-symbolic",
                    };
                    icons.push((icon, center(rect, BUTTON_ICON)));
                }
                Hit::Logout | Hit::Reboot | Hit::PowerOff | Hit::Cancel => {
                    let (label, icon, color) = match hit {
                        Hit::Logout => ("로그아웃", Some("system-log-out-symbolic"), PILL_OFF),
                        Hit::Reboot => ("다시 시작", Some("system-reboot-symbolic"), PILL_OFF),
                        Hit::PowerOff => ("전원 끄기", Some("system-shutdown-symbolic"), DANGER),
                        _ => ("취소", None, CARD),
                    };
                    let mut at = rect.loc + Point::from((PAD, rect.size.h / 2));
                    if let Some(icon) = icon {
                        icons.push((icon, Rectangle::new((at.x, at.y - BUTTON_ICON / 2).into(), (BUTTON_ICON, BUTTON_ICON).into())));
                        at.x += BUTTON_ICON + 12;
                    }
                    texts.push((label.to_owned(), FONT, at, WHITE, true));
                    if *hit != Hit::Cancel {
                        let hint = self.paint.label("길게 누르기", SMALL, DETAIL_ON, scale).size.w;
                        texts.push(("길게 누르기".to_owned(), SMALL, rect.loc + Point::from((rect.size.w - PAD - hint, rect.size.h / 2)), DETAIL_ON, true));
                    }
                    if let Some((_, p)) = hold.filter(|(h, _)| h == hit) {
                        fills.push((*rect, if *hit == Hit::PowerOff { HOLD_DANGER } else { HOLD_FILL }, p));
                    }
                    shapes.push((*rect, POWER_H / 2, color));
                }
                Hit::Slider(_) => {}
            }
        }
        let held = self.cc.slider;
        let values = [self.strip_brightness().unwrap_or(0.5), self.cc.system.volume.unwrap_or(0.0)];
        for (i, ((at, track), name)) in layout.sliders.iter().zip(SLIDERS).enumerate() {
            let value = held.filter(|h| h.0 == i).map_or(values[i], |h| h.1);
            let available = i == 0 || self.cc.system.volume.is_some();
            let name = if i == 1 && self.cc.system.muted { "음소거" } else { name };
            texts.push((name.to_owned(), FONT, *at, DIM, true));
            let fill_w = ((track.size.w as f64 * value).round() as i32).max(track.size.h);
            if available {
                let knob = Rectangle::new((track.loc.x + fill_w - KNOB_D / 2, track.loc.y + TRACK_H / 2 - KNOB_D / 2).into(), (KNOB_D, KNOB_D).into());
                shapes.push((knob, KNOB_D / 2, KNOB));
                shapes.push((Rectangle::new(track.loc, (fill_w, track.size.h).into()), TRACK_H / 2, PILL_ON));
            }
            shapes.push((*track, TRACK_H / 2, TRACK));
        }
        if let Some(card) = layout.media {
            shapes.push((card, 16, CARD));
        }

        let mut elements = Vec::new();
        if let (Some(card), Some(m)) = (layout.media, &media) {
            let text_w = card.size.w - 2 * PAD - 3 * (MEDIA_BUTTON + 4);
            let one = Block { width: text_w, lines: 1, bold: false };
            let title = if m.title.is_empty() { m.player.trim_start_matches("org.mpris.MediaPlayer2.").to_owned() } else { m.title.clone() };
            let label = self.paint.block(&title, FONT, WHITE, scale, one);
            elements.extend(label.element(renderer, card.loc + Point::from((PAD, card.size.h / 2 - 20)), scale, 1.0).map(ShellElement::Memory));
            if !m.artist.is_empty() {
                let label = self.paint.block(&m.artist, SMALL, DIM, scale, one);
                elements.extend(label.element(renderer, card.loc + Point::from((PAD, card.size.h / 2 + 2)), scale, 1.0).map(ShellElement::Memory));
            }
        }
        for (text, size, at, color, center_y) in &texts {
            let label = self.paint.label(text, *size, *color, scale);
            let at = *at - Point::from((0, if *center_y { label.size.h / 2 } else { 0 }));
            elements.extend(label.element(renderer, at, scale, 1.0).map(ShellElement::Memory));
        }
        let px = (BUTTON_ICON as f64 * scale).round() as u32;
        for (name, rect) in icons {
            if let Some(icon) = self.icons.named(name, px).ready() {
                elements.extend(icon.element(renderer, rect, scale, 1.0).map(ShellElement::Memory));
            }
        }
        for (rect, color, p) in fills {
            elements.extend(crate::render::progress_fill(&mut self.paint, renderer, rect, rect.size.h / 2, color, p, scale, 1.0));
        }
        for (rect, radius, color) in shapes {
            elements.extend(self.paint.rounded(rect.size, radius, color, scale).element(renderer, rect.loc, scale, 1.0).map(ShellElement::Memory));
        }
        elements
    }
}
