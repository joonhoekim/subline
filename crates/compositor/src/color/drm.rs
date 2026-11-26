//! A CRTC's colour properties: its CTM, gamma LUT and degamma LUT, found once and set as the
//! grade and a client's ramp ask. Setting one is a blocking commit of that property alone that
//! waits about a refresh, so while the colour fades it goes at most `SPACING` apart; the grade
//! it comes to rest at always goes.
//!
//! The CTM is never cleared, only set to the identity: msm makes a full modeset (the screen
//! blinks) when a CRTC's CTM goes between none and some, and none of it between blobs.

use std::{
    os::fd::AsFd,
    time::{Duration, Instant},
};

use smithay::reexports::drm::control::{Device, crtc, property};
use subline_color::{Grade, Matrix};

use super::{Curve, Hardware, Path};

const SPACING: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, PartialEq)]
struct Sent {
    ctm: Option<Matrix>,
    lut: Option<Vec<u16>>,
    degamma: Option<Vec<u16>>,
}

pub struct Crtc {
    crtc: crtc::Handle,
    ctm: Option<property::Handle>,
    lut: Option<(property::Handle, u32)>,
    degamma: Option<(property::Handle, u32)>,
    sent: Option<Sent>,
    blobs: [Option<u64>; 3],
    at: Option<Instant>,
}

impl Crtc {
    /// Found, with an identity CTM already set so the first modeset turns the screen on with one.
    pub fn new(drm: &(impl Device + AsFd), crtc: crtc::Handle) -> Self {
        let mut found = Self {
            crtc,
            ctm: None,
            lut: None,
            degamma: None,
            sent: None,
            blobs: [None; 3],
            at: None,
        };
        let Ok(props) = drm.get_properties(crtc) else {
            return found;
        };
        let (mut lut_size, mut degamma_size) = (None, None);
        let (mut lut, mut degamma) = (None, None);
        for (prop, value) in props {
            let Ok(info) = drm.get_property(prop) else {
                continue;
            };
            match info.name().to_str() {
                Ok("CTM") if matches!(info.value_type(), property::ValueType::Blob) => {
                    found.ctm = Some(prop)
                }
                Ok("GAMMA_LUT") if matches!(info.value_type(), property::ValueType::Blob) => {
                    lut = Some(prop)
                }
                Ok("GAMMA_LUT_SIZE") => lut_size = u32::try_from(value).ok().filter(|n| *n >= 2),
                Ok("DEGAMMA_LUT") if matches!(info.value_type(), property::ValueType::Blob) => {
                    degamma = Some(prop)
                }
                Ok("DEGAMMA_LUT_SIZE") => {
                    degamma_size = u32::try_from(value).ok().filter(|n| *n >= 2)
                }
                _ => {}
            }
        }
        found.lut = lut.zip(lut_size);
        found.degamma = degamma.zip(degamma_size);
        tracing::info!(?crtc, ctm = found.ctm.is_some(), lut = ?found.lut.map(|l| l.1), degamma = ?found.degamma.map(|l| l.1), "colour properties");
        if let Some(prop) = found.ctm {
            found.blobs[0] = found.set(
                drm,
                prop,
                Some(bytes_of(&Matrix::IDENTITY.ctm())),
                None,
                "CTM",
            );
        }
        found
    }

    pub fn hardware(&self) -> Hardware {
        Hardware {
            ctm: self.ctm.is_some(),
            lut: self.lut.map(|l| l.1),
            degamma: self.degamma.map(|l| l.1),
        }
    }

    /// The session is back: what the CRTC holds is not known (another DRM master may have cleared
    /// the CTM), so the next `apply` sends it all again.
    pub fn forget(&mut self) {
        self.sent = None;
    }

    /// Sends what `grade` and the client's `ramp` ask of the CRTC; `moving` while it fades.
    pub fn apply(
        &mut self,
        drm: &(impl Device + AsFd),
        grade: &Grade,
        ramp: Option<&[u16]>,
        moving: bool,
        now: Instant,
    ) -> Path {
        let hardware = self.hardware();
        let path = hardware.path(grade);
        let ctm = self.ctm.map(|_| {
            if path == Path::Ctm {
                grade.matrix
            } else {
                Matrix::IDENTITY
            }
        });
        let curve = hardware.curve(grade);
        let lut = self.lut.and_then(|(_, size)| {
            let gains = if path == Path::Lut {
                grade.matrix.gains()
            } else {
                [1.0; 3]
            };
            let level = if curve == Curve::Lut {
                grade.white
            } else {
                1.0
            };
            (path == Path::Lut || curve == Curve::Lut || ramp.is_some())
                .then(|| subline_color::lut(size as usize, gains, ramp, level))
        });
        let degamma = self
            .degamma
            .filter(|_| curve == Curve::Degamma)
            .map(|(_, size)| subline_color::degamma(size as usize, grade.white));
        let want = Sent { ctm, lut, degamma };
        if self.sent.as_ref() == Some(&want)
            || (moving && self.at.is_some_and(|at| now.duration_since(at) < SPACING))
        {
            return path;
        }
        let (ctm_changed, lut_changed, degamma_changed) = match &self.sent {
            Some(sent) => (
                sent.ctm != want.ctm,
                sent.lut != want.lut,
                sent.degamma != want.degamma,
            ),
            None => (true, true, true),
        };
        if ctm_changed && let Some(prop) = self.ctm {
            let blob = want.ctm.map(|m| m.ctm());
            self.blobs[0] = self.set(
                drm,
                prop,
                blob.as_ref().map(|c| bytes_of(c)),
                self.blobs[0],
                "CTM",
            );
        }
        if lut_changed && let Some((prop, _)) = self.lut {
            let entries: Option<Vec<u16>> = want.lut.as_ref().map(|lut| {
                let n = lut.len() / 3;
                (0..n)
                    .flat_map(|i| [lut[i], lut[n + i], lut[2 * n + i], 0])
                    .collect()
            });
            self.blobs[1] = self.set(
                drm,
                prop,
                entries.as_deref().map(bytes_of_slice),
                self.blobs[1],
                "GAMMA_LUT",
            );
        }
        if degamma_changed && let Some((prop, _)) = self.degamma {
            let entries: Option<Vec<u16>> = want
                .degamma
                .as_ref()
                .map(|lut| lut.iter().flat_map(|v| [*v, *v, *v, 0]).collect());
            self.blobs[2] = self.set(
                drm,
                prop,
                entries.as_deref().map(bytes_of_slice),
                self.blobs[2],
                "DEGAMMA_LUT",
            );
        }
        self.sent = Some(want);
        self.at = Some(now);
        path
    }

    /// `prop` set to a new blob of `data` (none: 0); the blob it held before goes. The blob in
    /// use comes back.
    fn set(
        &self,
        drm: &(impl Device + AsFd),
        prop: property::Handle,
        data: Option<&[u8]>,
        old: Option<u64>,
        name: &str,
    ) -> Option<u64> {
        let started = Instant::now();
        let blob = match data {
            Some(data) => {
                let mut data = data.to_vec();
                match drm_ffi::mode::create_property_blob(drm.as_fd(), &mut data) {
                    Ok(b) => Some(u64::from(b.blob_id)),
                    Err(err) => {
                        tracing::warn!(%err, name, "colour: no blob");
                        return old;
                    }
                }
            }
            None => None,
        };
        if let Err(err) = drm.set_property(
            self.crtc,
            prop,
            property::Value::Blob(blob.unwrap_or(0)).into(),
        ) {
            tracing::warn!(%err, name, "colour: not set");
            if let Some(b) = blob {
                let _ = drm.destroy_property_blob(b);
            }
            return old;
        }
        tracing::debug!(
            name,
            took_us = started.elapsed().as_micros() as u64,
            "colour set"
        );
        if let Some(b) = old {
            let _ = drm.destroy_property_blob(b);
        }
        blob
    }
}

fn bytes_of(ctm: &[u64; 9]) -> &[u8] {
    // Safety: u64s are plain bytes, and the slice covers exactly the array.
    unsafe { std::slice::from_raw_parts(ctm.as_ptr().cast(), std::mem::size_of_val(ctm)) }
}

fn bytes_of_slice(entries: &[u16]) -> &[u8] {
    // Safety: u16s are plain bytes, and the slice covers exactly them.
    unsafe { std::slice::from_raw_parts(entries.as_ptr().cast(), std::mem::size_of_val(entries)) }
}
