//! Frames copied for clients (wlr-screencopy, ext-image-copy-capture): a stage of the display's
//! frame. A copy waits in `Captures` until the display draws next; one that waits for damage
//! stays until something changed since that client's last copy. What is copied is drawn once
//! more: straight into the client's buffer when it is a dmabuf (offered under GLES, for the
//! render node), else into a buffer of the backend's renderer read back into the client's shm
//! buffer, which works the same under every backend.

use std::{collections::HashMap, time::Duration};

use smithay::{
    backend::{
        allocator::{Buffer as _, Fourcc, Modifier, dmabuf::Dmabuf},
        drm::DrmNode,
        renderer::{
            Bind, ExportMem, Offscreen,
            damage::OutputDamageTracker,
            element::{
                AsRenderElements, RenderElement,
                surface::WaylandSurfaceRenderElement,
                utils::{Relocate, RelocateRenderElement},
            },
            gles::{GlesRenderer, GlesTexture},
            pixman::PixmanRenderer,
        },
    },
    desktop::Window,
    output::{Output, OutputModeSource},
    reexports::{
        pixman::Image,
        wayland_protocols_wlr::screencopy::v1::server::zwlr_screencopy_frame_v1::{
            self, ZwlrScreencopyFrameV1,
        },
        wayland_server::protocol::{wl_buffer::WlBuffer, wl_shm},
    },
    utils::{Buffer, IsAlive, Logical, Physical, Point, Rectangle, Size, Transform},
    wayland::{
        dmabuf::get_dmabuf,
        image_copy_capture::{
            BufferConstraints, CaptureFailureReason, DmabufConstraints, Frame, FrameRef, SessionRef,
        },
        shm,
    },
};

use subline_ipc::Rendition;

use crate::{render::clear, state::Subline};

/// What a copy is made of: a display, or one window alone (made at any display's frame).
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Source {
    Output(Output),
    Window(Window),
}

/// A copy asked for, waiting for a frame.
pub struct Capture {
    pub source: Source,
    pub buffer: WlBuffer,
    /// The part of the source's buffer copied, in its pixels.
    pub region: Rectangle<i32, Buffer>,
    /// Waits until the source changed since the last copy for the same client object, whose
    /// number this is; without one it is copied at once.
    pub damage: Option<u64>,
    /// The client asked for the cursor drawn in.
    pub cursor: bool,
    pub reply: Reply,
}

pub enum Reply {
    Wlr(ZwlrScreencopyFrameV1),
    Ext(Frame, SessionRef),
}

impl Reply {
    fn fail(self) {
        match self {
            Self::Wlr(frame) => frame.failed(),
            Self::Ext(frame, _) => frame.fail(CaptureFailureReason::Unknown),
        }
    }

    /// The source is no longer the size the buffer was made for.
    fn resized(self, constraints: BufferConstraints) {
        match self {
            Self::Wlr(frame) => frame.failed(),
            Self::Ext(frame, session) => {
                session.update_constraints(constraints);
                frame.fail(CaptureFailureReason::BufferConstraints);
            }
        }
    }

    fn ready(
        self,
        transform: Transform,
        damage: Option<Vec<Rectangle<i32, Buffer>>>,
        time: Duration,
    ) {
        match self {
            Self::Wlr(frame) => {
                frame.flags(zwlr_screencopy_frame_v1::Flags::empty());
                for r in damage.iter().flatten() {
                    frame.damage(
                        r.loc.x as u32,
                        r.loc.y as u32,
                        r.size.w as u32,
                        r.size.h as u32,
                    );
                }
                frame.ready(
                    (time.as_secs() >> 32) as u32,
                    time.as_secs() as u32,
                    time.subsec_nanos(),
                );
            }
            Self::Ext(frame, _) => frame.success(transform, damage, time),
        }
    }
}

#[derive(Default)]
pub struct Captures {
    /// The dmabufs a GLES renderer draws copies into; none and copies are shm only.
    pub dma: Option<DmabufConstraints>,
    pending: Vec<Capture>,
    /// What each client object last saw of each source.
    trackers: HashMap<(u64, Source), OutputDamageTracker>,
    next: u64,
}

impl Captures {
    /// A number for a client object whose copies wait for damage.
    pub fn key(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// The object is gone: what it saw is forgotten.
    pub fn forget(&mut self, key: u64) {
        self.trackers.retain(|(k, _), _| *k != key);
    }

    pub fn abandon_ext(&mut self, frame: &FrameRef) {
        self.pending
            .retain(|c| !matches!(&c.reply, Reply::Ext(f, _) if f == frame));
    }

    pub fn abandon_wlr(&mut self, frame: &ZwlrScreencopyFrameV1) {
        self.pending
            .retain(|c| !matches!(&c.reply, Reply::Wlr(f) if f == frame));
    }

    /// What ext-image-copy-capture clients are told to allocate for a source this big.
    pub fn constraints(&self, size: Size<i32, Buffer>) -> BufferConstraints {
        BufferConstraints {
            size,
            shm: SHM_FORMATS.to_vec(),
            dma: self.dma.clone(),
        }
    }

    /// The one dmabuf format wlr-screencopy offers.
    pub fn dma_format(&self) -> Option<Fourcc> {
        let dma = self.dma.as_ref()?;
        DMA_FORMATS
            .into_iter()
            .find(|f| dma.formats.iter().any(|(code, _)| code == f))
    }

    /// Whether `buffer` is shm or a dmabuf `size` big in a format copies are made in.
    pub fn fits(&self, buffer: &WlBuffer, size: Size<i32, Buffer>) -> bool {
        match get_dmabuf(buffer) {
            Ok(dmabuf) => {
                let format = dmabuf.format();
                dmabuf.size() == size
                    && self.dma.as_ref().is_some_and(|d| {
                        d.formats.iter().any(|(code, mods)| {
                            *code == format.code && mods.contains(&format.modifier)
                        })
                    })
            }
            Err(_) => shm_fits(buffer, size),
        }
    }
}

/// The dmabuf formats copies are drawn in, the first offered to wlr-screencopy.
const DMA_FORMATS: [Fourcc; 4] = [
    Fourcc::Xrgb8888,
    Fourcc::Argb8888,
    Fourcc::Xbgr8888,
    Fourcc::Abgr8888,
];

/// The dmabufs a renderer on `node` can draw copies into.
pub fn dma_constraints(node: DrmNode, renderer: &GlesRenderer) -> Option<DmabufConstraints> {
    let renderable = renderer.egl_context().dmabuf_render_formats();
    let formats: Vec<(Fourcc, Vec<Modifier>)> = DMA_FORMATS
        .into_iter()
        .map(|code| {
            (
                code,
                renderable
                    .iter()
                    .filter(|f| f.code == code)
                    .map(|f| f.modifier)
                    .collect::<Vec<_>>(),
            )
        })
        .filter(|(_, mods)| !mods.is_empty())
        .collect();
    (!formats.is_empty()).then_some(DmabufConstraints { node, formats })
}

/// How a source is drawn whole: its buffer's size, scale and turn.
#[derive(Clone, Copy)]
pub struct Drawn {
    pub size: Size<i32, Physical>,
    pub scale: f64,
    pub transform: Transform,
}

/// Draws elements into a buffer of the renderer and reads it back, or into a client's dmabuf.
pub trait ReadBack: crate::bake::Bake + Bind<Dmabuf> {
    /// `elements` drawn into a `size` buffer turned as `transform` scans out, as RGBA rows
    /// from the top.
    fn read_back<E: RenderElement<Self>>(
        &mut self,
        size: Size<i32, Physical>,
        scale: f64,
        transform: Transform,
        elements: &[E],
    ) -> Result<Vec<u8>, String>;

    /// `region` of what `elements` draw as `drawn`, drawn into `dmabuf`, done once this returns.
    fn draw_into<E: RenderElement<Self>>(
        &mut self,
        dmabuf: &mut Dmabuf,
        drawn: Drawn,
        region: Rectangle<i32, Buffer>,
        elements: &[E],
    ) -> Result<(), String> {
        if dmabuf.size() != region.size {
            return Err("the dmabuf is not the region's size".into());
        }
        let r: Rectangle<i32, Physical> = Rectangle::new(
            (region.loc.x, region.loc.y).into(),
            (region.size.w, region.size.h).into(),
        );
        let at = drawn.transform.transform_rect_in(r, &drawn.size).loc;
        let moved: Vec<_> = elements
            .iter()
            .map(|e| {
                RelocateRenderElement::from_element(e, Point::default() - at, Relocate::Relative)
            })
            .collect();
        let mut target = self.bind(dmabuf).map_err(|e| e.to_string())?;
        let mut damage = OutputDamageTracker::new(r.size, drawn.scale, drawn.transform);
        let done = damage
            .render_output(self, &mut target, 0, &moved, clear())
            .map_err(|e| format!("{e:?}"))?;
        done.sync.wait().map_err(|e| format!("{e:?}"))
    }
}

impl ReadBack for GlesRenderer {
    fn read_back<E: RenderElement<Self>>(
        &mut self,
        size: Size<i32, Physical>,
        scale: f64,
        transform: Transform,
        elements: &[E],
    ) -> Result<Vec<u8>, String> {
        let mut texture: GlesTexture = self
            .create_buffer(Fourcc::Abgr8888, (size.w, size.h).into())
            .map_err(|e| e.to_string())?;
        let mapping = {
            let mut target = self.bind(&mut texture).map_err(|e| e.to_string())?;
            let mut damage = OutputDamageTracker::new(size, scale, transform);
            damage
                .render_output(self, &mut target, 0, elements, clear())
                .map_err(|e| format!("{e:?}"))?;
            self.copy_framebuffer(
                &target,
                Rectangle::from_size((size.w, size.h).into()),
                Fourcc::Abgr8888,
            )
            .map_err(|e| e.to_string())?
        };
        crate::screenshot::rows_from_top(self, &mapping, size)
    }
}

impl ReadBack for PixmanRenderer {
    fn read_back<E: RenderElement<Self>>(
        &mut self,
        size: Size<i32, Physical>,
        scale: f64,
        transform: Transform,
        elements: &[E],
    ) -> Result<Vec<u8>, String> {
        let mut image: Image<'static, 'static> = self
            .create_buffer(Fourcc::Abgr8888, (size.w, size.h).into())
            .map_err(|e| e.to_string())?;
        let mapping = {
            let mut target = self.bind(&mut image).map_err(|e| e.to_string())?;
            let mut damage = OutputDamageTracker::new(size, scale, transform);
            damage
                .render_output(self, &mut target, 0, elements, clear())
                .map_err(|e| format!("{e:?}"))?;
            self.copy_framebuffer(
                &target,
                Rectangle::from_size((size.w, size.h).into()),
                Fourcc::Abgr8888,
            )
            .map_err(|e| e.to_string())?
        };
        Ok(self
            .map_texture(&mapping)
            .map_err(|e| e.to_string())?
            .to_vec())
    }
}

/// The shm formats copies are made in: the same bytes, alpha left opaque.
pub const SHM_FORMATS: [wl_shm::Format; 2] = [wl_shm::Format::Xrgb8888, wl_shm::Format::Argb8888];

/// Whether `buffer` is shm `size` big in a format copies are made in.
pub fn shm_fits(buffer: &WlBuffer, size: Size<i32, Buffer>) -> bool {
    shm::with_buffer_contents(buffer, |_, _, data| {
        SHM_FORMATS.contains(&data.format)
            && data.width == size.w
            && data.height == size.h
            && data.stride >= size.w * 4
    })
    .unwrap_or(false)
}

pub fn buffer_rect(r: Rectangle<i32, Physical>) -> Rectangle<i32, Buffer> {
    Rectangle::new((r.loc.x, r.loc.y).into(), (r.size.w, r.size.h).into())
}

/// Copies `region` of `rgba` (`width` pixels a row) into the shm `buffer`.
fn write_shm(buffer: &WlBuffer, rgba: &[u8], width: i32, region: Rectangle<i32, Buffer>) -> bool {
    let height = rgba.len() as i32 / 4 / width.max(1);
    if !Rectangle::from_size((width, height).into()).contains_rect(region) {
        return false;
    }
    shm::with_buffer_contents_mut(buffer, |ptr, len, data| {
        if data.width != region.size.w
            || data.height != region.size.h
            || !SHM_FORMATS.contains(&data.format)
        {
            return false;
        }
        let stride = data.stride as usize;
        let rows = region.size.h as usize;
        if data.offset as usize + stride * rows > len {
            return false;
        }
        // Safety: the pool is `len` bytes, checked to hold every row written.
        let dst =
            unsafe { std::slice::from_raw_parts_mut(ptr.add(data.offset as usize), stride * rows) };
        for y in 0..rows {
            let from = ((region.loc.y as usize + y) * width as usize + region.loc.x as usize) * 4;
            let src = &rgba[from..from + region.size.w as usize * 4];
            for (d, s) in dst[y * stride..]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(src.as_chunks::<4>().0.iter())
            {
                d.copy_from_slice(&[s[2], s[1], s[0], 0xff]);
            }
        }
        true
    })
    .unwrap_or(false)
}

/// Draws or writes the copy and tells the client, damage in the region's own pixels. `pixels`
/// is the source read back, made for the first shm copy and kept for the others.
fn deliver<R: ReadBack, E: RenderElement<R>>(
    renderer: &mut R,
    capture: Capture,
    drawn: Drawn,
    elements: &[E],
    pixels: &mut Option<Result<Vec<u8>, String>>,
    damage: Option<Vec<Rectangle<i32, Buffer>>>,
    time: Duration,
) {
    let region = capture.region;
    let written = match get_dmabuf(&capture.buffer) {
        Ok(dmabuf) => renderer.draw_into(&mut dmabuf.clone(), drawn, region, elements),
        Err(_) => match pixels.get_or_insert_with(|| {
            renderer.read_back(drawn.size, drawn.scale, drawn.transform, elements)
        }) {
            Ok(rgba) if write_shm(&capture.buffer, rgba, drawn.size.w, region) => Ok(()),
            Ok(_) => Err("the shm buffer does not fit".into()),
            Err(err) => Err(err.clone()),
        },
    };
    if let Err(err) = written {
        tracing::warn!(%err, "screen capture");
        capture.reply.fail();
        return;
    }
    let damage = damage.map(|rects| {
        rects
            .into_iter()
            .filter_map(|r| r.intersection(region))
            .map(|r| {
                Rectangle::new(
                    (r.loc.x - region.loc.x, r.loc.y - region.loc.y).into(),
                    r.size,
                )
            })
            .collect()
    });
    capture.reply.ready(drawn.transform, damage, time);
}

impl Subline {
    pub fn capture(&mut self, capture: Capture) {
        if self.power.display_off {
            capture.reply.fail();
            return;
        }
        let output = match &capture.source {
            Source::Output(output) => Some(output.clone()),
            Source::Window(window) => self
                .display_showing(window)
                .or_else(|| self.main_output().cloned()),
        };
        self.captures.pending.push(capture);
        if let Some(output) = output {
            self.queue_redraw(&output);
        }
    }

    /// The copies `output`'s frame is to make: its own and every window's.
    pub fn captures_due(&mut self, output: &Output) -> Vec<Capture> {
        if self.captures.pending.is_empty() {
            return Vec::new();
        }
        let ours = |c: &Capture| match &c.source {
            Source::Output(o) => o == output,
            Source::Window(_) => true,
        };
        let (due, rest) = std::mem::take(&mut self.captures.pending)
            .into_iter()
            .partition(ours);
        self.captures.pending = rest;
        due
    }

    /// The screen went off: no frame comes to make the copies waiting for one.
    pub fn captures_fail_all(&mut self) {
        for capture in std::mem::take(&mut self.captures.pending) {
            capture.reply.fail();
        }
    }

    /// Copies of displays and windows that are gone fail, and what was seen of them is forgotten.
    pub fn captures_drop_gone(&mut self) {
        let known = |s: &Source| match s {
            Source::Output(o) => {
                self.displays.list.iter().any(|d| &d.output == o)
                    || self.displays.mirrors.iter().any(|m| &m.output == o)
            }
            Source::Window(w) => w.alive(),
        };
        let (keep, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.captures.pending)
            .into_iter()
            .partition(|c| known(&c.source));
        self.captures.pending = keep;
        self.captures.trackers.retain(|(_, s), _| known(s));
        for c in gone {
            c.reply.fail();
        }
    }

    /// The buffer size of a copy of `source` as it is now.
    pub fn capture_size(&self, source: &Source) -> Option<Size<i32, Buffer>> {
        match source {
            Source::Output(output) => output.current_mode().map(|m| (m.size.w, m.size.h).into()),
            Source::Window(window) => {
                let scale = self
                    .output_of(window)
                    .map_or(1.0, |o| o.current_scale().fractional_scale());
                let size = window
                    .geometry()
                    .size
                    .to_f64()
                    .to_physical(scale)
                    .to_i32_round::<i32>();
                (size.w > 0 && size.h > 0).then(|| (size.w, size.h).into())
            }
        }
    }

    /// Makes `captures` as things are drawn now on `output`; those that wait for damage and see
    /// none wait for the next frame.
    pub fn capture_with<R: ReadBack>(
        &mut self,
        renderer: &mut R,
        output: &Output,
        captures: Vec<Capture>,
    ) {
        let time = Duration::from(self.frames.clock.now());
        let (windows, ours): (Vec<_>, Vec<_>) = captures
            .into_iter()
            .partition(|c| matches!(c.source, Source::Window(_)));
        if !ours.is_empty() {
            self.capture_output(renderer, output, ours, time);
        }
        for capture in windows {
            self.capture_window(renderer, capture, time);
        }
    }

    fn capture_output<R: ReadBack>(
        &mut self,
        renderer: &mut R,
        output: &Output,
        captures: Vec<Capture>,
        time: Duration,
    ) {
        let (with, without): (Vec<_>, Vec<_>) = captures.into_iter().partition(|c| c.cursor);
        for (cursor, captures) in [(false, without), (true, with)] {
            if !captures.is_empty() {
                self.capture_output_drawn(
                    renderer,
                    output,
                    captures,
                    Rendition::Clean { cursor },
                    time,
                );
            }
        }
    }

    /// `captures` of `output`, all drawn as `rendition`.
    fn capture_output_drawn<R: ReadBack>(
        &mut self,
        renderer: &mut R,
        output: &Output,
        captures: Vec<Capture>,
        rendition: Rendition,
        time: Duration,
    ) {
        let Some(mode) = output.current_mode() else {
            captures.into_iter().for_each(|c| c.reply.fail());
            return;
        };
        let scale = output.current_scale().fractional_scale();
        let transform = output.current_transform();
        let elements = self.output_elements(renderer, output, scale, rendition);
        let geo = transform.transform_size(mode.size);
        let full = Rectangle::from_size((mode.size.w, mode.size.h).into());
        let mut pixels = None;
        for capture in captures {
            if !full.contains_rect(capture.region)
                || (matches!(capture.reply, Reply::Ext(..)) && capture.region != full)
            {
                capture.reply.resized(self.captures.constraints(full.size));
                continue;
            }
            let damage = match capture.damage {
                None => None,
                Some(key) => {
                    let tracker = self
                        .captures
                        .trackers
                        .entry((key, Source::Output(output.clone())))
                        .or_insert_with(|| OutputDamageTracker::from_output(output));
                    match tracker.damage_output(1, &elements) {
                        Ok((Some(damage), _)) => Some(
                            damage
                                .iter()
                                .map(|r| {
                                    buffer_rect(transform.invert().transform_rect_in(*r, &geo))
                                })
                                .collect(),
                        ),
                        Ok((None, _)) => {
                            self.captures.pending.push(capture);
                            continue;
                        }
                        Err(_) => {
                            capture.reply.fail();
                            continue;
                        }
                    }
                }
            };
            deliver(
                renderer,
                capture,
                Drawn {
                    size: mode.size,
                    scale,
                    transform,
                },
                &elements,
                &mut pixels,
                damage,
                time,
            );
        }
    }

    fn capture_window<R: ReadBack>(&mut self, renderer: &mut R, capture: Capture, time: Duration) {
        let Source::Window(window) = capture.source.clone() else {
            return;
        };
        let Some(size) = self.capture_size(&capture.source) else {
            capture.reply.fail();
            return;
        };
        if capture.region != Rectangle::from_size(size) {
            capture.reply.resized(self.captures.constraints(size));
            return;
        }
        let scale = self
            .output_of(&window)
            .map_or(1.0, |o| o.current_scale().fractional_scale());
        let at = Point::<i32, Logical>::default() - window.geometry().loc;
        // Locked, the window is not to be seen: its copies come blank, as its display shows it.
        let elements: Vec<WaylandSurfaceRenderElement<R>> = if self.lock.locked() {
            Vec::new()
        } else {
            window.render_elements(
                renderer,
                at.to_physical_precise_round(scale),
                scale.into(),
                1.0,
            )
        };
        let physical: Size<i32, Physical> = (size.w, size.h).into();
        let damage = match capture.damage {
            None => None,
            Some(key) => {
                let tracker = self
                    .captures
                    .trackers
                    .entry((key, capture.source.clone()))
                    .or_insert_with(|| {
                        OutputDamageTracker::new(physical, scale, Transform::Normal)
                    });
                if *tracker.mode()
                    != (OutputModeSource::Static {
                        size: physical,
                        scale: scale.into(),
                        transform: Transform::Normal,
                    })
                {
                    *tracker = OutputDamageTracker::new(physical, scale, Transform::Normal);
                }
                match tracker.damage_output(1, &elements) {
                    Ok((Some(damage), _)) => Some(damage.iter().map(|r| buffer_rect(*r)).collect()),
                    Ok((None, _)) => {
                        self.captures.pending.push(capture);
                        return;
                    }
                    Err(_) => {
                        capture.reply.fail();
                        return;
                    }
                }
            }
        };
        deliver(
            renderer,
            capture,
            Drawn {
                size: physical,
                scale,
                transform: Transform::Normal,
            },
            &elements,
            &mut None,
            damage,
            time,
        );
    }
}
