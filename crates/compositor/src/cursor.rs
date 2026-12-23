//! The pointer's cursor, drawn by subline. It shows while a mouse or touchpad is in use and
//! hides at the next touch. A pen over an app that takes it has its tool's cursor drawn the same
//! way where the tool is (`pen_cursor_shown`). Its pictures are a theme's (`subline_cursor`),
//! which may move: a frame is asked for only when the next one is due and only by a display that
//! shows the cursor, so nothing is drawn for one at rest, hidden or on a display that is off.

use std::time::Duration;

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::element::{
            Kind,
            memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
            surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
            utils::RescaleRenderElement,
        },
    },
    input::pointer::{CursorIcon, CursorImageStatus, CursorImageSurfaceData},
    reexports::calloop::{
        RegistrationToken,
        timer::{TimeoutAction, Timer},
    },
    utils::{Logical, Physical, Point, Rectangle, Size, Transform},
    wayland::compositor::with_states,
};
use subline_config::file::Watch;
use subline_cursor::{Colours, Cursors, Part, Play, Shown, Timing};

use crate::{render::ShellElement, state::Subline};

/// Nominal size in logical px, until the settings say (`appearance.cursor_size`); below scale 1
/// it stays that many screen pixels so that a scale which holds more does not shrink the pointer.
const SIZE: u32 = 24;

/// Pictures kept ready of a theme; past this many (sizes and shapes come and go) all are made anew.
const KEPT: usize = 256;

pub struct Cursor {
    pub status: CursorImageStatus,
    pub visible: bool,
    /// The themes in use: `appearance.cursor_theme`'s first, then those mice have of their own.
    themes: Vec<Theme>,
    /// Which of them is drawn: the one of the mouse moved last.
    using: usize,
    /// `appearance.motion` is not full: every shape stands still.
    pub still: bool,
    play: Play,
    playing: Option<Playing>,
    due: Option<Due>,
    /// Counts the themes read, for what follows them (`access.rs`).
    pub read: u64,
}

/// The shape shown last and how long its frames are.
struct Playing {
    icon: CursorIcon,
    using: usize,
    px: u32,
    timing: Timing,
}

/// The wait for the next frame.
struct Due {
    at: Duration,
    timer: RegistrationToken,
}

/// A theme by its name in the settings, with the pictures made of it.
struct Theme {
    name: String,
    /// The file of one's own theme.
    watch: Option<Watch>,
    cursors: Cursors,
    colours: Colours,
    images: Vec<(Frame, Option<Image>)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Frame {
    icon: CursorIcon,
    part: Part,
    index: usize,
    px: u32,
}

/// A frame ready to draw: hotspot and size in screen px.
struct Image {
    buffer: MemoryRenderBuffer,
    hotspot: Point<i32, Physical>,
    size: Size<i32, Physical>,
}

impl Default for Cursor {
    fn default() -> Self {
        Self {
            status: CursorImageStatus::default_named(),
            visible: false,
            themes: vec![Theme::load("")],
            using: 0,
            still: false,
            play: Play::default(),
            playing: None,
            due: None,
            read: 0,
        }
    }
}

impl Theme {
    /// One that cannot be read is told and drawn as the system's.
    fn load(name: &str) -> Self {
        let cursors = if name.is_empty() {
            Cursors::installed(&subline_cursor::system_theme())
        } else {
            subline_cursor::load(name).unwrap_or_else(|why| {
                tracing::warn!(name, why, "cursor theme: the system's is shown");
                Cursors::installed(&subline_cursor::system_theme())
            })
        };
        Self {
            name: name.to_owned(),
            watch: subline_cursor::FOLDER.path(name).map(Watch::new),
            cursors,
            colours: Colours::default(),
            images: Vec::new(),
        }
    }

    fn image(&mut self, frame: Frame, colours: Colours) -> Option<&Image> {
        if self.colours != colours {
            self.colours = colours;
            if self.cursors.follows_look() {
                self.images.clear();
            }
        }
        let at = match self.images.iter().position(|(f, _)| *f == frame) {
            Some(at) => at,
            None => {
                if self.images.len() >= KEPT {
                    self.images.clear();
                }
                let Frame {
                    icon,
                    part,
                    index,
                    px,
                } = frame;
                let image = self
                    .cursors
                    .image(icon, part, index, px, &colours)
                    .map(Image::from);
                self.images.push((frame, image));
                self.images.len() - 1
            }
        };
        self.images[at].1.as_ref()
    }
}

impl From<subline_cursor::Image> for Image {
    fn from(image: subline_cursor::Image) -> Self {
        let size = (image.width as i32, image.height as i32);
        Self {
            buffer: MemoryRenderBuffer::from_slice(
                &image.rgba,
                Fourcc::Abgr8888,
                size,
                1,
                Transform::Normal,
                None,
            ),
            hotspot: Point::from((image.hotspot[0] as i32, image.hotspot[1] as i32)),
            size: Size::from(size),
        }
    }
}

impl Cursor {
    /// The pointer moved at `now`: its cursor shows, and one that came to rest moves again.
    pub fn moved(&mut self, now: Duration) {
        self.visible = true;
        match &self.playing {
            Some(playing) => self.play.moved(now, &playing.timing),
            None => self.play.moved(now, &Timing::default()),
        }
    }

    /// The pointer was pressed or scrolled at `now` where it is: that is no rest either.
    pub fn used(&mut self, now: Duration) {
        if let Some(playing) = &self.playing {
            self.play.used(now, &playing.timing);
        }
    }

    /// The frame of `icon` for a cursor of `px` pixels to show at `now`.
    fn shown(&mut self, icon: CursorIcon, px: u32, now: Duration) -> Shown {
        let same = |p: &Playing| p.icon == icon && p.using == self.using;
        if !self.playing.as_ref().is_some_and(same) {
            self.play.shape_changed(now);
            self.playing = None;
        }
        let timing = match self.playing.take().filter(|p| p.px == px) {
            Some(playing) => playing.timing,
            None => self.themes[self.using].cursors.timing(icon, px),
        };
        let shown = if self.still {
            Play::still()
        } else {
            self.play.at(now, &timing)
        };
        self.playing = Some(Playing {
            icon,
            using: self.using,
            px,
            timing,
        });
        shown
    }

    /// Takes the themes named, the first being the one for every mouse without its own; those
    /// read already stay as they are.
    fn choose(&mut self, names: &[&str]) {
        if self
            .themes
            .iter()
            .map(|t| t.name.as_str())
            .eq(names.iter().copied())
        {
            return;
        }
        let mut had = std::mem::take(&mut self.themes);
        for name in names {
            let theme = match had.iter().position(|t| t.name == *name) {
                Some(at) => had.swap_remove(at),
                None => {
                    self.read += 1;
                    Theme::load(name)
                }
            };
            self.themes.push(theme);
        }
        self.using = 0;
        self.playing = None;
    }

    /// Whether any of one's own themes changed on disk; those that did are read anew.
    fn reread(&mut self) -> bool {
        let mut any = false;
        for theme in &mut self.themes {
            if theme.watch.as_mut().is_some_and(Watch::changed) {
                *theme = Theme::load(&theme.name);
                any = true;
            }
        }
        if any {
            self.read += 1;
            self.playing = None;
        }
        any
    }
}

impl Subline {
    /// After the settings change: the themes they name.
    pub fn cursor_choose(&mut self) {
        let mut names = vec![self.settings.text("appearance.cursor_theme")];
        for own in self
            .settings
            .mice
            .iter()
            .filter_map(|m| m.cursor.as_deref())
        {
            if !names.contains(&own) {
                names.push(own);
            }
        }
        self.cursor.choose(&names);
    }

    /// A theme of one's own changed: drawn anew, and written out for apps again.
    pub fn cursor_poll(&mut self) {
        if self.cursor.reread() {
            self.access_apply();
            self.request_redraw();
        }
    }

    /// The mouse called `mouse` is the one moved: its own theme shows, if it has one.
    pub fn cursor_of_mouse(&mut self, mouse: &str) {
        if self.cursor.themes.len() < 2 {
            return;
        }
        let own = self.settings.mouse(mouse).and_then(|m| m.cursor.as_deref());
        self.cursor.using = own
            .and_then(|name| self.cursor.themes.iter().position(|t| t.name == name))
            .unwrap_or(0);
    }

    /// The next frame of the cursor is due in `next`; what was due before is not any more.
    fn cursor_due(&mut self, now: Duration, next: Option<Duration>) {
        let at = next.map(|next| now + next);
        if let Some(due) = &self.cursor.due {
            if Some(due.at) == at {
                return;
            }
            self.loop_handle.remove(due.timer);
            self.cursor.due = None;
        }
        let (Some(at), Some(next)) = (at, next) else {
            return;
        };
        let timer = self
            .loop_handle
            .insert_source(Timer::from_duration(next), |_, _, state| {
                state.sub.cursor.due = None;
                state.sub.cursor_redraw();
                TimeoutAction::Drop
            });
        self.cursor.due = timer.ok().map(|timer| Due { at, timer });
    }

    /// The display the pointer is on draws again.
    fn cursor_redraw(&mut self) {
        let Some(pointer) = self.seat.get_pointer().filter(|_| self.cursor.visible) else {
            return;
        };
        if let Some(output) = self.output_at(pointer.current_location()) {
            self.queue_redraw(&output);
        }
    }

    /// The look's colours, for themes that take them.
    pub fn cursor_colours() -> Colours {
        let palette = crate::look::current().palette;
        let rgb = |[r, g, b, _]: [u8; 4]| [r, g, b];
        Colours {
            accent: rgb(palette.accent),
            text: rgb(palette.white),
            ground: rgb(palette.ground),
        }
    }

    /// The cursor on the display showing `view`, if the pointer is there.
    pub fn cursor_elements<R>(
        &mut self,
        renderer: &mut R,
        scale: f64,
        view: Rectangle<i32, Logical>,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let tool = self.pen_cursor_shown();
        let pen = tool.is_some();
        let (pos, status) = match tool {
            Some(tool) => tool,
            None if self.cursor.visible => match self.seat.get_pointer() {
                Some(pointer) => (pointer.current_location(), self.cursor.status.clone()),
                None => return Vec::new(),
            },
            None => return Vec::new(),
        };
        if !view.to_f64().contains(pos) {
            return Vec::new();
        }
        match status {
            CursorImageStatus::Hidden => Vec::new(),
            CursorImageStatus::Surface(surface) if !smithay::utils::IsAlive::alive(&surface) => {
                Vec::new()
            }
            CursorImageStatus::Surface(surface) => {
                let hotspot = with_states(&surface, |states| {
                    states
                        .data_map
                        .get::<CursorImageSurfaceData>()
                        .map(|d| d.lock().unwrap().hotspot)
                        .unwrap_or_default()
                });
                let origin = (pos - hotspot.to_f64()).to_physical_precise_round(scale);
                render_elements_from_surface_tree::<_, WaylandSurfaceRenderElement<R>>(
                    renderer,
                    &surface,
                    origin,
                    scale,
                    1.0,
                    Kind::Cursor,
                )
                .into_iter()
                .map(|e| ShellElement::Window(RescaleRenderElement::from_element(e, origin, 1.0)))
                .collect()
            }
            CursorImageStatus::Named(icon) => self.cursor_named(
                renderer,
                NamedCursor {
                    icon,
                    pos,
                    scale,
                    pen,
                },
            ),
        }
    }

    /// The theme's picture for a named cursor. A pen's stands still: it is where the hand is.
    fn cursor_named<R>(&mut self, renderer: &mut R, named: NamedCursor) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let NamedCursor {
            icon,
            pos,
            scale,
            pen,
        } = named;
        let size = if self.access.cursor_size == 0 {
            SIZE
        } else {
            self.access.cursor_size
        };
        let px = (size as f64 * scale.max(1.0)).round() as u32;
        let shown = if pen {
            Play::still()
        } else {
            let now = self.monotonic();
            let shown = self.cursor.shown(icon, px, now);
            self.cursor_due(now, shown.next);
            shown
        };
        let frame = Frame {
            icon,
            part: shown.part,
            index: shown.index,
            px,
        };
        let theme = &mut self.cursor.themes[self.cursor.using];
        let Some(Image {
            buffer,
            hotspot,
            size: image,
        }) = theme.image(frame, Self::cursor_colours())
        else {
            return Vec::new();
        };
        let at = pos.to_physical(scale) - hotspot.to_f64();
        let whole =
            Rectangle::from_size(Size::<f64, Logical>::from((image.w as f64, image.h as f64)));
        let size = image.to_f64().to_logical(scale).to_i32_round();
        MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            at,
            buffer,
            None,
            Some(whole),
            Some(size),
            Kind::Cursor,
        )
        .ok()
        .map(ShellElement::Memory)
        .into_iter()
        .collect()
    }
}

/// A cursor to draw by name, at a place in the scene.
struct NamedCursor {
    icon: CursorIcon,
    pos: Point<f64, Logical>,
    scale: f64,
    /// It is a pen's, not the pointer's.
    pen: bool,
}
