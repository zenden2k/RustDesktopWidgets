//! Native desktop window behavior, isolated from the Slint presentation and configuration UI.
use crate::{
    WidgetWindow,
    config::{Anchor, Placement},
    layered_surface::LayeredSurface,
    platform::hwnd,
};
use anyhow::{Context, Result};
use slint::winit_030::winit::{
    platform::windows::WindowAttributesExtWindows,
    window::{WindowAttributes, WindowLevel},
};
use slint::{ComponentHandle, PhysicalSize};
use std::{cell::Cell, io::Error, mem::size_of, ptr};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{
        HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON},
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

#[derive(Clone, Copy)]
struct Drag {
    start_cursor: POINT,
    start_window: POINT,
    moved: bool,
}

/// The subclass only accesses this stable allocation on the window's UI thread.
/// It never calls into Slint or the App's RefCell while handling a native message.
#[derive(Default)]
struct NativeState {
    drag: Cell<Option<Drag>>,
    position_pending: Cell<bool>,
}

fn frameless_style(style: u32) -> u32 {
    (style | WS_POPUP)
        & !(WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_CHILD)
}
fn desktop_extended_style(style: u32) -> u32 {
    (style | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED)
        & !(WS_EX_APPWINDOW
            | WS_EX_TOPMOST
            | WS_EX_WINDOWEDGE
            | WS_EX_CLIENTEDGE
            | WS_EX_DLGMODALFRAME
            | WS_EX_STATICEDGE)
}

thread_local! {
    static CREATING_WIDGET: Cell<bool> = const { Cell::new(false) };
}

// The backend calls this hook when constructing Slint's window adapter, before
// its Window properties are applied. The scoped marker identifies only widgets.
pub fn window_attributes(attributes: WindowAttributes) -> WindowAttributes {
    if CREATING_WIDGET.with(Cell::get) {
        attributes
            .with_active(false)
            .with_skip_taskbar(true)
            .with_decorations(false)
            .with_transparent(false)
            .with_window_level(WindowLevel::AlwaysOnBottom)
    } else {
        attributes
    }
}
pub fn create_widget_window() -> Result<WidgetWindow> {
    CREATING_WIDGET.with(|creating| {
        creating.set(true);
        let result = WidgetWindow::new();
        if let Ok(widget) = &result {
            // Construct/register the inactive window adapter while the marker is set.
            let _ = widget.window().window_handle();
        }
        creating.set(false);
        Ok(result?)
    })
}
impl NativeState {
    fn timer_id(&self) -> usize {
        self as *const Self as usize
    }

    fn start_drag(&self, hwnd: HWND) {
        unsafe {
            let mut cursor = POINT::default();
            let mut rect = RECT::default();
            if GetCursorPos(&mut cursor) == 0 || GetWindowRect(hwnd, &mut rect) == 0 {
                return;
            }
            // Poll the cursor and button during the drag. Unlike mouse capture, this
            // also works when the window stays inactive and the cursor leaves it.
            if SetTimer(hwnd, self.timer_id(), 15, None) == 0 {
                return;
            }
            self.drag.set(Some(Drag {
                start_cursor: cursor,
                start_window: POINT {
                    x: rect.left,
                    y: rect.top,
                },
                moved: false,
            }));
        }
    }

    fn move_drag(&self, hwnd: HWND) {
        let Some(mut drag) = self.drag.get() else {
            return;
        };
        let mut cursor = POINT::default();
        unsafe {
            if GetCursorPos(&mut cursor) == 0 {
                return;
            }
            let dx = cursor.x - drag.start_cursor.x;
            let dy = cursor.y - drag.start_cursor.y;
            if !drag.moved && dx.abs() < 3 && dy.abs() < 3 {
                return;
            }
            drag.moved = true;
            self.drag.set(Some(drag));
            SetWindowPos(
                hwnd,
                ptr::null_mut(),
                drag.start_window.x + dx,
                drag.start_window.y + dy,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }

    fn finish_drag(&self, hwnd: HWND) {
        if let Some(drag) = self.drag.take() {
            unsafe {
                KillTimer(hwnd, self.timer_id());
            }
            if drag.moved {
                self.position_pending.set(true);
            }
        }
    }
}

unsafe extern "system" fn desktop_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    let state = unsafe { &*(data as *const NativeState) };
    match message {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_POINTERACTIVATE => return PA_NOACTIVATE as LRESULT,
        // Winit normally retains WS_CAPTION even with decorations disabled. Keep
        // the complete client area and suppress native frame painting on clicks.
        WM_NCCALCSIZE | WM_NCPAINT => return 0,
        WM_NCACTIVATE => return 1,
        WM_NCHITTEST => return HTCLIENT as LRESULT,
        WM_STYLECHANGING if lparam != 0 => {
            let styles = unsafe { &mut *(lparam as *mut STYLESTRUCT) };
            match wparam as i32 {
                GWL_STYLE => styles.styleNew = frameless_style(styles.styleNew),
                GWL_EXSTYLE => styles.styleNew = desktop_extended_style(styles.styleNew),
                _ => {}
            }
        }
        WM_WINDOWPOSCHANGING if lparam != 0 => {
            let position = unsafe { &mut *(lparam as *mut WINDOWPOS) };
            position.flags |= SWP_NOACTIVATE;
            if position.flags & SWP_NOZORDER == 0 {
                position.hwndInsertAfter = HWND_BOTTOM;
            }
        }
        WM_SETCURSOR => {
            unsafe {
                SetCursor(LoadCursorW(ptr::null_mut(), IDC_SIZEALL));
            }
            return 1;
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            if state.drag.get().is_none() {
                state.start_drag(hwnd);
            }
            return 0;
        }
        WM_MOUSEMOVE if state.drag.get().is_some() => {
            state.move_drag(hwnd);
            return 0;
        }
        WM_LBUTTONUP => {
            state.move_drag(hwnd);
            state.finish_drag(hwnd);
            return 0;
        }
        WM_TIMER if wparam == state.timer_id() => {
            let button = unsafe {
                if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
                    VK_RBUTTON
                } else {
                    VK_LBUTTON
                }
            };
            state.move_drag(hwnd);
            if unsafe { GetAsyncKeyState(button as i32) } >= 0 {
                state.finish_drag(hwnd);
            }
            return 0;
        }
        WM_CANCELMODE => state.finish_drag(hwnd),
        WM_NCDESTROY => {
            state.finish_drag(hwnd);
            unsafe {
                RemoveWindowSubclass(hwnd, Some(desktop_proc), id);
            }
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

struct WorkArea {
    device: String,
    rect: RECT,
    scale: f32,
}
fn work_area(monitor: HMONITOR) -> Option<WorkArea> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if unsafe { GetMonitorInfoW(monitor, &mut info.monitorInfo) } == 0 {
        return None;
    }
    let len = info
        .szDevice
        .iter()
        .position(|c| *c == 0)
        .unwrap_or(info.szDevice.len());
    let mut dpi_x = 96u32;
    let mut dpi_y = 96u32;
    unsafe {
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
    }
    Some(WorkArea {
        scale: dpi_x.max(96) as f32 / 96.0,
        device: String::from_utf16_lossy(&info.szDevice[..len]),
        rect: info.monitorInfo.rcWork,
    })
}
struct MonitorSearch<'a> {
    device: &'a str,
    found: Option<WorkArea>,
}
unsafe extern "system" fn find_monitor(
    monitor: HMONITOR,
    _: HDC,
    _: *mut RECT,
    data: LPARAM,
) -> windows_sys::core::BOOL {
    let search = unsafe { &mut *(data as *mut MonitorSearch<'_>) };
    if let Some(area) = work_area(monitor).filter(|area| area.device == search.device) {
        search.found = Some(area);
        return 0;
    }
    1
}
fn placement_work_area(placement: &Placement) -> Option<WorkArea> {
    if let Some(device) = &placement.monitor {
        let mut search = MonitorSearch {
            device,
            found: None,
        };
        unsafe {
            EnumDisplayMonitors(
                ptr::null_mut(),
                ptr::null(),
                Some(find_monitor),
                (&mut search as *mut MonitorSearch<'_>) as LPARAM,
            );
        }
        if search.found.is_some() {
            return search.found;
        }
    }
    work_area(unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) })
}
fn window_scale(hwnd: HWND) -> f32 {
    (unsafe { GetDpiForWindow(hwnd) }.max(96) as f32) / 96.0
}
fn clamp_position(x: i32, y: i32, width: i32, height: i32, work: RECT) -> (i32, i32) {
    (
        x.clamp(work.left, (work.right - width).max(work.left)),
        y.clamp(work.top, (work.bottom - height).max(work.top)),
    )
}
fn placement_position(
    placement: &Placement,
    width: i32,
    height: i32,
    work: RECT,
    scale: f32,
) -> (i32, i32) {
    let margin_x = (placement.offset_x as f32 * scale).round() as i32;
    let margin_y = (placement.offset_y as f32 * scale).round() as i32;
    let right = matches!(placement.anchor, Anchor::TopRight | Anchor::BottomRight);
    let bottom = matches!(placement.anchor, Anchor::BottomRight | Anchor::BottomLeft);
    let x = if right {
        work.right - width - margin_x
    } else {
        work.left + margin_x
    };
    let y = if bottom {
        work.bottom - height - margin_y
    } else {
        work.top + margin_y
    };
    clamp_position(x, y, width, height, work)
}
fn placement_from_rect(
    mut placement: Placement,
    rect: RECT,
    work: WorkArea,
    scale: f32,
) -> Placement {
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    let (x, y) = clamp_position(rect.left, rect.top, width, height, work.rect);
    let right = matches!(placement.anchor, Anchor::TopRight | Anchor::BottomRight);
    let bottom = matches!(placement.anchor, Anchor::BottomRight | Anchor::BottomLeft);
    let margin_x = if right {
        work.rect.right - width - x
    } else {
        x - work.rect.left
    };
    let margin_y = if bottom {
        work.rect.bottom - height - y
    } else {
        y - work.rect.top
    };
    placement.offset_x = (margin_x as f32 / scale).round().max(0.0) as i32;
    placement.offset_y = (margin_y as f32 / scale).round().max(0.0) as i32;
    placement.monitor = Some(work.device);
    placement
}

/// Top-level borderless tool window, permanently kept behind normal windows.
#[derive(Default)]
pub struct DesktopWindow {
    native: usize,
    state: Box<NativeState>,
    surface: Option<LayeredSurface>,
}
impl DesktopWindow {
    fn attach(&mut self, hwnd: HWND) -> Result<()> {
        if self.native == hwnd as usize {
            return Ok(());
        }
        self.detach();
        let data = self.state.as_ref() as *const NativeState as usize;
        if unsafe { SetWindowSubclass(hwnd, Some(desktop_proc), data, data) } == 0 {
            return Err(Error::last_os_error().into());
        }
        self.native = hwnd as usize;
        self.surface = None;
        Ok(())
    }
    fn detach(&mut self) {
        if self.native != 0 {
            let hwnd = self.native as HWND;
            self.state.finish_drag(hwnd);
            unsafe {
                RemoveWindowSubclass(hwnd, Some(desktop_proc), self.state.timer_id());
            }
            self.native = 0;
        }
    }
    pub fn cancel_drag(&mut self) {
        if self.native != 0 {
            self.state.finish_drag(self.native as HWND);
        }
    }
    pub fn take_placement(&mut self, current: Placement) -> Option<Placement> {
        if !self.state.position_pending.get() || self.state.drag.get().is_some() || self.native == 0
        {
            return None;
        }
        let hwnd = self.native as HWND;
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
            return None;
        }
        let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let work = work_area(monitor)?;
        self.state.position_pending.set(false);
        Some(placement_from_rect(current, rect, work, window_scale(hwnd)))
    }
    fn configure(&mut self, hwnd: HWND) -> Result<()> {
        self.attach(hwnd)?;
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            let desired_style = frameless_style(style);
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let desired_ex = desktop_extended_style(ex);
            if style != desired_style || ex != desired_ex {
                if style != desired_style {
                    SetWindowLongPtrW(hwnd, GWL_STYLE, desired_style as isize);
                }
                if ex != desired_ex {
                    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, desired_ex as isize);
                }
                SetWindowPos(
                    hwnd,
                    HWND_BOTTOM,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
        Ok(())
    }

    /// The window starts hidden. Position, styles and the first composited bitmap
    /// are set before Slint is allowed to expose it to the desktop.
    pub fn prepare(
        &mut self,
        window: &slint::Window,
        placement: &Placement,
        logical_width: i32,
        logical_height: i32,
    ) -> Result<bool> {
        let Ok(hwnd) = hwnd(window) else {
            return Ok(false);
        };
        self.configure(hwnd)?;
        let work = placement_work_area(placement).context("Desktop monitor unavailable")?;
        let width = (logical_width as f32 * work.scale).round() as i32;
        let height = (logical_height as f32 * work.scale).round() as i32;
        let (x, y) = placement_position(placement, width, height, work.rect, work.scale);
        let size = PhysicalSize::new(width as u32, height as u32);
        if window.size() != size {
            window.set_size(size);
        }
        unsafe {
            if SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            ) == 0
            {
                return Err(Error::last_os_error().into());
            }
        }
        // A Winit resize can be delivered asynchronously; keep the window hidden
        // until its renderer has the intended physical size.
        if window.size() != size {
            return Ok(false);
        }
        self.present(window, placement.transparency)?;
        Ok(true)
    }

    pub fn arrange(&mut self, window: &slint::Window, placement: &Placement) -> Result<()> {
        let hwnd = hwnd(window)?;
        self.configure(hwnd)?;
        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
            if self.state.drag.get().is_none() && !self.state.position_pending.get() {
                let size = window.size();
                if let Some(work) = placement_work_area(placement) {
                    let (x, y) = placement_position(
                        placement,
                        size.width as i32,
                        size.height as i32,
                        work.rect,
                        work.scale,
                    );
                    if SetWindowPos(
                        hwnd,
                        HWND_BOTTOM,
                        x,
                        y,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
                    ) == 0
                    {
                        return Err(Error::last_os_error().into());
                    }
                }
            }
        }
        self.present(window, placement.transparency)
    }

    pub fn present(&mut self, window: &slint::Window, transparency: i32) -> Result<()> {
        let hwnd = hwnd(window)?;
        let frame = window.take_snapshot()?;
        let size = (frame.width(), frame.height());
        if self
            .surface
            .as_ref()
            .is_none_or(|surface| surface.size() != size)
        {
            self.surface = Some(LayeredSurface::new(size.0, size.1)?);
        }
        self.surface
            .as_mut()
            .unwrap()
            .present(hwnd, &frame, transparency)
    }
}
impl Drop for DesktopWindow {
    fn drop(&mut self) {
        self.detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_composited_frame_is_prepared_while_native_window_is_hidden() {
        use slint::winit_030::{
            SlintEvent,
            winit::{event_loop::EventLoop, platform::windows::EventLoopBuilderExtWindows},
        };
        use std::{cell::RefCell, rc::Rc, time::Duration};
        let mut builder = EventLoop::<SlintEvent>::with_user_event();
        builder.with_any_thread(true);
        slint::BackendSelector::new()
            .backend_name("winit".into())
            .renderer_name("software".into())
            .with_winit_event_loop_builder(builder)
            .with_winit_window_attributes_hook(window_attributes)
            .select()
            .unwrap();
        let widget = create_widget_window().unwrap();
        widget.set_p(crate::theme::palette(crate::config::Theme::Dark));
        widget.set_kind(2);
        widget.set_card_height(292);
        let result = Rc::new(RefCell::new(None));
        let result_for_timer = result.clone();
        let timer = slint::Timer::default();
        let mut desktop = DesktopWindow::default();
        let mut attempts = 0;
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(50),
            move || {
                attempts += 1;
                let check = (|| -> Result<bool> {
                    if !desktop.prepare(widget.window(), &Placement::default(), 348, 320)? {
                        return Ok(false);
                    }
                    let hwnd = hwnd(widget.window())?;
                    anyhow::ensure!(
                        unsafe { IsWindowVisible(hwnd) } == 0,
                        "widget exposed before preparation"
                    );
                    let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
                    anyhow::ensure!(
                        ex & (WS_EX_LAYERED | WS_EX_NOACTIVATE) == WS_EX_LAYERED | WS_EX_NOACTIVATE
                    );
                    let mut before = RECT::default();
                    let mut after = RECT::default();
                    anyhow::ensure!(unsafe { GetWindowRect(hwnd, &mut before) } != 0);
                    widget.show()?;
                    let shown = unsafe { IsWindowVisible(hwnd) } != 0;
                    let measured = unsafe { GetWindowRect(hwnd, &mut after) } != 0;
                    widget.hide()?;
                    anyhow::ensure!(shown && measured, "prepared widget was not shown");
                    anyhow::ensure!(
                        (before.left, before.top, before.right, before.bottom)
                            == (after.left, after.top, after.right, after.bottom),
                        "widget moved or resized on showing"
                    );
                    Ok(true)
                })();
                match check {
                    Ok(false) if attempts < 40 => return,
                    Ok(false) => {
                        *result_for_timer.borrow_mut() =
                            Some(Err(anyhow::anyhow!("hidden window was not created")))
                    }
                    Ok(true) => *result_for_timer.borrow_mut() = Some(Ok(())),
                    Err(error) => *result_for_timer.borrow_mut() = Some(Err(error)),
                }
                let _ = slint::quit_event_loop();
            },
        );
        slint::run_event_loop_until_quit().unwrap();
        result
            .borrow_mut()
            .take()
            .expect("test did not finish")
            .unwrap();
    }
    #[test]
    fn snapping_after_drag_places_widget_in_the_selected_corner() {
        let work = RECT {
            left: 0,
            top: 0,
            right: 2048,
            bottom: 1104,
        };
        let dragged = Placement {
            anchor: Anchor::TopRight,
            offset_x: 1691,
            offset_y: 454,
            transparency: 10,
            monitor: Some("DISPLAY1".into()),
        };
        for (anchor, expected) in [
            (Anchor::TopRight, (1676, 24)),
            (Anchor::TopLeft, (24, 24)),
            (Anchor::BottomRight, (1676, 764)),
            (Anchor::BottomLeft, (24, 764)),
        ] {
            let mut placement = dragged.clone();
            placement.snap_to(anchor);
            assert_eq!(
                placement_position(&placement, 348, 316, work, 1.0),
                expected
            );
            assert_eq!(placement.transparency, 10);
            assert_eq!(placement.monitor.as_deref(), Some("DISPLAY1"));
        }
    }
    #[test]
    fn dragged_position_round_trips_for_each_anchor_on_secondary_monitor() {
        let rect = RECT {
            left: -1400,
            top: 100,
            right: -1000,
            bottom: 450,
        };
        let work = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1040,
        };
        for anchor in Anchor::ALL {
            let p = Placement {
                anchor,
                ..Default::default()
            };
            let p = placement_from_rect(
                p,
                rect,
                WorkArea {
                    device: "SECOND".into(),
                    rect: work,
                    scale: 1.25,
                },
                1.25,
            );
            assert_eq!(p.monitor.as_deref(), Some("SECOND"));
            assert_eq!(placement_position(&p, 400, 350, work, 1.25), (-1400, 100));
        }
    }
    #[test]
    fn hidden_win32_window_rejects_mouse_activation_and_restored_caption() {
        unsafe {
            let class: Vec<u16> = "STATIC".encode_utf16().chain(Some(0)).collect();
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                ptr::null(),
                WS_POPUP,
                0,
                0,
                100,
                100,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            );
            assert!(!hwnd.is_null());
            let mut desktop = DesktopWindow::default();
            desktop.attach(hwnd).unwrap();
            assert_eq!(
                SendMessageW(hwnd, WM_MOUSEACTIVATE, 0, 0),
                MA_NOACTIVATE as LRESULT
            );
            SetWindowLongPtrW(
                hwnd,
                GWL_STYLE,
                (WS_POPUP | WS_CAPTION | WS_SYSMENU) as isize,
            );
            SetWindowLongPtrW(
                hwnd,
                GWL_EXSTYLE,
                (WS_EX_APPWINDOW | WS_EX_WINDOWEDGE) as isize,
            );
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            desktop.detach();
            DestroyWindow(hwnd);
            assert_eq!(style & (WS_CAPTION | WS_SYSMENU), 0);
            assert_eq!(
                ex & (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW),
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW
            );
            assert_eq!(ex & (WS_EX_APPWINDOW | WS_EX_WINDOWEDGE), 0);
        }
    }
    #[test]
    fn native_styles_preserve_layered_alpha_and_remove_caption() {
        let style = frameless_style(WS_VISIBLE | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME);
        assert_eq!(style & (WS_CAPTION | WS_SYSMENU | WS_THICKFRAME), 0);
        assert_eq!(style & WS_VISIBLE, WS_VISIBLE);
        let ex = desktop_extended_style(WS_EX_APPWINDOW | WS_EX_WINDOWEDGE | WS_EX_TOPMOST);
        assert_eq!(ex & (WS_EX_APPWINDOW | WS_EX_WINDOWEDGE | WS_EX_TOPMOST), 0);
        assert_eq!(
            ex & (WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW),
            WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW
        );
    }
}
