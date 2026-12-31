//! macOS: H.264 made by the Mac's own video chip (VideoToolbox). The screen's
//! pictures go in as they come from ScreenCaptureKit, without a copy, and a
//! Retina-sized one takes a few milliseconds and hardly any processor time.
//! OpenH264 (video.rs) stays for computers where this doesn't start.

use objc2_core_foundation::{
    kCFBooleanFalse, kCFBooleanTrue, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString,
    CFType,
};
use objc2_core_media::{
    kCMTimeInvalid, kCMVideoCodecType_H264, CMSampleBuffer, CMTime,
    CMVideoFormatDescriptionGetH264ParameterSetAtIndex,
};
use objc2_core_video::CVPixelBuffer;
use objc2_video_toolbox::{
    kVTCompressionPropertyKey_AllowFrameReordering, kVTCompressionPropertyKey_AverageBitRate,
    kVTCompressionPropertyKey_ExpectedFrameRate, kVTCompressionPropertyKey_MaxKeyFrameInterval,
    kVTCompressionPropertyKey_ProfileLevel, kVTCompressionPropertyKey_RealTime,
    kVTEncodeFrameOptionKey_ForceKeyFrame, kVTProfileLevel_H264_ConstrainedBaseline_AutoLevel,
    kVTVideoEncoderSpecification_EnableLowLatencyRateControl,
    kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder, VTCompressionSession,
    VTEncodeInfoFlags, VTSessionSetProperty,
};
use std::ffi::c_void;
use std::ptr::{null_mut, NonNull};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

const START: [u8; 4] = [0, 0, 0, 1];

type Made = Result<Vec<u8>, String>;

pub struct Hardware {
    session: CFRetained<VTCompressionSession>,
    rx: Receiver<Made>,
    /// Where the callback puts what it made; freed after the session.
    tx: *mut Sender<Made>,
    pub size: (u32, u32),
}

impl Hardware {
    pub fn new(size: (u32, u32), fps: u32, bps: u32) -> Result<Hardware, String> {
        let (tx, rx) = mpsc::channel();
        let tx = Box::into_raw(Box::new(tx));
        // SAFETY: `tx` lives until the session is invalidated (Drop); the
        // dictionary's keys and values are what these keys take.
        let made = unsafe {
            let on: &CFBoolean = kCFBooleanTrue.ok_or("no CFBoolean")?;
            let spec = CFDictionary::<CFString, CFType>::from_slices(
                &[
                    kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder,
                    kVTVideoEncoderSpecification_EnableLowLatencyRateControl,
                ],
                &[on.as_ref(), on.as_ref()],
            );
            let mut out = null_mut();
            let code = VTCompressionSession::create(
                None,
                size.0 as i32,
                size.1 as i32,
                kCMVideoCodecType_H264,
                Some(spec.as_opaque()),
                None,
                None,
                Some(done),
                tx.cast(),
                NonNull::from(&mut out),
            );
            match NonNull::new(out) {
                Some(s) if code == 0 => Ok(CFRetained::from_raw(s)),
                _ => Err(format!("the video chip didn't start (code {code})")),
            }
        };
        let session = match made {
            Ok(s) => s,
            Err(e) => {
                // SAFETY: made above; no session exists that could use it.
                drop(unsafe { Box::from_raw(tx) });
                return Err(e);
            }
        };
        let me = Hardware {
            session,
            rx,
            tx,
            size,
        };
        // SAFETY: Apple's constants, each with the type its key takes.
        unsafe {
            let on: &CFBoolean = kCFBooleanTrue.ok_or("no CFBoolean")?;
            let off: &CFBoolean = kCFBooleanFalse.ok_or("no CFBoolean")?;
            me.set(kVTCompressionPropertyKey_RealTime, on.as_ref())?;
            me.set(kVTCompressionPropertyKey_AllowFrameReordering, off.as_ref())?;
            me.set(
                kVTCompressionPropertyKey_ProfileLevel,
                kVTProfileLevel_H264_ConstrainedBaseline_AutoLevel.as_ref(),
            )?;
            me.set(
                kVTCompressionPropertyKey_ExpectedFrameRate,
                CFNumber::new_i32(fps as i32).as_ref(),
            )?;
            // Full pictures come on request (a new device, lost packets).
            me.set(
                kVTCompressionPropertyKey_MaxKeyFrameInterval,
                CFNumber::new_i32(i32::MAX).as_ref(),
            )?;
        }
        me.set_bitrate(bps)?;
        Ok(me)
    }

    fn set(&self, key: &CFString, value: &CFType) -> Result<(), String> {
        // SAFETY: a live session; the callers pair keys with their types.
        let code = unsafe { VTSessionSetProperty(self.session.as_ref(), key, Some(value)) };
        if code == 0 {
            Ok(())
        } else {
            Err(format!("the video chip refused {key} (code {code})"))
        }
    }

    pub fn set_bitrate(&self, bps: u32) -> Result<(), String> {
        let bps = i32::try_from(bps).map_err(|_| "bitrate out of range")?;
        // SAFETY: an Apple constant.
        let key = unsafe { kVTCompressionPropertyKey_AverageBitRate };
        self.set(key, CFNumber::new_i32(bps).as_ref())
    }

    /// One picture as Annex B. Empty: the encoder skipped it to stay within
    /// the bitrate. `micros` must grow with every call.
    pub fn encode(&self, picture: &CVPixelBuffer, key: bool, micros: i64) -> Made {
        // SAFETY: the picture is only read, and has been by the time this returns.
        let code = unsafe {
            let options = if key {
                kCFBooleanTrue.map(|on| {
                    CFDictionary::<CFString, CFType>::from_slices(
                        &[kVTEncodeFrameOptionKey_ForceKeyFrame],
                        &[on.as_ref()],
                    )
                })
            } else {
                None
            };
            let at = CMTime::new(micros, 1_000_000);
            let code = self.session.encode_frame(
                picture,
                at,
                kCMTimeInvalid,
                options.as_ref().map(|o| o.as_opaque()),
                null_mut(),
                null_mut(),
            );
            if code == 0 {
                self.session.complete_frames(at)
            } else {
                code
            }
        };
        if code != 0 {
            return Err(format!("the video chip stopped (code {code})"));
        }
        self.rx
            .recv_timeout(Duration::from_secs(1))
            .map_err(|_| "no answer from the video chip".to_string())?
    }
}

impl Drop for Hardware {
    fn drop(&mut self) {
        // SAFETY: after invalidate the callback isn't called any more, so the
        // sender it used can go.
        unsafe {
            self.session.invalidate();
            drop(Box::from_raw(self.tx));
        }
    }
}

/// VideoToolbox has made (or skipped) a picture; called on its own thread.
unsafe extern "C-unwind" fn done(
    tx: *mut c_void,
    _frame: *mut c_void,
    code: i32,
    _flags: VTEncodeInfoFlags,
    sample: *mut CMSampleBuffer,
) {
    let tx = &*tx.cast::<Sender<Made>>();
    let made = match (code, sample.as_ref()) {
        (0, Some(s)) => annex_b(s),
        (0, None) => Ok(Vec::new()),
        _ => Err(format!("encoding failed (code {code})")),
    };
    let _ = tx.send(made);
}

unsafe fn annex_b(sample: &CMSampleBuffer) -> Made {
    let Some(block) = sample.data_buffer() else {
        return Ok(Vec::new());
    };
    let mut data = vec![0u8; block.data_length()];
    let Some(to) = NonNull::new(data.as_mut_ptr()) else {
        return Ok(Vec::new());
    };
    if data.is_empty() || block.copy_data_bytes(0, data.len(), to.cast()) != 0 {
        return Err("the encoded picture couldn't be read".into());
    }
    let mut heads = Vec::new();
    if let Some(format) = sample.format_description() {
        // The picture's settings (SPS and PPS) travel beside it.
        for i in 0..2 {
            let (mut p, mut n) = (std::ptr::null(), 0usize);
            let code = CMVideoFormatDescriptionGetH264ParameterSetAtIndex(
                &format,
                i,
                &mut p,
                &mut n,
                null_mut(),
                null_mut(),
            );
            if code == 0 && !p.is_null() {
                heads.push(std::slice::from_raw_parts(p, n).to_vec());
            }
        }
    }
    with_start_codes(&data, &heads)
}

/// Each unit's 4-byte length becomes a start code; a full picture gets the
/// settings a decoder needs in front of it.
fn with_start_codes(data: &[u8], heads: &[Vec<u8>]) -> Made {
    let mut out = Vec::with_capacity(data.len() + 64);
    let mut rest = data;
    let mut headed = false;
    while !rest.is_empty() {
        let (len, after) = rest
            .split_first_chunk::<4>()
            .ok_or("a broken encoded picture")?;
        let len = u32::from_be_bytes(*len) as usize;
        if len == 0 || len > after.len() {
            return Err("a broken encoded picture".into());
        }
        let (unit, next) = after.split_at(len);
        if unit[0] & 31 == 5 && !headed {
            for h in heads {
                out.extend_from_slice(&START);
                out.extend_from_slice(h);
            }
            headed = true;
        }
        out.extend_from_slice(&START);
        out.extend_from_slice(unit);
        rest = next;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_core_video::{
        CVPixelBufferCreate, CVPixelBufferGetBaseAddressOfPlane,
        CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
        CVPixelBufferUnlockBaseAddress,
    };

    #[test]
    fn lengths_become_start_codes() {
        let heads = [vec![0x67, 1], vec![0x68, 2]];
        let key = with_start_codes(&[0, 0, 0, 2, 0x65, 9, 0, 0, 0, 1, 0x65], &heads).unwrap();
        assert_eq!(
            key,
            [0, 0, 0, 1, 0x67, 1, 0, 0, 0, 1, 0x68, 2, 0, 0, 0, 1, 0x65, 9, 0, 0, 0, 1, 0x65]
        );
        let other = with_start_codes(&[0, 0, 0, 2, 0x41, 9], &heads).unwrap();
        assert_eq!(other, [0, 0, 0, 1, 0x41, 9]);
        assert!(with_start_codes(&[0, 0, 0, 9, 1], &heads).is_err());
        assert!(with_start_codes(&[0, 0], &heads).is_err());
    }

    /// A made-up moving picture (never the real screen), iPad-sized.
    fn picture(w: usize, h: usize, step: usize) -> CFRetained<CVPixelBuffer> {
        unsafe {
            let mut out = null_mut();
            let code = CVPixelBufferCreate(None, w, h, 0x3432_3076, None, NonNull::from(&mut out));
            assert_eq!(code, 0);
            let pb = CFRetained::from_raw(NonNull::new(out).unwrap());
            CVPixelBufferLockBaseAddress(&pb, CVPixelBufferLockFlags(0));
            for plane in 0..2 {
                let base = CVPixelBufferGetBaseAddressOfPlane(&pb, plane).cast::<u8>();
                let stride = CVPixelBufferGetBytesPerRowOfPlane(&pb, plane);
                for y in 0..h / (plane + 1) {
                    let row = std::slice::from_raw_parts_mut(base.add(y * stride), w);
                    for (x, p) in row.iter_mut().enumerate() {
                        *p = if plane == 1 {
                            128
                        } else if ((x + step * 8) / 24 + y / 16) % 3 == 0 {
                            40
                        } else {
                            220
                        };
                    }
                }
            }
            CVPixelBufferUnlockBaseAddress(&pb, CVPixelBufferLockFlags(0));
            pb
        }
    }

    /// Needs a real Mac: GitHub's virtual ones have no video chip.
    #[test]
    fn keeps_up_with_an_ipad() {
        let hw = match Hardware::new((2360, 1640), 60, 30_000_000) {
            Ok(h) => h,
            Err(e) => return eprintln!("skipped: {e}"),
        };
        let pictures: Vec<_> = (0..12).map(|i| picture(2360, 1640, i)).collect();
        let first = hw.encode(&pictures[0], true, 0).unwrap();
        assert_eq!(first[..4], START);
        assert_eq!(first[4] & 31, 7, "a full picture starts with its settings");
        let began = std::time::Instant::now();
        let (mut bytes, mut skipped) = (0, 0);
        for i in 1..=120 {
            let made = hw
                .encode(&pictures[i % 12], false, i as i64 * 16_667)
                .unwrap();
            bytes += made.len();
            skipped += usize::from(made.is_empty());
        }
        eprintln!(
            "{:.1} ms a picture, {} kbit/s at 60 fps, {skipped} skipped",
            began.elapsed().as_secs_f64() * 1000.0 / 120.0,
            bytes * 8 / 2 / 1000
        );
        hw.set_bitrate(5_000_000).unwrap();
        assert!(!hw.encode(&pictures[0], true, 9_000_000).unwrap().is_empty());
    }
}
