//! A desktop frame is usable only when every visible island surface is excluded.
//! This module never changes a window's capture policy.
use super::{sources, Duration, Instant, ScreenRect};
use windows::{
    core::{Interface, Result},
    Win32::{
        Foundation::{E_FAIL, HMODULE, HWND},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
            Direct3D11::*,
            Dxgi::{Common::DXGI_MODE_ROTATION_IDENTITY, *},
        },
        UI::WindowsAndMessaging::{
            GetWindowDisplayAffinity, IsWindowVisible, WDA_EXCLUDEFROMCAPTURE,
        },
    },
};
#[derive(Default)]
pub(super) struct Source {
    pipe: Option<Desktop>,
    retry: Option<Instant>,
}
pub(super) enum Frame {
    Fresh,
    Unchanged,
    Fallback,
}
struct Desktop {
    output: IDXGIOutputDuplication,
    area: ScreenRect,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    staging: Option<((u32, u32), ID3D11Texture2D)>,
    last: Option<ScreenRect>,
}
fn safe(hwnd: HWND) -> bool {
    unsafe {
        let mut status = 0;
        !IsWindowVisible(hwnd).as_bool()
            || (GetWindowDisplayAffinity(hwnd, &mut status).is_ok()
                && status == WDA_EXCLUDEFROMCAPTURE.0)
    }
}
impl Source {
    pub(super) fn capture(
        &mut self,
        owner: HWND,
        omit: &[Option<HWND>; 4],
        rect: ScreenRect,
        out: &mut Vec<u8>,
        cached: bool,
    ) -> Frame {
        if !safe(owner) || !omit.iter().flatten().all(|h| safe(*h)) {
            self.pipe = None;
            return Frame::Fallback;
        }
        if self.retry.is_some_and(|time| time > Instant::now()) {
            return Frame::Fallback;
        }
        if self
            .pipe
            .as_ref()
            .is_none_or(|d| d.area.intersect(rect) != Some(rect))
        {
            self.pipe = None;
            self.pipe = unsafe { Desktop::open(rect).ok() };
        }
        let result = self
            .pipe
            .as_mut()
            .and_then(|p| unsafe { p.read(rect, out, cached).ok() });
        result.unwrap_or_else(|| {
            self.pipe = None;
            self.retry = Some(Instant::now() + Duration::from_secs(15));
            Frame::Fallback
        })
    }
}
impl Desktop {
    unsafe fn open(rect: ScreenRect) -> Result<Self> {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        for i in 0..16 {
            let Ok(adapter) = factory.EnumAdapters1(i) else {
                break;
            };
            for j in 0..32 {
                let Ok(output) = adapter.EnumOutputs(j) else {
                    break;
                };
                let Ok(desc) = output.GetDesc() else { continue };
                let Some(area) = ScreenRect::native(desc.DesktopCoordinates) else {
                    continue;
                };
                if area.intersect(rect) != Some(rect)
                    || desc.Rotation != DXGI_MODE_ROTATION_IDENTITY
                {
                    continue;
                }
                let (mut device, mut ctx) = (None, None);
                let gpu: IDXGIAdapter = adapter.cast()?;
                D3D11CreateDevice(
                    &gpu,
                    D3D_DRIVER_TYPE_UNKNOWN,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut ctx),
                )?;
                let device = device.ok_or(E_FAIL)?;
                let dup = output.cast::<IDXGIOutput1>()?.DuplicateOutput(&device)?;
                return Ok(Self {
                    output: dup,
                    device,
                    context: ctx.ok_or(E_FAIL)?,
                    area,
                    staging: None,
                    last: None,
                });
            }
        }
        Err(E_FAIL.into())
    }
    unsafe fn read(&mut self, r: ScreenRect, out: &mut Vec<u8>, cached: bool) -> Result<Frame> {
        let mut resource = None;
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        match self.output.AcquireNextFrame(0, &mut info, &mut resource) {
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                return Ok(if cached && self.last == Some(r) {
                    Frame::Unchanged
                } else {
                    Frame::Fallback
                })
            }
            Err(e) => return Err(e),
            Ok(()) => {}
        }
        let copy = (|| -> Result<()> {
            let frame: ID3D11Texture2D = resource.ok_or(E_FAIL)?.cast()?;
            let local = ScreenRect {
                x: r.x - self.area.x,
                y: r.y - self.area.y,
                ..r
            };
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            frame.GetDesc(&mut desc);
            if local.end_x() as u32 > desc.Width || local.end_y() as u32 > desc.Height {
                return Err(E_FAIL.into());
            }
            sources::copy_region(
                &self.device,
                &self.context,
                &mut self.staging,
                &frame,
                local,
                out,
            )
        })();
        self.output.ReleaseFrame()?;
        copy?;
        for px in out.chunks_exact_mut(4) {
            px[3] = 255;
        }
        self.last = Some(r);
        Ok(Frame::Fresh)
    }
}
