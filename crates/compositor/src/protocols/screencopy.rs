//! wlr-screencopy-unstable-v1: grim, wf-recorder, xdg-desktop-portal-wlr and shells' wallpaper
//! blur copy a display through it. Copies are shm, or dmabufs under GLES, made at the display's
//! next frame (`capture.rs`). Shaped after niri's.

use std::sync::atomic::{AtomicBool, Ordering};

use smithay::{
    output::Output,
    reexports::{
        wayland_protocols_wlr::screencopy::v1::server::{
            zwlr_screencopy_frame_v1::{self, ZwlrScreencopyFrameV1},
            zwlr_screencopy_manager_v1::{self, ZwlrScreencopyManagerV1},
        },
        wayland_server::{
            Client, DataInit, DisplayHandle, New, Resource, backend::ClientId, protocol::wl_shm,
        },
    },
    utils::{Buffer, Logical, Point, Rectangle, Size},
    wayland::{Dispatch2, GlobalDispatch2},
};

use crate::{
    capture::{Capture, Reply, Source, buffer_rect},
    state::Subline,
};

pub const VERSION: u32 = 3;

pub struct ScreencopyGlobal;

/// A manager's number in `Captures`, for what its copies with damage saw.
pub struct ManagerData(u64);

pub enum FrameData {
    Failed,
    Pending {
        output: Output,
        region: Rectangle<i32, Buffer>,
        manager: u64,
        cursor: bool,
        copied: AtomicBool,
    },
}

pub fn init(dh: &DisplayHandle) {
    dh.create_global::<Subline, ZwlrScreencopyManagerV1, _>(VERSION, ScreencopyGlobal);
}

impl GlobalDispatch2<ZwlrScreencopyManagerV1, Subline> for ScreencopyGlobal {
    fn bind(
        &self,
        state: &mut Subline,
        _: &DisplayHandle,
        _: &Client,
        manager: New<ZwlrScreencopyManagerV1>,
        data_init: &mut DataInit<'_, Subline>,
    ) {
        data_init.init(manager, ManagerData(state.captures.key()));
    }

    fn can_view(&self, client: &Client) -> bool {
        super::unrestricted(client)
    }
}

/// `rect` (logical, from the display's corner) as a region of its buffer, or none if it misses.
fn region(
    output: &Output,
    rect: Option<Rectangle<i32, Logical>>,
) -> Option<Rectangle<i32, Buffer>> {
    let mode = output.current_mode()?.size;
    let transform = output.current_transform();
    let geo = transform.transform_size(mode);
    let Some(rect) = rect else {
        return Some(Rectangle::from_size((mode.w, mode.h).into()));
    };
    let physical = rect
        .to_f64()
        .to_physical(output.current_scale().fractional_scale())
        .to_i32_round();
    let clamped = physical.intersection(Rectangle::from_size(geo))?;
    Some(buffer_rect(
        transform.invert().transform_rect_in(clamped, &geo),
    ))
}

impl Dispatch2<ZwlrScreencopyManagerV1, Subline> for ManagerData {
    fn request(
        &self,
        state: &mut Subline,
        _: &Client,
        _: &ZwlrScreencopyManagerV1,
        request: zwlr_screencopy_manager_v1::Request,
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, Subline>,
    ) {
        let (frame, output, cursor, rect) = match request {
            zwlr_screencopy_manager_v1::Request::CaptureOutput {
                frame,
                overlay_cursor,
                output,
            } => (frame, output, overlay_cursor != 0, None),
            zwlr_screencopy_manager_v1::Request::CaptureOutputRegion {
                frame,
                overlay_cursor,
                output,
                x,
                y,
                width,
                height,
            } => (
                frame,
                output,
                overlay_cursor != 0,
                Some(Rectangle::new(
                    Point::from((x, y)),
                    Size::from((width, height)),
                )),
            ),
            _ => return,
        };
        let empty = rect.is_some_and(|r| r.size.w <= 0 || r.size.h <= 0);
        let found = Output::from_resource(&output)
            .filter(|_| !empty)
            .and_then(|o| Some((region(&o, rect)?, o)));
        let Some((region, output)) = found.filter(|(r, _)| r.size.w > 0 && r.size.h > 0) else {
            data_init.init(frame, FrameData::Failed).failed();
            return;
        };
        let frame = data_init.init(
            frame,
            FrameData::Pending {
                output,
                region,
                manager: self.0,
                cursor,
                copied: AtomicBool::new(false),
            },
        );
        let (w, h) = (region.size.w as u32, region.size.h as u32);
        frame.buffer(wl_shm::Format::Xrgb8888, w, h, w * 4);
        if frame.version() >= 3 {
            if let Some(format) = state.captures.dma_format() {
                frame.linux_dmabuf(format as u32, w, h);
            }
            frame.buffer_done();
        }
    }

    fn destroyed(&self, state: &mut Subline, _: ClientId, _: &ZwlrScreencopyManagerV1) {
        state.captures.forget(self.0);
    }
}

impl Dispatch2<ZwlrScreencopyFrameV1, Subline> for FrameData {
    fn request(
        &self,
        state: &mut Subline,
        _: &Client,
        frame: &ZwlrScreencopyFrameV1,
        request: zwlr_screencopy_frame_v1::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Subline>,
    ) {
        let (buffer, with_damage) = match request {
            zwlr_screencopy_frame_v1::Request::Copy { buffer } => (buffer, false),
            zwlr_screencopy_frame_v1::Request::CopyWithDamage { buffer } => (buffer, true),
            _ => return,
        };
        let Self::Pending {
            output,
            region,
            manager,
            cursor,
            copied,
        } = self
        else {
            return;
        };
        if copied.swap(true, Ordering::Relaxed) {
            frame.post_error(
                zwlr_screencopy_frame_v1::Error::AlreadyUsed,
                "copy was already requested",
            );
            return;
        }
        if !state.captures.fits(&buffer, region.size) {
            frame.post_error(
                zwlr_screencopy_frame_v1::Error::InvalidBuffer,
                "not a buffer of the size and format offered",
            );
            return;
        }
        state.capture(Capture {
            source: Source::Output(output.clone()),
            buffer,
            region: *region,
            damage: with_damage.then_some(*manager),
            cursor: *cursor,
            reply: Reply::Wlr(frame.clone()),
        });
    }

    fn destroyed(&self, state: &mut Subline, _: ClientId, frame: &ZwlrScreencopyFrameV1) {
        state.captures.abandon_wlr(frame);
    }
}
