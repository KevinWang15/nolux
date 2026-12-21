use super::session::to_wide;
use crate::platform::{ErrorKind, OutputReport, PlatformError, PlatformResult};
use windows::core::{w, Error, Interface, PCWSTR};
use windows::Win32::Foundation::{
    BOOL, COLORREF, ERROR_CLASS_ALREADY_EXISTS, HINSTANCE, HWND, LPARAM, RECT,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11RenderTargetView,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020,
    DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, IDXGIFactory2, IDXGISwapChain1, IDXGISwapChain3, DXGI_CREATE_FACTORY_FLAGS,
    DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, EnumDisplayMonitors, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetForegroundWindow, IsIconic, IsWindow, IsWindowVisible,
    LoadCursorW, RegisterClassW, SetForegroundWindow, SetWindowPos, ShowWindow, HWND_TOPMOST,
    IDC_ARROW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_SHOWNOACTIVATE,
    WNDCLASSW, WNDPROC, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

pub const BLACKOUT_CLASS: PCWSTR = w!("Nolux.Blackout.Surface");

pub unsafe fn register_blackout_class(wnd_proc: WNDPROC) -> windows::core::Result<()> {
    let instance = GetModuleHandleW(None)?;
    let class = WNDCLASSW {
        hInstance: HINSTANCE(instance.0),
        lpszClassName: BLACKOUT_CLASS,
        lpfnWndProc: wnd_proc,
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        hbrBackground: HBRUSH(CreateSolidBrush(COLORREF(0)).0),
        ..Default::default()
    };
    if RegisterClassW(&class) == 0 {
        let error = Error::from_win32();
        if error != Error::from(ERROR_CLASS_ALREADY_EXISTS) {
            return Err(error);
        }
    }
    Ok(())
}

struct Surface {
    hwnd: HWND,
    swapchain: IDXGISwapChain1,
    target: ID3D11RenderTargetView,
    hdr: bool,
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

pub struct Blackout {
    _device: ID3D11Device,
    context: ID3D11DeviceContext,
    surfaces: Vec<Surface>,
    previous_foreground: Option<HWND>,
}

impl Blackout {
    pub fn new() -> PlatformResult<Self> {
        let previous_foreground = {
            let hwnd = unsafe { GetForegroundWindow() };
            (!hwnd.0.is_null()).then_some(hwnd)
        };
        let (device, context) = create_device()
            .map_err(|e| PlatformError::with_detail(ErrorKind::GraphicsInit, format!("D3D11: {e}")))?;
        let factory: IDXGIFactory2 = unsafe { CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)) }
            .map_err(|e| PlatformError::with_detail(ErrorKind::GraphicsInit, format!("DXGI: {e}")))?;
        let monitors = enumerate_monitors();
        if monitors.is_empty() {
            return Err(PlatformError::new(ErrorKind::NoDisplays));
        }

        let instance = unsafe { GetModuleHandleW(None) }
            .map_err(PlatformError::wrap(ErrorKind::GraphicsInit))?;
        let mut surfaces = Vec::new();
        for (index, rect) in monitors.iter().enumerate() {
            let width = (rect.right - rect.left).max(1) as u32;
            let height = (rect.bottom - rect.top).max(1) as u32;
            let title = to_wide(&format!("Nolux Blackout {}", index + 1));
            let hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                    BLACKOUT_CLASS,
                    PCWSTR(title.as_ptr()),
                    WS_POPUP,
                    rect.left,
                    rect.top,
                    width as i32,
                    height as i32,
                    None,
                    None,
                    HINSTANCE(instance.0),
                    None,
                )
            }
            .map_err(|e| {
                PlatformError::with_detail(ErrorKind::BlackoutSurface, format!("#{}: {e}", index + 1))
            })?;

            match create_surface(&factory, &device, &context, hwnd, width, height) {
                Ok(surface) => surfaces.push(surface),
                Err(message) => {
                    let _ = unsafe { DestroyWindow(hwnd) };
                    return Err(PlatformError::with_detail(
                        ErrorKind::BlackoutSurface,
                        format!("#{}: {message}", index + 1),
                    ));
                }
            }
        }

        // Present zero before revealing any surface, preventing a bright flash.
        for surface in &surfaces {
            unsafe {
                context.ClearRenderTargetView(&surface.target, &[0.0, 0.0, 0.0, 1.0]);
                surface
                    .swapchain
                    .Present(1, DXGI_PRESENT(0))
                    .ok()
                    .map_err(PlatformError::wrap(ErrorKind::BlackoutPresent))?;
                let _ = ShowWindow(surface.hwnd, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(
                    surface.hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE,
                );
            }
        }
        if let Some(first) = surfaces.first() {
            unsafe {
                let _ = SetForegroundWindow(first.hwnd);
            }
        }

        Ok(Self {
            _device: device,
            context,
            surfaces,
            previous_foreground,
        })
    }

    pub fn rebuild(mut previous: Option<Self>) -> PlatformResult<Self> {
        let saved_foreground = previous
            .as_mut()
            .and_then(|old| old.previous_foreground.take());
        drop(previous);
        let mut rebuilt = Self::new()?;
        if saved_foreground.is_some() {
            rebuilt.previous_foreground = saved_foreground;
        }
        Ok(rebuilt)
    }

    /// Re-presents black on every surface. `BlackoutClosed` means a surface was closed by
    /// someone else; `BlackoutPresent` means the GPU surface was lost (e.g. display hot-plug)
    /// and should be rebuilt.
    pub fn refresh(&self) -> PlatformResult<()> {
        for surface in &self.surfaces {
            unsafe {
                if !IsWindow(surface.hwnd).as_bool() || !IsWindowVisible(surface.hwnd).as_bool() {
                    return Err(PlatformError::new(ErrorKind::BlackoutClosed));
                }
                self.context
                    .ClearRenderTargetView(&surface.target, &[0.0, 0.0, 0.0, 1.0]);
                surface
                    .swapchain
                    .Present(0, DXGI_PRESENT(0))
                    .ok()
                    .map_err(PlatformError::wrap(ErrorKind::BlackoutPresent))?;
            }
        }
        Ok(())
    }

    pub fn refresh_topmost(&self) -> PlatformResult<()> {
        self.refresh()?;
        for surface in &self.surfaces {
            unsafe {
                let _ = SetWindowPos(
                    surface.hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                );
            }
        }
        Ok(())
    }

    pub fn report(&self) -> OutputReport {
        OutputReport {
            displays: self.surfaces.len(),
            hdr: self.surfaces.iter().filter(|s| s.hdr).count(),
            backlight_off: 0,
            hdr_and_backlight_off: 0,
        }
    }
}

impl Drop for Blackout {
    fn drop(&mut self) {
        self.surfaces.clear();
        if let Some(prev) = self.previous_foreground {
            unsafe {
                if IsWindow(prev).as_bool()
                    && IsWindowVisible(prev).as_bool()
                    && !IsIconic(prev).as_bool()
                {
                    let _ = SetForegroundWindow(prev);
                }
            }
        }
    }
}

fn create_device() -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext)> {
    create_device_with_driver(D3D_DRIVER_TYPE_HARDWARE)
        .or_else(|_| create_device_with_driver(D3D_DRIVER_TYPE_WARP))
}

fn create_device_with_driver(
    driver: D3D_DRIVER_TYPE,
) -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext)> {
    let mut device = None;
    let mut context = None;
    let mut level = D3D_FEATURE_LEVEL_11_0;
    unsafe {
        D3D11CreateDevice(
            None,
            driver,
            None,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            Some(&mut level),
            Some(&mut context),
        )?;
    }
    Ok((device.unwrap(), context.unwrap()))
}

fn create_surface(
    factory: &IDXGIFactory2,
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    hwnd: HWND,
    width: u32,
    height: u32,
) -> Result<Surface, String> {
    let desc = DXGI_SWAP_CHAIN_DESC1 {
        Width: width,
        Height: height,
        Format: DXGI_FORMAT_R10G10B10A2_UNORM,
        Stereo: false.into(),
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: 2,
        Scaling: DXGI_SCALING_STRETCH,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
        AlphaMode: DXGI_ALPHA_MODE_IGNORE,
        Flags: 0,
    };
    let swapchain = unsafe { factory.CreateSwapChainForHwnd(device, hwnd, &desc, None, None) }
        .map_err(|e| format!("swap chain: {e}"))?;
    let swapchain3: IDXGISwapChain3 = swapchain.cast().map_err(|e| e.to_string())?;

    let hdr = unsafe {
        match swapchain3.CheckColorSpaceSupport(DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020) {
            Ok(flags) if flags & 1 != 0 => swapchain3
                .SetColorSpace1(DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020)
                .is_ok(),
            _ => false,
        }
    };
    if !hdr {
        unsafe {
            let _ = swapchain3.SetColorSpace1(DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709);
        }
    }
    let texture: windows::Win32::Graphics::Direct3D11::ID3D11Texture2D =
        unsafe { swapchain.GetBuffer(0) }.map_err(|e| format!("swap chain buffer: {e}"))?;
    let mut target = None;
    unsafe { device.CreateRenderTargetView(&texture, None, Some(&mut target)) }
        .map_err(|e| format!("render target: {e}"))?;
    let target = target.ok_or_else(|| "render target: null".to_string())?;
    unsafe {
        context.ClearRenderTargetView(&target, &[0.0, 0.0, 0.0, 1.0]);
    }
    Ok(Surface {
        hwnd,
        swapchain,
        target,
        hdr,
    })
}

pub fn display_layout() -> Vec<(i32, i32, i32, i32)> {
    let mut layout: Vec<(i32, i32, i32, i32)> = enumerate_monitors()
        .into_iter()
        .map(|rect| (rect.left, rect.top, rect.right, rect.bottom))
        .collect();
    layout.sort_unstable();
    layout
}

fn enumerate_monitors() -> Vec<RECT> {
    unsafe extern "system" fn callback(
        _monitor: windows::Win32::Graphics::Gdi::HMONITOR,
        _hdc: windows::Win32::Graphics::Gdi::HDC,
        rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let monitors = &mut *(data.0 as *mut Vec<RECT>);
        if !rect.is_null() {
            monitors.push(*rect);
        }
        true.into()
    }

    let mut monitors = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(callback),
            LPARAM(&mut monitors as *mut _ as isize),
        );
    }
    monitors
}
