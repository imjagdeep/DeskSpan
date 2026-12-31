//! Windows: a continuous capture of one screen (Windows.Graphics.Capture).
//! It works for any screen, the virtual ones too (the older BitBlt way gave
//! black pictures of a screen plugged in after DeskSpan started), has the
//! mouse pointer in it, and sends a picture only when something changed.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{Interface, Result as WinResult};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;

pub struct Capture {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    winrt: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: SizeInt32,
    arrived: Receiver<()>,
    closed: Arc<AtomicBool>,
    every: Duration,
    last: Option<Instant>,
}

/// One picture: RGBA, width, height, when it was taken.
pub type Picture = (Vec<u8>, u32, u32, Instant);

impl Capture {
    /// `monitor`: the xcap monitor id.
    pub fn start(monitor: u32, fps: u32) -> Result<Capture, String> {
        Capture::open(monitor, fps).map_err(|e| format!("Windows didn't start the capture: {e}"))
    }

    fn open(monitor: u32, fps: u32) -> WinResult<Capture> {
        let (mut device, mut context) = (None, None);
        // SAFETY: plain creation calls with valid out pointers; the handle is
        // checked by Windows.
        let (device, context, winrt, item) = unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let missing = || windows::core::Error::from(windows::Win32::Foundation::E_POINTER);
            let device: ID3D11Device = device.ok_or_else(missing)?;
            let context: ID3D11DeviceContext = context.ok_or_else(missing)?;
            let winrt: IDirect3DDevice =
                CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)?.cast()?;
            let interop =
                windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let handle = HMONITOR(monitor as i32 as isize as *mut _);
            let item: GraphicsCaptureItem = interop.CreateForMonitor(handle)?;
            (device, context, winrt, item)
        };
        let size = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&winrt, FORMAT, 2, size)?;
        let (tx, arrived) = mpsc::sync_channel(1);
        pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
            // Full: the reader knows already.
            let _ = tx.try_send(());
            Ok(())
        }))?;
        let closed = Arc::new(AtomicBool::new(false));
        let gone = closed.clone();
        item.Closed(&TypedEventHandler::new(move |_, _| {
            gone.store(true, Ordering::Release);
            Ok(())
        }))?;
        let session = pool.CreateCaptureSession(&item)?;
        // The yellow frame around the screen: Windows 11 can leave it out.
        if let Err(e) = session.SetIsBorderRequired(false) {
            tracing::info!("the capture border stays: {e}");
        }
        session.StartCapture()?;
        Ok(Capture {
            device,
            context,
            winrt,
            pool,
            session,
            size,
            arrived,
            closed,
            every: Duration::from_secs(1) / fps.max(1),
            last: None,
        })
    }

    /// The newest picture, or None if nothing changed within `wait`.
    pub fn next(&mut self, wait: Duration) -> Result<Option<Picture>, String> {
        if self.closed.load(Ordering::Acquire) {
            return Err("the screen went away".into());
        }
        // Fast monitors send more than the settings allow.
        if let Some(rest) = self.last.and_then(|t| self.every.checked_sub(t.elapsed())) {
            std::thread::sleep(rest);
        }
        if self.arrived.recv_timeout(wait).is_err() {
            return Ok(None);
        }
        self.read()
            .map_err(|e| format!("cannot read the screen: {e}"))
    }

    fn read(&mut self) -> WinResult<Option<Picture>> {
        let mut newest: Option<Direct3D11CaptureFrame> = None;
        while let Ok(f) = self.pool.TryGetNextFrame() {
            if let Some(old) = newest.replace(f) {
                old.Close()?;
            }
        }
        let Some(frame) = newest else {
            return Ok(None);
        };
        let at = Instant::now();
        let size = frame.ContentSize()?;
        if size != self.size {
            // Another resolution: the next picture fits again.
            frame.Close()?;
            self.size = size;
            self.pool.Recreate(&self.winrt, FORMAT, 2, size)?;
            return Ok(None);
        }
        // SAFETY: the texture belongs to the frame, open until the copy is
        // made; the mapped rows are read within RowPitch × Height.
        let picture = unsafe {
            let texture: ID3D11Texture2D = frame
                .Surface()?
                .cast::<IDirect3DDxgiInterfaceAccess>()?
                .GetInterface()?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            texture.GetDesc(&mut desc);
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.MiscFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut copy = None;
            self.device.CreateTexture2D(&desc, None, Some(&mut copy))?;
            let Some(copy) = copy else {
                return Ok(None);
            };
            self.context.CopyResource(&copy, &texture);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            let (w, h) = (desc.Width as usize, desc.Height as usize);
            let mut rgba = vec![0u8; w * h * 4];
            for (y, out) in rgba.chunks_exact_mut(w * 4).enumerate() {
                let row = map.pData.cast::<u8>().add(y * map.RowPitch as usize);
                let row = std::slice::from_raw_parts(row, w * 4);
                for (o, p) in out
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(row.as_chunks::<4>().0)
                {
                    o.copy_from_slice(&[p[2], p[1], p[0], 255]);
                }
            }
            self.context.Unmap(&copy, 0);
            (rgba, desc.Width, desc.Height, at)
        };
        frame.Close()?;
        self.last = Some(at);
        Ok(Some(picture))
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        if let Err(e) = self.session.Close().and_then(|()| self.pool.Close()) {
            tracing::warn!("ending the capture: {e}");
        }
    }
}
