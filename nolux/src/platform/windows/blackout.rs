use super::session::to_wide;
use crate::platform::{ErrorKind, OutputReport, PlatformError, PlatformResult};
use std::cell::RefCell;
use windows::core::{w, Error, Interface, PCWSTR};
use windows::Win32::Foundation::{
    BOOL, COLORREF, ERROR_CLASS_ALREADY_EXISTS, HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, RECT,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11RenderTargetView,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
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
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{ITaskbarList2, TaskbarList};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CreateWindowExW, DestroyWindow, GetClassNameW, GetForegroundWindow,
    GetWindow, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible,
    LoadCursorW, RegisterClassW, SetForegroundWindow, SetWindowPos, ShowWindow,
    EVENT_OBJECT_REORDER, EVENT_OBJECT_SHOW, EVENT_SYSTEM_FOREGROUND, GW_HWNDPREV, HWND_TOP,
    HWND_TOPMOST, IDC_ARROW, OBJID_WINDOW, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SW_SHOWNOACTIVATE, WINDOWPOS, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
    WM_WINDOWPOSCHANGING, WNDCLASSW, WNDPROC, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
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

/// Prevents Windows from demoting a visible blackout surface beneath a foreign window when
/// another floating/topmost window attempts to reorder the Z-stack.
pub unsafe fn handle_topmost_windowpos(message: u32, lparam: LPARAM) -> Option<LRESULT> {
    if message != WM_WINDOWPOSCHANGING || lparam.0 == 0 {
        return None;
    }
    let wp = &mut *(lparam.0 as *mut WINDOWPOS);
    if (wp.flags & SWP_HIDEWINDOW).0 == 0
        && (wp.flags & SWP_NOZORDER).0 == 0
        && !wp.hwndInsertAfter.0.is_null()
        && wp.hwndInsertAfter != HWND_TOPMOST
        && wp.hwndInsertAfter != HWND_TOP
        && !is_blackout_surface_window(wp.hwndInsertAfter)
    {
        wp.hwndInsertAfter = HWND_TOPMOST;
    }
    Some(LRESULT(0))
}

struct Surface {
    hwnd: HWND,
    rect: RECT,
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

/// Active blackout surfaces on the current UI/worker thread, shared with the out-of-context
/// `SetWinEventHook` callback so any foreign floating pane that shows up or re-asserts topmost
/// is pushed back underneath immediately instead of waiting for the next 100 ms tick.
#[derive(Default)]
struct TopmostGuardState {
    surfaces: Vec<(HWND, RECT, Vec<isize>)>,
    own_hwnds: Vec<HWND>,
}

thread_local! {
    static TOPMOST_GUARD: RefCell<TopmostGuardState> = RefCell::new(TopmostGuardState::default());
}

struct ZOrderHookGuard {
    hooks: Vec<HWINEVENTHOOK>,
}

impl ZOrderHookGuard {
    fn install(surfaces: &[Surface], owner: Option<HWND>) -> Self {
        TOPMOST_GUARD.with(|cell| {
            let mut state = cell.borrow_mut();
            state.surfaces = surfaces
                .iter()
                .map(|s| (s.hwnd, s.rect, Vec::new()))
                .collect();
            state.own_hwnds = surfaces.iter().map(|s| s.hwnd).collect();
            if let Some(owner) = owner {
                state.own_hwnds.push(owner);
            }
        });

        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        let mut hooks = Vec::with_capacity(2);
        unsafe {
            for (min_ev, max_ev) in [
                (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
                (EVENT_OBJECT_SHOW, EVENT_OBJECT_REORDER),
            ] {
                let hook = SetWinEventHook(
                    min_ev,
                    max_ev,
                    HMODULE::default(),
                    Some(zorder_win_event_proc),
                    0,
                    0,
                    flags,
                );
                if !hook.is_invalid() {
                    hooks.push(hook);
                }
            }
        }
        Self { hooks }
    }
}

impl Drop for ZOrderHookGuard {
    fn drop(&mut self) {
        for hook in self.hooks.drain(..) {
            unsafe {
                let _ = UnhookWinEvent(hook);
            }
        }
        TOPMOST_GUARD.with(|cell| {
            if let Ok(mut state) = cell.try_borrow_mut() {
                state.surfaces.clear();
                state.own_hwnds.clear();
            }
        });
    }
}

unsafe extern "system" fn zorder_win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    _hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    let relevant = match event {
        EVENT_SYSTEM_FOREGROUND | EVENT_OBJECT_SHOW => id_object == OBJID_WINDOW.0,
        EVENT_OBJECT_REORDER => id_object == OBJID_WINDOW.0 || id_child == 0,
        _ => false,
    };
    if relevant {
        enforce_tracked_topmost(false);
    }
}

fn enforce_tracked_topmost(force: bool) {
    TOPMOST_GUARD.with(|cell| {
        // `try_borrow_mut` prevents re-entrancy if `SetWindowPos` triggers a synchronous event.
        let Ok(mut state) = cell.try_borrow_mut() else {
            return;
        };
        let TopmostGuardState {
            surfaces,
            own_hwnds,
        } = &mut *state;
        for (hwnd, rect, unbeatable) in surfaces.iter_mut() {
            let above = unsafe { foreign_windows_above(*hwnd, *rect, own_hwnds) };
            if above.is_empty() {
                unbeatable.clear();
                continue;
            }
            let needs_raise = force || above.iter().any(|h| !unbeatable.contains(h));
            if needs_raise {
                unsafe { raise_hwnd(*hwnd, *rect) };
                *unbeatable = unsafe { foreign_windows_above(*hwnd, *rect, own_hwnds) };
            }
        }
    });
}

pub struct Blackout {
    _device: ID3D11Device,
    context: ID3D11DeviceContext,
    surfaces: Vec<Surface>,
    /// Hidden 0×0 owner window (`WS_EX_TOOLWINDOW`) so blackout surfaces don't need
    /// `WS_EX_TOOLWINDOW` themselves: they stay off the taskbar and Alt+Tab while Windows
    /// Shell / DWM still recognizes them as genuine fullscreen windows above the taskbar.
    owner: Option<HWND>,
    zorder_hooks: Option<ZOrderHookGuard>,
    previous_foreground: Option<HWND>,
}

impl Blackout {
    pub fn new() -> PlatformResult<Self> {
        let previous_foreground = {
            let hwnd = unsafe { GetForegroundWindow() };
            (!hwnd.0.is_null()).then_some(hwnd)
        };
        let (device, context) = create_device().map_err(|e| {
            PlatformError::with_detail(ErrorKind::GraphicsInit, format!("D3D11: {e}"))
        })?;
        let factory: IDXGIFactory2 = unsafe { CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)) }
            .map_err(|e| {
                PlatformError::with_detail(ErrorKind::GraphicsInit, format!("DXGI: {e}"))
            })?;
        let monitors = enumerate_monitors();
        if monitors.is_empty() {
            return Err(PlatformError::new(ErrorKind::NoDisplays));
        }

        let instance = unsafe { GetModuleHandleW(None) }
            .map_err(PlatformError::wrap(ErrorKind::GraphicsInit))?;
        let owner = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                BLACKOUT_CLASS,
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                HINSTANCE(instance.0),
                None,
            )
            .ok()
        };
        let surface_ex_style = if owner.is_some() {
            WS_EX_TOPMOST
        } else {
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW
        };

        let mut surfaces = Vec::new();
        for (index, rect) in monitors.iter().enumerate() {
            let width = (rect.right - rect.left).max(1) as u32;
            let height = (rect.bottom - rect.top).max(1) as u32;
            let title = to_wide(&format!("Nolux Blackout {}", index + 1));
            let hwnd = unsafe {
                CreateWindowExW(
                    surface_ex_style,
                    BLACKOUT_CLASS,
                    PCWSTR(title.as_ptr()),
                    WS_POPUP,
                    rect.left,
                    rect.top,
                    width as i32,
                    height as i32,
                    owner.unwrap_or_default(),
                    None,
                    HINSTANCE(instance.0),
                    None,
                )
            }
            .map_err(|e| {
                PlatformError::with_detail(
                    ErrorKind::BlackoutSurface,
                    format!("#{}: {e}", index + 1),
                )
            });
            let hwnd = match hwnd {
                Ok(hwnd) => hwnd,
                Err(error) => {
                    surfaces.clear();
                    destroy_owner(owner);
                    return Err(error);
                }
            };

            match create_surface(&factory, &device, &context, hwnd, *rect, width, height) {
                Ok(surface) => surfaces.push(surface),
                Err(message) => {
                    let _ = unsafe { DestroyWindow(hwnd) };
                    surfaces.clear();
                    destroy_owner(owner);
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
                if let Err(err) = surface.swapchain.Present(1, DXGI_PRESENT(0)).ok() {
                    surfaces.clear();
                    destroy_owner(owner);
                    return Err(PlatformError::wrap(ErrorKind::BlackoutPresent)(err));
                }
                let _ = ShowWindow(surface.hwnd, SW_SHOWNOACTIVATE);
                raise_hwnd(surface.hwnd, surface.rect);
            }
        }

        // Tell Explorer/DWM that every monitor surface is fullscreen so the taskbar and
        // shell flyouts drop behind it, even when triggered from the tray in the background.
        mark_surfaces_fullscreen(&surfaces, true);

        if let Some(first) = surfaces.first() {
            unsafe { force_foreground(first.hwnd) };
        }

        // Re-assert topmost immediately after foreground handoff: floating panes often
        // call `SetWindowPos(HWND_TOPMOST)` when they receive `WM_ACTIVATE(WA_INACTIVE)`.
        for surface in &surfaces {
            unsafe { raise_hwnd(surface.hwnd, surface.rect) };
        }

        let zorder_hooks = Some(ZOrderHookGuard::install(&surfaces, owner));

        Ok(Self {
            _device: device,
            context,
            surfaces,
            owner,
            zorder_hooks,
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

    /// Cheap Z-order guard suitable for the 100 ms loop: does zero DWM work when blackout is
    /// already on top, and immediately re-raises any surface a floating pane jumped over.
    pub fn ensure_topmost(&mut self) {
        enforce_tracked_topmost(false);
    }

    /// Re-presents black on every surface and re-verifies top Z-order. `BlackoutClosed` means
    /// a surface was closed externally; `BlackoutPresent` means the GPU surface was lost
    /// (e.g. display hot-plug) and should be rebuilt.
    pub fn refresh(&mut self) -> PlatformResult<()> {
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
        enforce_tracked_topmost(true);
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
        self.zorder_hooks.take();
        mark_surfaces_fullscreen(&self.surfaces, false);
        self.surfaces.clear();
        destroy_owner(self.owner.take());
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

fn destroy_owner(owner: Option<HWND>) {
    if let Some(hwnd) = owner {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}

unsafe fn raise_hwnd(hwnd: HWND, rect: RECT) {
    let width = (rect.right - rect.left).max(1);
    let height = (rect.bottom - rect.top).max(1);
    let _ = SetWindowPos(
        hwnd,
        HWND_TOPMOST,
        rect.left,
        rect.top,
        width,
        height,
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
}

unsafe fn force_foreground(hwnd: HWND) {
    let _ = SetForegroundWindow(hwnd);
    if GetForegroundWindow() == hwnd {
        return;
    }
    let fg = GetForegroundWindow();
    if fg.0.is_null() {
        return;
    }
    let fg_tid = GetWindowThreadProcessId(fg, None);
    let cur_tid = GetCurrentThreadId();
    if fg_tid != 0 && fg_tid != cur_tid {
        let attached = AttachThreadInput(cur_tid, fg_tid, true).as_bool();
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        if attached {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
    }
}

struct ComGuard(bool);

impl ComGuard {
    unsafe fn init() -> Self {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        Self(hr.is_ok())
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn mark_surfaces_fullscreen(surfaces: &[Surface], fullscreen: bool) {
    if surfaces.is_empty() {
        return;
    }
    unsafe {
        let _com = ComGuard::init();
        if let Ok(taskbar) =
            CoCreateInstance::<_, ITaskbarList2>(&TaskbarList, None, CLSCTX_INPROC_SERVER)
        {
            if taskbar.HrInit().is_ok() {
                for surface in surfaces {
                    let _ = taskbar.MarkFullscreenWindow(surface.hwnd, fullscreen);
                }
            }
        }
    }
}

unsafe fn is_blackout_surface_window(hwnd: HWND) -> bool {
    let mut buf = [0u16; 64];
    let len = GetClassNameW(hwnd, &mut buf) as usize;
    len > 0 && &buf[..len] == BLACKOUT_CLASS.as_wide()
}

unsafe fn is_window_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        (&mut cloaked as *mut u32).cast(),
        std::mem::size_of::<u32>() as u32,
    )
    .is_ok()
        && cloaked != 0
}

fn rects_intersect(a: RECT, b: RECT) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}

unsafe fn foreign_windows_above(hwnd: HWND, surface_rect: RECT, own_hwnds: &[HWND]) -> Vec<isize> {
    let mut above = Vec::new();
    let mut cursor = GetWindow(hwnd, GW_HWNDPREV);
    for _ in 0..128 {
        let Ok(prev) = cursor else {
            break;
        };
        if prev.0.is_null() {
            break;
        }
        if !own_hwnds.contains(&prev)
            && IsWindowVisible(prev).as_bool()
            && !is_window_cloaked(prev)
        {
            let mut rect = RECT::default();
            if GetWindowRect(prev, &mut rect).is_ok()
                && rect.right > rect.left
                && rect.bottom > rect.top
                && rects_intersect(rect, surface_rect)
            {
                above.push(prev.0 as isize);
            }
        }
        cursor = GetWindow(prev, GW_HWNDPREV);
    }
    above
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
    rect: RECT,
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
        rect,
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
