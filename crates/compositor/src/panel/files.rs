//! The files tab: the recent screenshots, screen recordings and downloads in rows, each with its
//! thumbnail or its type's icon, its name and where it came from, how long ago and how big. A tap
//! opens the file; holding it, the right button or the menu key opens its menu.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    output::Output,
    utils::{Logical, Point, Rectangle, Size},
};
use subline_i18n::tr;

use super::{PageId, PageInput, PageKit, Panel, PanelKind};
use crate::draw::{MENU_GAP, MENU_W, MenuFade, PlacedMenu};
use crate::icons::Icon;
use crate::look::pal;
use crate::notify::{LIST_PAD, notes_width};
use crate::providers::files::{RecentFile, Source, Thumb};
use crate::theme::{FONT, FONT_SMALL, GIVE, LONG_PRESS, RADIUS, ROW, SPACE_M, SPACE_S};
use crate::{
    motion::Scroller,
    render::ShellElement,
    state::Subline,
    surfaces::{Cx, Draw, Fx},
    text::{Block, Paint},
    touch::{LongPress, TouchTrack},
};

const ROW_H: i32 = ROW + SPACE_M;
/// The thumbnail's or icon's square.
const PICTURE: i32 = ROW - SPACE_S;

/// What a file's menu does with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileChoice {
    Open,
    OpenFolder,
    Copy,
    Hide,
}

impl FileChoice {
    const ALL: [FileChoice; 4] = [
        FileChoice::Open,
        FileChoice::OpenFolder,
        FileChoice::Copy,
        FileChoice::Hide,
    ];

    pub fn name(self) -> &'static str {
        match self {
            FileChoice::Open => "open",
            FileChoice::OpenFolder => "open-folder",
            FileChoice::Copy => "copy",
            FileChoice::Hide => "hide",
        }
    }

    fn text(self) -> String {
        match self {
            FileChoice::Open => tr!("files-open"),
            FileChoice::OpenFolder => tr!("files-open-folder"),
            FileChoice::Copy => tr!("files-copy"),
            FileChoice::Hide => tr!("files-hide"),
        }
    }

    /// Done, the panel goes in: the file or its folder opens over it.
    fn leaves(self) -> bool {
        match self {
            FileChoice::Open | FileChoice::OpenFolder => true,
            FileChoice::Copy | FileChoice::Hide => false,
        }
    }
}

/// The menu open on a file: from where the pointer or finger was across, else from its row.
#[derive(Debug, Clone, PartialEq)]
struct FileMenu {
    path: PathBuf,
    x: Option<i32>,
    /// The row the arrows are on: the first where the keys opened it, none till then.
    chosen: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
enum On {
    Row(PathBuf),
    Menu(Option<FileChoice>),
    /// Down outside the open menu: it closes, and the finger does nothing more.
    Away,
}

struct FilesTouch {
    track: TouchTrack,
    /// The scroll when it landed.
    from: f64,
    on: Option<On>,
    scrolling: bool,
}

/// A finger held on a row: once long enough, its menu.
struct Hold {
    path: PathBuf,
    x: i32,
    press: LongPress,
    fired: bool,
}

/// What the files tab keeps on a display.
#[derive(Default)]
pub struct FilesView {
    /// The row the arrows are on, by its file.
    chosen: Option<PathBuf>,
    scroll: Scroller,
    /// The pick moved by a key: the rows scroll to keep it in sight, once.
    follow: bool,
    touch: Option<FilesTouch>,
    hold: Option<Hold>,
    menu: Option<FileMenu>,
    fade: MenuFade<PathBuf>,
    /// The thumbnails as drawn, kept while their files are listed.
    thumbs: Vec<(Arc<Thumb>, Icon)>,
}

impl FilesView {
    /// Another tab chosen, its menu closes; the panel away, it is scrolled back to the top.
    pub fn tick(&mut self, shown: bool, chosen: bool, now: Instant) {
        if !shown {
            self.scroll = Scroller::default();
            (self.touch, self.hold, self.chosen) = (None, None, None);
        }
        if !(shown && chosen) {
            self.menu = None;
        }
        self.scroll.slide.settled(now, crate::motion::SETTLED_PX);
        self.fade.tick(now);
    }

    pub fn animating(&self) -> bool {
        self.scroll.slide.motion.is_moving() || self.fade.is_moving()
    }
}

fn files(kit: &PageKit) -> Vec<RecentFile> {
    kit.providers.recent_files().cloned().collect()
}

/// The page's height: its rows, or the line that says there are none; room for a menu open.
pub(super) fn size(cx: &Cx, kit: &PageKit, menu: bool, max_h: i32) -> Size<i32, Logical> {
    let rows = files(kit).len().max(1) as i32;
    let mut h = rows * ROW_H + 2 * LIST_PAD;
    if menu {
        h = h.max(menu_h() + 2 * LIST_PAD);
    }
    (notes_width(cx.viewport), h.min(max_h)).into()
}

fn menu_h() -> i32 {
    PlacedMenu::over(0, 0, 0, String::new(), choices())
        .panel
        .size
        .h
}

fn choices() -> Vec<(FileChoice, String)> {
    FileChoice::ALL.iter().map(|c| (*c, c.text())).collect()
}

fn source_text(source: Source) -> String {
    match source {
        Source::Screenshot => tr!("files-screenshot"),
        Source::Screencast => tr!("files-screencast"),
        Source::Download => tr!("files-download"),
    }
}

fn ago(d: Duration) -> String {
    let minutes = d.as_secs() / 60;
    match minutes {
        0 => tr!("files-now"),
        1..60 => tr!("files-minutes", n = minutes),
        60..1440 => tr!("files-hours", n = minutes / 60),
        1440..2880 => tr!("files-yesterday"),
        _ => tr!("files-days", n = minutes / 1440),
    }
}

/// `1.2 MB`, `340 KB`, `12 B`.
fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut unit = 0;
    while v >= 1000.0 && unit < UNITS.len() - 1 {
        v /= 1000.0;
        unit += 1;
    }
    match unit {
        0 => format!("{bytes} {}", UNITS[0]),
        _ if v < 10.0 => format!("{v:.1} {}", UNITS[unit]),
        _ => format!("{v:.0} {}", UNITS[unit]),
    }
}

/// "스크린샷 · 3분 전 · 1.2 MB", at `now` (seconds since the epoch).
fn about(file: &RecentFile, now: i64) -> String {
    let gone = Duration::from_secs(now.saturating_sub(file.mtime).max(0) as u64);
    format!(
        "{} · {} · {}",
        source_text(file.source),
        ago(gone),
        size_text(file.size)
    )
}

/// The icons that may stand for a file of type `mime`, the closest first.
fn icon_names(mime: &str) -> [String; 3] {
    let top = mime.split('/').next().unwrap_or_default();
    let generic = match top {
        "image" | "video" | "audio" | "text" => format!("{top}-x-generic"),
        _ => "package-x-generic".into(),
    };
    [mime.replace('/', "-"), generic, "text-x-generic".into()]
}

impl Panel {
    fn files_rows(
        &self,
        rect: Rectangle<i32, Logical>,
        n: usize,
        now: Instant,
    ) -> Vec<Rectangle<i32, Logical>> {
        let scroll = self.files.scroll.value(now).round() as i32;
        (0..n as i32)
            .map(|i| {
                Rectangle::new(
                    (rect.loc.x, rect.loc.y + LIST_PAD + i * ROW_H - scroll).into(),
                    (rect.size.w, ROW_H).into(),
                )
            })
            .collect()
    }

    fn files_max_scroll(&self, rect: Rectangle<i32, Logical>, n: usize) -> f64 {
        (n as i32 * ROW_H + 2 * LIST_PAD - rect.size.h).max(0) as f64
    }

    /// The pick and the menu stay among the files listed; a key that moved the pick brings it
    /// into sight.
    fn files_sync(
        &mut self,
        kit: &PageKit,
        rect: Rectangle<i32, Logical>,
        now: Instant,
        omega: f64,
    ) {
        let files = files(kit);
        let max = self.files_max_scroll(rect, files.len());
        let view = &mut self.files;
        if view
            .chosen
            .as_ref()
            .is_some_and(|c| !files.iter().any(|f| f.path == *c))
        {
            view.chosen = None;
        }
        if view
            .menu
            .as_ref()
            .is_some_and(|m| !files.iter().any(|f| f.path == m.path))
        {
            view.menu = None;
        }
        view.thumbs.retain(|(t, _)| {
            files
                .iter()
                .any(|f| f.thumb.as_ref().is_some_and(|f| Arc::ptr_eq(f, t)))
        });
        let scroll = view.scroll.within(0.0, max);
        let chosen = view
            .chosen
            .as_ref()
            .and_then(|c| files.iter().position(|f| f.path == *c));
        if std::mem::take(&mut view.follow)
            && let Some(i) = chosen
        {
            let top = (i as i32 * ROW_H) as f64;
            let sight = (rect.size.h - 2 * LIST_PAD) as f64;
            scroll.show(top + ROW_H as f64 - sight, top, now, omega);
        } else if view.touch.is_none() && scroll.slide.target > max {
            scroll.slide.aim(max, now, omega);
        }
    }

    /// The open menu, placed by its row on the page at `rect`: under the row, else over it,
    /// else at the page's top.
    fn files_menu(
        &self,
        kit: &PageKit,
        rect: Rectangle<i32, Logical>,
        now: Instant,
    ) -> Option<PlacedMenu<FileChoice>> {
        let menu = self.files.menu.as_ref()?;
        let files = files(kit);
        let i = files.iter().position(|f| f.path == menu.path)?;
        let row = self.files_rows(rect, files.len(), now)[i];
        let lo = rect.loc.x + SPACE_S;
        let x = menu
            .x
            .map_or(row.loc.x + SPACE_M, |x| x - MENU_W / 2)
            .clamp(lo, (rect.loc.x + rect.size.w - SPACE_S - MENU_W).max(lo));
        let from = menu.x.unwrap_or(x + MENU_W / 2);
        let title = files[i].name.clone();
        let bottom = rect.loc.y + rect.size.h;
        let placed = PlacedMenu::under_or_over(
            x,
            row.loc.y + row.size.h,
            row.loc.y,
            bottom,
            from,
            title.clone(),
            choices(),
        );
        if placed.panel.loc.y >= rect.loc.y && placed.panel.loc.y + placed.panel.size.h <= bottom {
            return Some(placed);
        }
        Some(PlacedMenu::over(
            x,
            rect.loc.y + MENU_GAP + menu_h(),
            from,
            title,
            choices(),
        ))
    }

    /// The menu of the file at `path`, from where a finger or the pointer was across, else
    /// opened by a key with its first row picked.
    fn files_open_menu(&mut self, path: PathBuf, x: Option<i32>) {
        self.files.chosen = Some(path.clone());
        let chosen = x.is_none().then_some(0);
        self.files.menu = Some(FileMenu { path, x, chosen });
    }

    /// What `choice` does to the file at `path`; the menu closes, and the panel goes in for what
    /// opens over it.
    fn files_do(&mut self, cx: &mut Cx, choice: FileChoice, path: PathBuf) {
        self.files.menu = None;
        if choice.leaves() {
            self.settle(
                PanelKind::Notifications,
                false,
                cx.frame,
                cx.config.spring_omega,
            );
        }
        cx.fx.push(Fx::File(choice, path));
        cx.redraw();
    }

    fn files_row_at(
        &self,
        kit: &PageKit,
        rect: Rectangle<i32, Logical>,
        pos: Point<f64, Logical>,
        now: Instant,
    ) -> Option<PathBuf> {
        let files = files(kit);
        let inside = rect.to_f64().contains(pos);
        self.files_rows(rect, files.len(), now)
            .iter()
            .zip(&files)
            .find(|(r, _)| inside && r.to_f64().contains(pos))
            .map(|(_, f)| f.path.clone())
    }

    /// A finger lands: on the open menu, or away from it, which closes it; else on a row, which
    /// it starts holding. A glide stops under it and it taps nothing.
    fn files_down(
        &mut self,
        cx: &mut Cx,
        kit: &PageKit,
        rect: Rectangle<i32, Logical>,
        slot: u32,
        pos: Point<f64, Logical>,
    ) {
        let now = cx.frame;
        let max = self.files_max_scroll(rect, files(kit).len());
        let menu = self.files_menu(kit, rect, now);
        let (from, gliding) = self
            .files
            .scroll
            .fit(0.0, max, rect.size.h as f64 * GIVE)
            .grab(now, cx.mm(10.0));
        let on = match menu {
            Some(m) if m.contains(pos) => Some(On::Menu(m.choice_at(pos))),
            Some(_) => {
                self.files.menu = None;
                cx.redraw();
                Some(On::Away)
            }
            None if gliding => None,
            None => self.files_row_at(kit, rect, pos, now).map(On::Row),
        };
        if let Some(On::Row(path)) = &on {
            let press = LongPress::arm(
                cx.loop_handle,
                LONG_PRESS,
                cx.output.clone(),
                |state, press, output: Output| state.files_held(&output, press),
            );
            self.files.hold = Some(Hold {
                path: path.clone(),
                x: pos.x.round() as i32,
                press,
                fired: false,
            });
        }
        self.files.touch = Some(FilesTouch {
            track: TouchTrack::new(slot, pos, cx.config.velocity_window_us),
            from,
            on,
            scrolling: false,
        });
    }

    /// Past the threshold a finger scrolls the rows or is the panel's; on the menu it picks.
    fn files_motion(
        &mut self,
        cx: &mut Cx,
        kit: &PageKit,
        rect: Rectangle<i32, Logical>,
        t_us: u64,
        pos: Point<f64, Logical>,
        panel_moved: bool,
    ) -> bool {
        let now = cx.frame;
        let max = self.files_max_scroll(rect, files(kit).len());
        let threshold = cx.mm(cx.config.move_threshold_mm);
        let fired = self.files.hold.as_ref().is_some_and(|h| h.fired);
        let Some(touch) = &mut self.files.touch else {
            return false;
        };
        touch.track.last = pos;
        let d = touch.track.moved();
        if let Some(On::Menu(_)) = touch.on {
            let menu = self.files_menu(kit, rect, now);
            if let Some(touch) = &mut self.files.touch {
                touch.on = Some(On::Menu(menu.and_then(|m| m.choice_at(pos))));
            }
            cx.redraw();
            return true;
        }
        if fired {
            return true;
        }
        if d.x.hypot(d.y) > threshold {
            self.files.hold = None;
        }
        if !touch.scrolling
            && !panel_moved
            && max > 0.0
            && d.y.abs() > threshold
            && d.y.abs() >= d.x.abs()
            && !(d.y < 0.0 && touch.from >= max - 0.5)
        {
            touch.scrolling = true;
        }
        if !touch.scrolling {
            if d.x.hypot(d.y) > threshold && touch.on != Some(On::Away) {
                touch.on = None;
            }
            return touch.on == Some(On::Away);
        }
        touch.on = None;
        let raw = touch.from - d.y;
        touch.track.velocity.push(t_us, raw);
        self.files.scroll.drag(raw);
        cx.redraw();
        true
    }

    /// A tap on a row opens its file; held, or the right button, its menu; up and down scrolls.
    /// ↑ and ↓ pick, Enter opens, the menu key or Shift+F10 opens the menu, Esc closes it.
    pub(super) fn files_input(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
        input: PageInput,
    ) -> bool {
        let Some(rect) = self.page_rect(PageId::Files, cx, kit, paint) else {
            return false;
        };
        let (now, omega) = (cx.frame, cx.config.spring_omega);
        self.files_sync(kit, rect, now, omega);
        let n = files(kit).len();
        let max = self.files_max_scroll(rect, n);
        match input {
            PageInput::Down { slot, pos } => {
                self.files_down(cx, kit, rect, slot, pos);
                true
            }
            PageInput::Motion {
                t_us,
                pos,
                panel_moved,
            } => self.files_motion(cx, kit, rect, t_us, pos, panel_moved),
            PageInput::Up { panel_moved, .. } => {
                let touch = self.files.touch.take();
                let hold = self.files.hold.take();
                if hold.is_some_and(|h| h.fired) {
                    return true;
                }
                let Some(touch) = touch else { return false };
                if touch.scrolling {
                    self.files
                        .scroll
                        .release(touch.track.velocity.velocity(), now, cx.config);
                    cx.redraw();
                    return true;
                }
                self.files.scroll.settle(now, omega);
                match touch.on {
                    Some(On::Menu(choice)) => {
                        let path = self.files.menu.as_ref().map(|m| m.path.clone());
                        if let (Some(choice), Some(path)) = (choice, path) {
                            self.files_do(cx, choice, path);
                        }
                        cx.redraw();
                        true
                    }
                    Some(On::Away) => true,
                    Some(On::Row(path)) if !panel_moved => {
                        self.files.chosen = Some(path.clone());
                        self.files_do(cx, FileChoice::Open, path);
                        true
                    }
                    Some(On::Row(_)) | None => false,
                }
            }
            PageInput::Cancel => {
                (self.files.touch, self.files.hold) = (None, None);
                self.files.scroll.settle(now, omega);
                true
            }
            PageInput::Scroll { delta, .. } => {
                if max <= 0.0 || delta.y == 0.0 || self.files.touch.is_some() {
                    return false;
                }
                self.files
                    .scroll
                    .within(0.0, max)
                    .wheel(delta.y, now, omega);
                cx.redraw();
                true
            }
            PageInput::Secondary { pos } => {
                match self.files_row_at(kit, rect, pos, now) {
                    Some(path) => self.files_open_menu(path, Some(pos.x.round() as i32)),
                    None => self.files.menu = None,
                }
                cx.redraw();
                true
            }
            PageInput::Key { sym, mods } => self.files_key(cx, kit, rect, sym, mods),
            PageInput::KeyUp { .. } => false,
        }
    }

    fn files_key(
        &mut self,
        cx: &mut Cx,
        kit: &PageKit,
        rect: Rectangle<i32, Logical>,
        sym: Keysym,
        mods: ModifiersState,
    ) -> bool {
        if mods.ctrl || mods.alt || mods.logo {
            return false;
        }
        let files = files(kit);
        if let Some(menu) = &mut self.files.menu {
            let last = FileChoice::ALL.len() - 1;
            match sym {
                Keysym::Up => menu.chosen = Some(menu.chosen.map_or(0, |c| c.saturating_sub(1))),
                Keysym::Down => menu.chosen = Some(menu.chosen.map_or(0, |c| (c + 1).min(last))),
                Keysym::Return | Keysym::KP_Enter => {
                    if let Some(c) = menu.chosen {
                        let (choice, path) = (FileChoice::ALL[c], menu.path.clone());
                        self.files_do(cx, choice, path);
                    }
                }
                Keysym::Escape => self.files.menu = None,
                _ => return false,
            }
            cx.redraw();
            return true;
        }
        let at = self
            .files
            .chosen
            .as_ref()
            .and_then(|c| files.iter().position(|f| f.path == *c));
        let menu_key = sym == Keysym::Menu || (sym == Keysym::F10 && mods.shift);
        match sym {
            _ if files.is_empty() => return false,
            Keysym::Up => {
                let i = at.map_or(files.len() - 1, |i| i.saturating_sub(1));
                self.files.chosen = Some(files[i].path.clone());
            }
            Keysym::Down => {
                let i = at.map_or(0, |i| (i + 1).min(files.len() - 1));
                self.files.chosen = Some(files[i].path.clone());
            }
            Keysym::Return | Keysym::KP_Enter => {
                let Some(i) = at else { return false };
                self.files_do(cx, FileChoice::Open, files[i].path.clone());
            }
            _ if menu_key => {
                let i = at.unwrap_or(0);
                self.files_open_menu(files[i].path.clone(), None);
            }
            _ => return false,
        }
        self.files.follow = true;
        self.files_sync(kit, rect, cx.frame, cx.config.spring_omega);
        cx.redraw();
        true
    }

    pub(super) fn files_menu_open(&self) -> bool {
        self.files.menu.is_some()
    }

    pub(super) fn files_elements<R>(
        &mut self,
        cx: &mut Cx,
        kit: &mut PageKit,
        draw: &mut Draw<R>,
        rect: Rectangle<i32, Logical>,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let (now, omega) = (cx.frame, cx.config.spring_omega);
        self.files_sync(kit, rect, now, omega);
        let files = files(kit);
        let mut elements = Vec::new();
        let menu = self.files_menu(kit, rect, now).map(|m| {
            let pressed = match &self.files.touch {
                Some(FilesTouch {
                    on: Some(On::Menu(Some(c))),
                    ..
                }) => m.index_of(c),
                _ => self.files.menu.as_ref().and_then(|m| m.chosen),
            };
            let key = self.files.menu.as_ref().map(|m| m.path.clone());
            (key, m.drawn(pressed))
        });
        let open = menu.and_then(|(k, m)| Some((k?, m)));
        if let Some((menu, t)) = self.files.fade.follow(open, now, omega) {
            let grow = cx.settings.number("gesture.menu_grow");
            elements.extend(crate::draw::menu(
                draw.paint,
                &mut *draw.renderer,
                menu,
                t,
                grow,
                draw.scale,
            ));
        }
        if files.is_empty() {
            let l = draw.paint.block(
                &tr!("files-empty"),
                FONT,
                pal().dim,
                draw.scale,
                Block {
                    width: rect.size.w - 2 * SPACE_M,
                    lines: 1,
                    bold: false,
                },
            );
            elements.extend(l.shell(
                &mut *draw.renderer,
                Point::from((
                    rect.loc.x + (rect.size.w - l.size.w) / 2,
                    rect.loc.y + LIST_PAD + (ROW_H - l.size.h) / 2,
                )),
                draw.scale,
                1.0,
            ));
            return elements;
        }
        let epoch = kit.epoch;
        let mut rows = Vec::new();
        for (file, r) in files.iter().zip(self.files_rows(rect, files.len(), now)) {
            if r.loc.y + r.size.h <= rect.loc.y || r.loc.y >= rect.loc.y + rect.size.h {
                continue;
            }
            rows.extend(self.file_row(draw, file, r, epoch));
        }
        let clip = self.clip.unwrap_or(rect).intersection(rect).unwrap_or(rect);
        elements.extend(crate::draw::cropped(
            rows,
            clip.to_physical_precise_round(draw.scale),
            draw.scale,
        ));
        elements
    }

    /// One file's row: its picture, its name on a line, and below it dimmer where it came from,
    /// how long ago and how big; behind it the mark of the pick.
    fn file_row<R>(
        &mut self,
        draw: &mut Draw<R>,
        file: &RecentFile,
        r: Rectangle<i32, Logical>,
        epoch: i64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let scale = draw.scale;
        let mut out = Vec::new();
        let at = Rectangle::new(
            (r.loc.x + SPACE_M, r.loc.y + (ROW_H - PICTURE) / 2).into(),
            (PICTURE, PICTURE).into(),
        );
        let text_x = at.loc.x + PICTURE + SPACE_M;
        let block = Block {
            width: (r.loc.x + r.size.w - SPACE_M - text_x).max(1),
            lines: 1,
            bold: false,
        };
        let about = about(file, epoch);
        let name_h = draw.paint.measure(&file.name, FONT, block).h;
        let about_h = draw.paint.measure(&about, FONT_SMALL, block).h;
        let top = r.loc.y + (ROW_H - name_h - about_h) / 2;
        for (text, font, color, y) in [
            (&file.name, FONT, pal().white, top),
            (&about, FONT_SMALL, pal().dim, top + name_h),
        ] {
            let l = draw.paint.block(text, font, color, scale, block);
            out.extend(l.shell(&mut *draw.renderer, Point::from((text_x, y)), scale, 1.0));
        }
        match &file.thumb {
            Some(thumb) => {
                if !self.files.thumbs.iter().any(|(t, _)| Arc::ptr_eq(t, thumb)) {
                    let icon = Icon::from_pixels(&thumb.pixels, thumb.w, thumb.h);
                    self.files.thumbs.push((thumb.clone(), icon));
                }
                if let Some((_, icon)) = self
                    .files
                    .thumbs
                    .iter()
                    .find(|(t, _)| Arc::ptr_eq(t, thumb))
                {
                    let (w, h) = icon.pixels();
                    let k = PICTURE as f64 / w.max(h).max(1) as f64;
                    let size =
                        Size::from(((w as f64 * k).round() as i32, (h as f64 * k).round() as i32));
                    let loc =
                        at.loc + Point::from(((PICTURE - size.w) / 2, (PICTURE - size.h) / 2));
                    out.extend(icon.shell(
                        &mut *draw.renderer,
                        Rectangle::new(loc, size),
                        scale,
                        1.0,
                    ));
                }
            }
            None => {
                let px = (PICTURE as f64 * scale).round() as u32;
                for name in icon_names(file.mime) {
                    if let Some(icon) = draw.icons.named(&name, px).ready() {
                        out.extend(icon.shell(&mut *draw.renderer, at, scale, 1.0));
                        break;
                    }
                }
            }
        }
        if self.files.chosen.as_deref() == Some(file.path.as_path()) {
            let back = Rectangle::<i32, Logical>::new(
                (r.loc.x + 4, r.loc.y + 2).into(),
                (r.size.w - 8, r.size.h - 4).into(),
            );
            let shape = draw
                .paint
                .rounded(back.size, RADIUS / 2, pal().raised, scale);
            out.extend(shape.shell(&mut *draw.renderer, back.loc, scale, 1.0));
        }
        out
    }

    /// The tab's rows and the open menu's, for IPC.
    pub(super) fn files_state(
        &mut self,
        cx: &Cx,
        kit: &mut PageKit,
        paint: &mut Paint,
    ) -> Option<subline_ipc::PanelFilesState> {
        let rect = self.page_rect(PageId::Files, cx, kit, paint)?;
        let now = cx.frame;
        let files = files(kit);
        let origin = cx.viewport.loc;
        let at = |r: Rectangle<i32, Logical>| {
            [r.loc.x - origin.x, r.loc.y - origin.y, r.size.w, r.size.h]
        };
        let (top, bottom) = (rect.loc.y, rect.loc.y + rect.size.h);
        let epoch = kit.epoch;
        let rows = files
            .iter()
            .zip(self.files_rows(rect, files.len(), now))
            .filter(|(_, r)| r.loc.y >= top && r.loc.y + r.size.h <= bottom)
            .map(|(f, r)| subline_ipc::FileRow {
                path: f.path.clone(),
                name: f.name.clone(),
                source: f.source.name().into(),
                about: about(f, epoch),
                thumb: f.thumb.is_some(),
                chosen: self.files.chosen.as_ref() == Some(&f.path),
                rect: at(r),
            })
            .collect();
        let menu = self
            .files_menu(kit, rect, now)
            .map(|m| {
                m.rows
                    .iter()
                    .map(|r| subline_ipc::ButtonRect {
                        name: r.choice.name().into(),
                        rect: at(r.rect),
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(subline_ipc::PanelFilesState { rows, menu })
    }
}

impl Subline {
    /// A finger held on a file's row long enough: its menu.
    fn files_held(&mut self, output: &Output, press: LongPress) {
        let Some(i) = self.displays.index(output) else {
            return;
        };
        let panel = &mut self.displays.list[i].desk.shell.panel;
        let Some(hold) = panel
            .files
            .hold
            .as_mut()
            .filter(|h| h.press == press && !h.fired)
        else {
            return;
        };
        hold.fired = true;
        let (path, x) = (hold.path.clone(), hold.x);
        if let Some(touch) = &mut panel.files.touch {
            touch.on = None;
        }
        panel.files_open_menu(path, Some(x));
        self.cue(crate::feedback::Cue::Tick);
        self.request_redraw();
    }

    /// What a file's menu chose.
    pub fn files_act(&mut self, choice: FileChoice, path: PathBuf) {
        match choice {
            FileChoice::Open => self.files_open(&path),
            FileChoice::OpenFolder => {
                if let Some(dir) = path.parent() {
                    self.files_open(dir);
                }
            }
            FileChoice::Copy => self.clipboard_set_files(vec![path]),
            FileChoice::Hide => self.providers.files_hide(&path),
        }
    }

    /// With the default app, through `xdg-open` and no shell; without it, the person is told.
    fn files_open(&mut self, path: &Path) {
        if !crate::desktop::on_path("xdg-open") {
            self.notes_warn(
                &tr!("panel-files"),
                &tr!("files-no-opener"),
                &tr!("files-no-opener-about"),
            );
            return;
        }
        self.launch_program("xdg-open", &[path.as_os_str()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_types_read_short() {
        assert_eq!(size_text(12), "12 B");
        assert_eq!(size_text(1_234_567), "1.2 MB");
        assert_eq!(size_text(340_000), "340 KB");
        assert_eq!(size_text(999), "999 B");
        assert_eq!(
            icon_names("image/png")[..2],
            ["image-png", "image-x-generic"]
        );
        assert_eq!(icon_names("application/pdf")[0], "application-pdf");
    }

    #[test]
    fn each_choice_is_named_once() {
        let names: Vec<_> = FileChoice::ALL.iter().map(|c| c.name()).collect();
        let mut unique = names.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), names.len(), "{names:?}");
    }
}
