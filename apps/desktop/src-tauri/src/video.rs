//! The picture: capture the main screen, shrink very large screens and encode
//! H.264 (the Mac's video chip, vtenc.rs; elsewhere Cisco's OpenH264 after
//! converting to YUV), then hand each frame to every connected receiver
//! (broadcast channel).
//!
//! One capture thread serves all receivers. It starts with the first one and
//! stops a few seconds after the last one leaves.

use crate::quality::Quality;
use crate::server::{PictureView, Telemetry};
use deskspan_transport::adapt::Adapt;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::broadcast;

// Frame rate, size and bitrate come from the picture settings (quality.rs).
/// The thread stops this long after the last receiver leaves.
const LINGER: Duration = Duration::from_secs(3);
/// When the screen stops moving, its last picture is sent this many times
/// more: each time sharper, or for the first time if it had to be skipped.
const SETTLE: u32 = 3;

/// One encoded picture (Annex B NAL units).
pub struct Frame {
    pub data: Arc<[u8]>,
    /// When it was captured.
    pub at: Instant,
    /// 90 kHz time since the stream started.
    pub rtp: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct VideoStatus {
    /// "idle", "preparing" (fetching the encoder), "streaming", "error"
    pub state: &'static str,
    pub width: u32,
    pub height: u32,
    /// Frames per second over the last second.
    pub fps: u32,
    pub error: Option<String>,
}

struct Inner {
    data_dir: PathBuf,
    /// The checked encoder library, once known.
    library: Option<PathBuf>,
    /// What the screens watching this report, and so how many bits to use.
    adapt: Adapt,
    target_kbps: u32,
    encoder: &'static str,
    status: VideoStatus,
}

#[derive(Clone)]
pub struct Video {
    /// The display to capture: None = the main screen (mirror), Some(id) =
    /// that display (an extend receiver's virtual display).
    target: Option<u32>,
    /// An extend device's own picture settings; None (the shared main
    /// screen) reads the default from Settings each time capture starts.
    quality: Option<Quality>,
    tx: broadcast::Sender<Arc<Frame>>,
    keyframe: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    inner: Arc<Mutex<Inner>>,
}

impl Video {
    /// The main screen (mirror), shared by every mirroring receiver.
    pub fn new(data_dir: PathBuf) -> Video {
        Video::for_target(data_dir, None, None)
    }

    /// One display by its ID (an extend receiver's own virtual display).
    pub fn for_display(data_dir: PathBuf, display_id: u32, quality: Quality) -> Video {
        Video::for_target(data_dir, Some(display_id), Some(quality))
    }

    fn for_target(data_dir: PathBuf, target: Option<u32>, quality: Option<Quality>) -> Video {
        let (tx, _) = broadcast::channel(4);
        Video {
            target,
            quality,
            tx,
            keyframe: Arc::new(AtomicBool::new(false)),
            running: Arc::new(AtomicBool::new(false)),
            inner: Arc::new(Mutex::new(Inner {
                data_dir,
                library: None,
                adapt: Adapt::default(),
                target_kbps: 0,
                encoder: SOFTWARE,
                status: VideoStatus {
                    state: "idle",
                    ..VideoStatus::default()
                },
            })),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn status(&self) -> VideoStatus {
        self.lock().status.clone()
    }

    /// What a receiver of this stream is being sent.
    pub fn view(&self) -> PictureView {
        let g = self.lock();
        PictureView {
            extend: self.target.is_some(),
            encoder: g.encoder,
            target_kbps: g.target_kbps,
        }
    }

    /// A receiver says how the picture is arriving (about once a second).
    pub fn report(&self, session: u64, stats: &Telemetry) {
        self.lock().adapt.report(session, stats, Instant::now());
    }

    pub fn gone(&self, session: u64) {
        self.lock().adapt.left(session);
    }

    fn set_state(&self, state: &'static str, error: Option<String>) {
        let mut g = self.lock();
        g.status.state = state;
        g.status.error = error;
    }

    /// The next frame will be a full picture (new receiver, lost packets).
    pub fn request_keyframe(&self) {
        self.keyframe.store(true, Ordering::Relaxed);
    }

    /// Frames from now on; starts capturing if nobody was watching.
    pub async fn subscribe(&self) -> Result<broadcast::Receiver<Arc<Frame>>, String> {
        let rx = self.tx.subscribe();
        self.request_keyframe();
        if self.running.load(Ordering::Acquire) {
            return Ok(rx);
        }
        let (library, data_dir) = {
            let g = self.lock();
            (g.library.clone(), g.data_dir.clone())
        };
        let library = match library {
            Some(l) => l,
            None => {
                self.set_state("preparing", None);
                match crate::h264lib::ensure(&data_dir).await {
                    Ok(l) => {
                        self.lock().library = Some(l.clone());
                        l
                    }
                    Err(e) => {
                        self.set_state("error", Some(e.clone()));
                        return Err(e);
                    }
                }
            }
        };
        // Another receiver may have started it meanwhile.
        if self.running.swap(true, Ordering::AcqRel) {
            return Ok(rx);
        }
        let me = self.clone();
        std::thread::Builder::new()
            .name("deskspan-video".into())
            .spawn(move || {
                let result = me.run(&library);
                me.running.store(false, Ordering::Release);
                match result {
                    Ok(()) => me.set_state("idle", None),
                    Err(e) => {
                        tracing::warn!("video stopped: {e}");
                        me.set_state("error", Some(e));
                    }
                }
            })
            .map_err(|e| {
                self.running.store(false, Ordering::Release);
                format!("cannot start the screen capture: {e}")
            })?;
        Ok(rx)
    }

    /// The capture + encode loop (own thread).
    fn run(&self, library: &std::path::Path) -> Result<(), String> {
        let quality = self.quality.unwrap_or_else(|| {
            let dir = self.lock().data_dir.clone();
            crate::settings::Settings::load(&dir).picture
        });
        let fps = quality.fps();
        let monitor = monitor_for(self.target)?;
        // The bitrate follows the stream's size (as it starts).
        let (sw, sh) = stream_size(&monitor, &quality).unwrap_or((1920, 1080));
        let bitrate = quality.bitrate(sw, sh);
        self.lock().target_kbps = bitrate / 1000;
        let mut encoder = Encode::new(library, quality, bitrate, (sw, sh))?;
        self.lock().encoder = encoder.name();
        tracing::info!(
            "video {:?}: {sw}x{sh} up to {fps} fps, {} kbit/s, battery saver {}, {}",
            self.target,
            bitrate / 1000,
            quality.saver,
            encoder.name()
        );
        let mut source = Source::open(&monitor, &quality);
        self.set_state("streaming", None);

        let start = Instant::now();
        let frame_time = Duration::from_secs(1) / fps;
        let mut alone_since: Option<Instant> = None;
        // The newest picture: repeated when a full picture is needed while the
        // screen is still.
        let mut last: Option<Shot> = None;
        let mut settle = 0;
        // Time only goes forward for the encoder and the receivers.
        let mut micros = 0u64;
        // What the encoder was last told, and the size it was told for (it
        // starts over with the full bitrate when the size changes).
        let mut told = (bitrate, None);
        let mut counted = 0u32;
        let mut count_from = Instant::now();
        let mut logged = Instant::now();
        loop {
            let began = Instant::now();
            if self.tx.receiver_count() == 0 {
                let t = *alone_since.get_or_insert(began);
                if t.elapsed() > LINGER {
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            alone_since = None;

            // Once a second: the counter, the log line, the display's size.
            if count_from.elapsed() >= Duration::from_secs(1) {
                let fps = counted;
                if let Some(shot) = last.as_ref() {
                    let mut g = self.lock();
                    g.status.fps = fps;
                    g.status.width = shot.w;
                    g.status.height = shot.h;
                }
                if logged.elapsed() >= Duration::from_secs(5) {
                    tracing::info!("video {:?}: {fps} fps", self.target);
                    logged = Instant::now();
                }
                counted = 0;
                count_from = Instant::now();
                // The display may have changed size (receiver went full screen).
                source.follow_size(&monitor, &quality);
            }

            let fresh = source.next(&monitor, &quality)?;
            let want_key = self.keyframe.swap(false, Ordering::Relaxed);
            let mut at = Instant::now();
            match fresh {
                Some(shot) => {
                    at = shot.at;
                    settle = SETTLE;
                    last = Some(shot);
                }
                None if want_key => {}
                // Nothing changed.
                None if settle > 0 && encoder.cheap() => settle -= 1,
                None => continue,
            }
            let Some(shot) = last.as_ref() else {
                continue;
            };
            let (w, h) = (shot.w, shot.h);
            if w == 0 || h == 0 {
                return Err("the screen reported no size".into());
            }
            micros = (micros + 1).max(at.saturating_duration_since(start).as_micros() as u64);
            let data = encoder.encode(shot, want_key, micros)?;
            self.lock().encoder = encoder.name();
            if told.1 != Some((w, h)) {
                told = (bitrate, Some((w, h)));
            }
            let target = self.lock().adapt.target(bitrate, began);
            // Small steps aren't worth bothering the encoder with.
            if target.abs_diff(told.0) > bitrate / 50 || (target == bitrate && told.0 != bitrate) {
                match encoder.set_bitrate(target) {
                    Ok(()) => {
                        if target < told.0 {
                            tracing::info!(
                                "video {:?}: the network is slow, {} kbit/s",
                                self.target,
                                target / 1000
                            );
                        }
                        self.lock().target_kbps = target / 1000;
                    }
                    Err(e) => tracing::warn!("{e}"),
                }
                told.0 = target;
            }
            if data.is_empty() && want_key {
                // Skipped to save bits, but somebody can't see without it.
                self.request_keyframe();
            }
            if !data.is_empty() {
                let frame = Frame {
                    data: data.into(),
                    at,
                    rtp: micros * 9 / 100,
                };
                // No receivers left between the check and now: fine.
                let _ = self.tx.send(Arc::new(frame));
            }
            counted += 1;

            if !source.pushes() {
                if let Some(rest) = frame_time.checked_sub(began.elapsed()) {
                    std::thread::sleep(rest);
                }
            }
        }
    }
}

const SOFTWARE: &str = "OpenH264 (software)";

/// One picture of the screen and when it was taken.
struct Shot {
    pixels: Pixels,
    w: u32,
    h: u32,
    at: Instant,
}

enum Pixels {
    I420(Vec<u8>),
    #[cfg(target_os = "macos")]
    Native(crate::scstream::Picture),
}

/// The encoder in use: the Mac's video chip where there is one, else OpenH264
/// (started when it is first needed).
struct Encode {
    library: PathBuf,
    quality: Quality,
    bitrate: u32,
    soft: Option<openh264::encoder::Encoder>,
    #[cfg(target_os = "macos")]
    hard: Option<crate::vtenc::Hardware>,
}

impl Encode {
    fn new(
        library: &std::path::Path,
        quality: Quality,
        bitrate: u32,
        _size: (u32, u32),
    ) -> Result<Encode, String> {
        let mut me = Encode {
            library: library.to_path_buf(),
            quality,
            bitrate,
            soft: None,
            #[cfg(target_os = "macos")]
            hard: None,
        };
        #[cfg(target_os = "macos")]
        if crate::sck::available() {
            match crate::vtenc::Hardware::new(_size, quality.fps(), bitrate) {
                Ok(h) => me.hard = Some(h),
                Err(e) => tracing::warn!("{e}; encoding in software"),
            }
        }
        if me.name() == SOFTWARE {
            me.soft = Some(me.start_software()?);
        }
        Ok(me)
    }

    fn name(&self) -> &'static str {
        #[cfg(target_os = "macos")]
        if self.hard.is_some() {
            return "VideoToolbox (video chip)";
        }
        SOFTWARE
    }

    /// Sending a still picture again costs next to nothing.
    fn cheap(&self) -> bool {
        self.name() != SOFTWARE
    }

    fn start_software(&self) -> Result<openh264::encoder::Encoder, String> {
        use openh264::encoder::{
            BitRate, Encoder, EncoderConfig, FrameRate, IntraFramePeriod, Profile, RateControlMode,
            UsageType,
        };
        let api = crate::h264lib::load(&self.library)?;
        let fps = self.quality.fps();
        // Several cores: a Retina-sized frame is a lot for one (fewer when
        // saving battery).
        let cores = if self.quality.saver { 2 } else { 4 };
        let threads = std::thread::available_parallelism()
            .map(|n| n.get().min(cores))
            .unwrap_or(2) as u16;
        let config = EncoderConfig::new()
            .usage_type(UsageType::ScreenContentRealTime)
            .profile(Profile::Baseline)
            .rate_control_mode(RateControlMode::Bitrate)
            .bitrate(BitRate::from_bps(self.bitrate))
            .max_frame_rate(FrameRate::from_hz(fps as f32))
            .intra_frame_period(IntraFramePeriod::from_num_frames(fps * 10))
            .num_threads(threads);
        Encoder::with_api_config(api, config)
            .map_err(|e| format!("the H.264 encoder didn't start: {e}"))
    }

    /// Annex B; empty if the encoder skipped this picture.
    fn encode(&mut self, shot: &Shot, key: bool, _micros: u64) -> Result<Vec<u8>, String> {
        #[cfg(target_os = "macos")]
        if let Pixels::Native(p) = &shot.pixels {
            if let Some(data) = self.encode_native(p, key, _micros) {
                return Ok(data);
            }
        }
        match &shot.pixels {
            Pixels::I420(yuv) => self.encode_i420(yuv, shot.w, shot.h, key),
            #[cfg(target_os = "macos")]
            Pixels::Native(p) => {
                let yuv = crate::scstream::to_i420(p).ok_or("the picture couldn't be read")?;
                self.encode_i420(&yuv.data, yuv.w, yuv.h, key)
            }
        }
    }

    /// None: the video chip can't (any more), use OpenH264.
    #[cfg(target_os = "macos")]
    fn encode_native(
        &mut self,
        p: &crate::scstream::Picture,
        key: bool,
        micros: u64,
    ) -> Option<Vec<u8>> {
        let size = (p.w, p.h);
        let hard = self.hard.as_ref()?;
        let error = if hard.size == size {
            match hard.encode(&p.buffer, key, micros as i64) {
                Ok(data) => return Some(data),
                Err(e) => Some(e),
            }
        } else {
            None
        };
        if let Some(e) = &error {
            // Sleep and other apps can take the chip away: start it again.
            tracing::warn!("{e}; starting it again");
        }
        self.hard = None;
        let again = crate::vtenc::Hardware::new(size, self.quality.fps(), self.bitrate)
            .and_then(|h| Ok((h.encode(&p.buffer, true, micros as i64)?, h)));
        match again {
            Ok((data, h)) => {
                self.hard = Some(h);
                Some(data)
            }
            Err(e) => {
                tracing::warn!("{e}; encoding in software");
                None
            }
        }
    }

    fn encode_i420(&mut self, yuv: &[u8], w: u32, h: u32, key: bool) -> Result<Vec<u8>, String> {
        use openh264::formats::YUVSlices;
        if self.soft.is_none() {
            self.soft = Some(self.start_software()?);
        }
        let encoder = self.soft.as_mut().ok_or("no encoder")?;
        let (wu, hu) = (w as usize, h as usize);
        let (y, uv) = yuv.split_at(wu * hu);
        let (u, v) = uv.split_at(wu * hu / 4);
        let slices = YUVSlices::new((y, u, v), (wu, hu), (wu, wu / 2, wu / 2));
        if key {
            encoder.force_intra_frame();
        }
        let bits = encoder
            .encode(&slices)
            .map_err(|e| format!("encoding failed: {e}"))?;
        Ok(bits.to_vec())
    }

    fn set_bitrate(&mut self, bps: u32) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        if let Some(h) = &self.hard {
            return h.set_bitrate(bps);
        }
        match &mut self.soft {
            Some(s) => set_bitrate(s, bps),
            None => Ok(()),
        }
    }
}

/// Change the bitrate of a running encoder (never above the one it started
/// with, which is also its limit).
fn set_bitrate(encoder: &mut openh264::encoder::Encoder, bps: u32) -> Result<(), String> {
    use openh264_sys2::{SBitrateInfo, ENCODER_OPTION_BITRATE, SPATIAL_LAYER_ALL};
    let mut info = SBitrateInfo {
        iLayer: SPATIAL_LAYER_ALL,
        iBitrate: i32::try_from(bps).map_err(|_| "bitrate out of range")?,
    };
    // SAFETY: the encoder has encoded a picture, so it is set up; this option
    // takes a pointer to an SBitrateInfo, which outlives the call.
    let code = unsafe {
        encoder
            .raw_api()
            .set_option(ENCODER_OPTION_BITRATE, (&raw mut info).cast())
    };
    if code == 0 {
        Ok(())
    } else {
        Err(format!(
            "the encoder didn't take a new bitrate (code {code})"
        ))
    }
}

/// Where pictures come from. macOS 14+: a continuous ScreenCaptureKit
/// stream (frames pushed when the screen changes); Windows the same through
/// Windows.Graphics.Capture. Otherwise, and if the stream can't start: one
/// screenshot per frame.
enum Source {
    Grab,
    #[cfg(target_os = "macos")]
    Stream {
        capture: crate::scstream::Capture,
        size: (u32, u32),
    },
    #[cfg(windows)]
    Stream(crate::wgcap::Capture),
}

impl Source {
    fn open(_monitor: &xcap::Monitor, _quality: &Quality) -> Source {
        #[cfg(target_os = "macos")]
        if crate::sck::available() {
            let started = stream_size(_monitor, _quality).and_then(|(w, h)| {
                let id = _monitor.id().map_err(|e| format!("screen id: {e}"))?;
                crate::scstream::Capture::start(id, w, h, _quality.fps()).map(|c| (c, (w, h)))
            });
            match started {
                Ok((capture, size)) => {
                    tracing::info!("screen stream {}x{} started", size.0, size.1);
                    return Source::Stream { capture, size };
                }
                Err(e) => tracing::warn!("{e}; using screenshots instead"),
            }
        }
        #[cfg(windows)]
        match _monitor
            .id()
            .map_err(|e| format!("screen id: {e}"))
            .and_then(|id| crate::wgcap::Capture::start(id, _quality.fps()))
        {
            Ok(c) => return Source::Stream(c),
            Err(e) => tracing::warn!("{e}; using screenshots instead"),
        }
        Source::Grab
    }

    /// The next picture as I420, or None if the screen hasn't changed.
    fn next(&mut self, monitor: &xcap::Monitor, quality: &Quality) -> Result<Option<Shot>, String> {
        match self {
            Source::Grab => {
                let at = Instant::now();
                let (rgba, sw, sh) = grab(monitor, quality)?;
                let (yuv, w, h) = rgba_to_i420(&rgba, sw, sh, quality.shrink(sw));
                Ok(Some(Shot {
                    pixels: Pixels::I420(yuv),
                    w,
                    h,
                    at,
                }))
            }
            #[cfg(target_os = "macos")]
            Source::Stream { capture, .. } => {
                Ok(capture.next(Duration::from_millis(100)).map(|p| Shot {
                    w: p.w,
                    h: p.h,
                    at: p.at,
                    pixels: Pixels::Native(p),
                }))
            }
            #[cfg(windows)]
            Source::Stream(capture) => {
                let Some((rgba, sw, sh, at)) = capture.next(Duration::from_millis(100))? else {
                    return Ok(None);
                };
                let (yuv, w, h) = rgba_to_i420(&rgba, sw, sh, quality.shrink(sw));
                Ok(Some(Shot {
                    pixels: Pixels::I420(yuv),
                    w,
                    h,
                    at,
                }))
            }
        }
    }

    /// Frames arrive by themselves (no pacing needed).
    fn pushes(&self) -> bool {
        !matches!(self, Source::Grab)
    }

    /// Keep the stream at the display's current size.
    fn follow_size(&mut self, _monitor: &xcap::Monitor, _quality: &Quality) {
        #[cfg(target_os = "macos")]
        if let Source::Stream { capture, size } = self {
            if let Ok(now) = stream_size(_monitor, _quality) {
                if now != *size {
                    match capture.resize(now.0, now.1) {
                        Ok(()) => {
                            tracing::info!("screen stream now {}x{}", now.0, now.1);
                            *size = now;
                        }
                        Err(e) => tracing::warn!("{e}"),
                    }
                }
            }
        }
    }
}

/// The stream size for a display: its pixels, shrunk by a whole number
/// when wider than the picture settings allow.
fn stream_size(monitor: &xcap::Monitor, quality: &Quality) -> Result<(u32, u32), String> {
    // macOS reports points; elsewhere xcap's sizes are already pixels.
    let scale = if cfg!(target_os = "macos") {
        monitor.scale_factor().unwrap_or(1.0) as f64
    } else {
        1.0
    };
    let w = (monitor.width().map_err(|e| format!("screen size: {e}"))? as f64 * scale) as u32;
    let h = (monitor.height().map_err(|e| format!("screen size: {e}"))? as f64 * scale) as u32;
    let s = quality.shrink(w);
    Ok(((w / s) & !1, (h / s) & !1))
}

/// One picture of the screen as RGBA. macOS 14+: ScreenCaptureKit, asked
/// at the picture settings' size (xcap's older API returns nothing on macOS
/// 27); xcap elsewhere.
fn grab(monitor: &xcap::Monitor, _quality: &Quality) -> Result<(Vec<u8>, u32, u32), String> {
    #[cfg(target_os = "macos")]
    if crate::sck::available() {
        let id = monitor.id().map_err(|e| format!("screen id: {e}"))?;
        let (w, h) = stream_size(monitor, _quality)?;
        return crate::sck::capture_display(id, w, h);
    }
    let shot = monitor
        .capture_image()
        .map_err(|e| format!("cannot capture the screen: {e}"))?;
    let (w, h) = (shot.width(), shot.height());
    Ok((shot.into_raw(), w, h))
}

/// Does this display have a size yet? Waits up to ~5 s (see `monitor_for`).
pub fn has_size(display_id: u32) -> bool {
    monitor_for(Some(display_id)).is_ok()
}

/// The screen to capture: the main one (or the first), or the display with
/// this ID. A just-made virtual display can take a moment to be listed
/// and to get its size (macOS 13 reports 0×0 at first).
fn monitor_for(target: Option<u32>) -> Result<xcap::Monitor, String> {
    for attempt in 0..25 {
        let all = xcap::Monitor::all().map_err(|e| format!("cannot list the screens: {e}"))?;
        let found = match target {
            None => all
                .iter()
                .position(|m| m.is_primary().unwrap_or(false))
                .or(if all.is_empty() { None } else { Some(0) }),
            Some(id) => all.iter().position(|m| {
                m.id().ok() == Some(id) && m.width().unwrap_or(0) > 0 && m.height().unwrap_or(0) > 0
            }),
        };
        if let Some(i) = found {
            return all
                .into_iter()
                .nth(i)
                .ok_or_else(|| "no screen found".to_string());
        }
        if target.is_none() || attempt == 24 {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Err(match target {
        None => "no screen found".to_string(),
        Some(id) => format!(
            "the extra display ({id}) didn't get a size; if this computer mirrors its screens, turn mirroring off in Displays settings"
        ),
    })
}

/// RGBA pixels → I420 (BT.601, limited range), optionally shrunk by an
/// integer `scale` (each output pixel averages a scale×scale block). The
/// result's width and height are even, as H.264 needs.
pub fn rgba_to_i420(src: &[u8], sw: u32, sh: u32, scale: u32) -> (Vec<u8>, u32, u32) {
    let scale = scale.max(1);
    let w = (sw / scale) & !1;
    let h = (sh / scale) & !1;
    if w == 0 || h == 0 || src.len() < (sw * sh * 4) as usize {
        return (Vec::new(), 0, 0);
    }
    let (wu, hu) = (w as usize, h as usize);
    let mut out = vec![0u8; wu * hu * 3 / 2];
    let (y_plane, uv) = out.split_at_mut(wu * hu);
    let (u_plane, v_plane) = uv.split_at_mut(wu * hu / 4);
    let stride = sw as usize * 4;
    let s = scale as usize;
    let n = (s * s) as u32;

    // One output pixel: the average of its block.
    let rgb = |ox: usize, oy: usize| -> (i32, i32, i32) {
        let (mut r, mut g, mut b) = (0u32, 0u32, 0u32);
        for dy in 0..s {
            let row = (oy * s + dy) * stride;
            for dx in 0..s {
                let i = row + (ox * s + dx) * 4;
                r += src[i] as u32;
                g += src[i + 1] as u32;
                b += src[i + 2] as u32;
            }
        }
        ((r / n) as i32, (g / n) as i32, (b / n) as i32)
    };

    for cy in 0..hu / 2 {
        for cx in 0..wu / 2 {
            let (mut sr, mut sg, mut sb) = (0i32, 0i32, 0i32);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (x, y) = (cx * 2 + dx, cy * 2 + dy);
                let (r, g, b) = rgb(x, y);
                y_plane[y * wu + x] = (((66 * r + 129 * g + 25 * b + 128) >> 8) + 16) as u8;
                sr += r;
                sg += g;
                sb += b;
            }
            let (r, g, b) = (sr / 4, sg / 4, sb / 4);
            let ci = cy * (wu / 2) + cx;
            u_plane[ci] = (((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128).clamp(0, 255) as u8;
            v_plane[ci] = (((112 * r - 94 * g - 18 * b + 128) >> 8) + 128).clamp(0, 255) as u8;
        }
    }
    (out, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
        rgba.iter()
            .copied()
            .cycle()
            .take((w * h * 4) as usize)
            .collect()
    }

    #[test]
    fn white_black_and_red() {
        let (out, w, h) = rgba_to_i420(&solid(4, 4, [255, 255, 255, 255]), 4, 4, 1);
        assert_eq!((w, h, out.len()), (4, 4, 24));
        assert_eq!(out[0], 235); // white Y
        assert_eq!(out[16], 128); // neutral U
        let (out, ..) = rgba_to_i420(&solid(4, 4, [0, 0, 0, 255]), 4, 4, 1);
        assert_eq!(out[0], 16); // black Y
        let (out, ..) = rgba_to_i420(&solid(2, 2, [255, 0, 0, 255]), 2, 2, 1);
        assert_eq!((out[0], out[4], out[5]), (82, 90, 240)); // red Y U V
    }

    #[test]
    fn halves_and_keeps_even_sizes() {
        let (out, w, h) = rgba_to_i420(&solid(3840, 2160, [10, 20, 30, 255]), 3840, 2160, 2);
        assert_eq!((w, h), (1920, 1080));
        assert_eq!(out.len(), 1920 * 1080 * 3 / 2);
        let (_, w, h) = rgba_to_i420(&solid(1367, 769, [0, 0, 0, 255]), 1367, 769, 1);
        assert_eq!((w, h), (1366, 768));
    }

    #[test]
    fn averages_blocks_when_shrinking() {
        // 2×2 → 1×1 is too small (odd), so 4×4 → 2×2: left half black, right white.
        let mut px = Vec::new();
        for _y in 0..4 {
            for x in 0..4 {
                let v = if x < 2 { 0 } else { 255 };
                px.extend_from_slice(&[v, v, v, 255]);
            }
        }
        let (out, w, _) = rgba_to_i420(&px, 4, 4, 2);
        assert_eq!(w, 2);
        assert_eq!((out[0], out[1]), (16, 235));
    }

    #[test]
    fn short_input_gives_nothing() {
        assert_eq!(rgba_to_i420(&[0; 10], 4, 4, 1).1, 0);
    }
}
