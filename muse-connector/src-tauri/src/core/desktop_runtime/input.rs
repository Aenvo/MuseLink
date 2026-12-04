use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum WindowInput {
    Click { x: u32, y: u32 },
    TypeText { text: String },
    PressKey { key: WindowKey },
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WindowKey {
    Enter,
    Tab,
    Escape,
    Backspace,
    Left,
    Right,
    Up,
    Down,
}

impl WindowInput {
    pub(super) fn is_valid(&self) -> bool {
        match self {
            Self::TypeText { text } => {
                !text.is_empty()
                    && text.encode_utf16().take(257).count() <= 256
                    && !text.chars().any(char::is_control)
            }
            _ => true,
        }
    }

    pub(super) fn audit_name(&self) -> &'static str {
        match self {
            Self::Click { .. } => "click-position",
            Self::TypeText { .. } => "type-text",
            Self::PressKey { .. } => "press-key",
        }
    }
}

#[cfg(windows)]
pub(super) use win32::FrameGeometry;

#[cfg(not(windows))]
#[derive(PartialEq, Eq)]
pub(super) struct FrameGeometry;
#[cfg(not(windows))]
impl FrameGeometry {
    pub(super) fn capture(_: usize, _: u32) -> Option<Self> {
        None
    }
    pub(super) fn matches_image(&self, _: u32, _: u32) -> bool {
        false
    }
    pub(super) fn prepare(
        &self,
        _: usize,
        _: u32,
        _: u32,
        _: u32,
        _: &WindowInput,
    ) -> super::DesktopResult<PendingInput> {
        Err(super::DesktopError(409, "foreground_input_unavailable"))
    }
}
#[cfg(not(windows))]
pub(super) struct PendingInput;
#[cfg(not(windows))]
impl PendingInput {
    pub(super) fn dispatch(self) -> super::Receipt {
        super::Receipt::NOT_DELIVERED
    }
}

#[cfg(windows)]
mod win32 {
    use super::{WindowInput, WindowKey};
    use crate::core::desktop_runtime::{DesktopError, DesktopResult, Receipt};
    use std::mem::size_of;
    use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
    use windows_sys::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
        SetThreadDpiAwarenessContext,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, MAPVK_VK_TO_VSC, MapVirtualKeyW, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN,
        VK_SHIFT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GA_ROOT, GUITHREADINFO, GetAncestor, GetClientRect, GetForegroundWindow, GetGUIThreadInfo,
        GetWindowRect, GetWindowThreadProcessId, IsIconic, PostMessageW, WM_CHAR, WM_KEYDOWN,
        WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WindowFromPoint,
    };

    const WINDOW_NOT_ACTIVE: DesktopError = DesktopError(409, "foreground_input_window_not_active");
    const FOCUS_UNAVAILABLE: DesktopError = DesktopError(409, "foreground_input_focus_unavailable");
    const GEOMETRY_UNAVAILABLE: DesktopError =
        DesktopError(409, "foreground_input_geometry_unavailable");
    const POINT_OUTSIDE: DesktopError = DesktopError(409, "foreground_input_point_outside_window");
    const LEFT_BUTTON_DOWN: usize = 1; // MK_LBUTTON in the mouse message's wParam.

    struct PhysicalCoordinates(DPI_AWARENESS_CONTEXT);
    impl PhysicalCoordinates {
        fn enter() -> Option<Self> {
            let previous =
                unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
            (!previous.is_null()).then_some(Self(previous))
        }
    }
    impl Drop for PhysicalCoordinates {
        fn drop(&mut self) {
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }

    #[derive(PartialEq, Eq)]
    struct Bounds {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    impl From<RECT> for Bounds {
        fn from(r: RECT) -> Self {
            Self {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            }
        }
    }
    impl Bounds {
        fn matches(&self, width: u32, height: u32) -> bool {
            self.right
                .checked_sub(self.left)
                .and_then(|v| u32::try_from(v).ok())
                == Some(width)
                && self
                    .bottom
                    .checked_sub(self.top)
                    .and_then(|v| u32::try_from(v).ok())
                    == Some(height)
        }

        fn contains(&self, p: POINT) -> bool {
            p.x >= self.left && p.x < self.right && p.y >= self.top && p.y < self.bottom
        }
    }

    #[derive(PartialEq, Eq)]
    pub(in super::super) struct FrameGeometry {
        window_bounds: Bounds,
        visible_bounds: Bounds,
        client_bounds: Bounds,
        dpi: u32,
        focus: usize,
    }

    fn within_window(hwnd: HWND, root: HWND, pid: u32) -> bool {
        if hwnd.is_null() || unsafe { GetAncestor(hwnd, GA_ROOT) } != root {
            return false;
        }
        let mut owner = 0;
        unsafe { GetWindowThreadProcessId(hwnd, &mut owner) };
        owner == pid
    }

    impl FrameGeometry {
        #[cfg(all(test, target_arch = "x86_64"))]
        pub(in super::super) fn fixture() -> Self {
            let bounds = || Bounds {
                left: 0,
                top: 0,
                right: 1,
                bottom: 1,
            };
            Self {
                window_bounds: bounds(),
                visible_bounds: bounds(),
                client_bounds: bounds(),
                dpi: 96,
                focus: 0,
            }
        }

        pub(in super::super) fn capture(handle: usize, pid: u32) -> Option<Self> {
            let _dpi = PhysicalCoordinates::enter()?;
            Self::read(handle as HWND, pid).ok()
        }

        fn read(hwnd: HWND, pid: u32) -> DesktopResult<Self> {
            if unsafe { GetForegroundWindow() } != hwnd
                || unsafe { IsIconic(hwnd) } != 0
                || !within_window(hwnd, hwnd, pid)
            {
                return Err(WINDOW_NOT_ACTIVE);
            }
            let mut info = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            if unsafe { GetGUIThreadInfo(0, &mut info) } == 0
                || !info.hwndCapture.is_null()
                || !info.hwndMenuOwner.is_null()
                || !within_window(info.hwndFocus, hwnd, pid)
            {
                return Err(FOCUS_UNAVAILABLE);
            }
            let mut window = RECT::default();
            let mut visible = RECT::default();
            let mut client = RECT::default();
            let dpi = unsafe { GetDpiForWindow(hwnd) };
            if dpi == 0
                || unsafe { GetWindowRect(hwnd, &mut window) } == 0
                || unsafe { GetClientRect(hwnd, &mut client) } == 0
                || unsafe {
                    DwmGetWindowAttribute(
                        hwnd,
                        DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                        (&mut visible as *mut RECT).cast(),
                        size_of::<RECT>() as u32,
                    )
                } < 0
            {
                return Err(GEOMETRY_UNAVAILABLE);
            }
            let mut first = POINT {
                x: client.left,
                y: client.top,
            };
            let mut last = POINT {
                x: client.right,
                y: client.bottom,
            };
            if unsafe { ClientToScreen(hwnd, &mut first) } == 0
                || unsafe { ClientToScreen(hwnd, &mut last) } == 0
            {
                return Err(GEOMETRY_UNAVAILABLE);
            }
            Ok(Self {
                window_bounds: window.into(),
                visible_bounds: visible.into(),
                client_bounds: Bounds {
                    left: first.x,
                    top: first.y,
                    right: last.x,
                    bottom: last.y,
                },
                dpi,
                focus: info.hwndFocus as usize,
            })
        }

        fn image_bounds(&self, width: u32, height: u32) -> Option<&Bounds> {
            // The pinned engine emits the DWM window frame or the full Win32
            // window rectangle. Accept only dimensions with a unique origin.
            match (
                self.visible_bounds.matches(width, height),
                self.window_bounds.matches(width, height),
            ) {
                (true, false) => Some(&self.visible_bounds),
                (false, true) => Some(&self.window_bounds),
                (true, true) if self.visible_bounds == self.window_bounds => {
                    Some(&self.visible_bounds)
                }
                _ => None,
            }
        }

        pub(in super::super) fn matches_image(&self, width: u32, height: u32) -> bool {
            self.image_bounds(width, height).is_some()
        }

        pub(in super::super) fn prepare(
            &self,
            handle: usize,
            pid: u32,
            width: u32,
            height: u32,
            action: &WindowInput,
        ) -> DesktopResult<PendingInput> {
            let _dpi = PhysicalCoordinates::enter().ok_or(GEOMETRY_UNAVAILABLE)?;
            let root = handle as HWND;
            let current = Self::read(root, pid)?;
            if current.focus != self.focus {
                return Err(DesktopError(409, "foreground_input_focus_changed"));
            }
            if &current != self {
                return Err(DesktopError(409, "foreground_input_geometry_changed"));
            }
            if [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
                .iter()
                .any(|key| unsafe { GetAsyncKeyState(i32::from(*key)) } < 0)
            {
                return Err(DesktopError(409, "foreground_input_modifiers_held"));
            }
            let (receiver, messages) = match action {
                WindowInput::Click { x, y } => {
                    let bounds = self
                        .image_bounds(width, height)
                        .ok_or(GEOMETRY_UNAVAILABLE)?;
                    if *x >= width || *y >= height {
                        return Err(POINT_OUTSIDE);
                    }
                    // A matching image has already been bounded to 32 million pixels.
                    let mut point = POINT {
                        x: bounds.left.checked_add(*x as i32).ok_or(POINT_OUTSIDE)?,
                        y: bounds.top.checked_add(*y as i32).ok_or(POINT_OUTSIDE)?,
                    };
                    if !self.client_bounds.contains(point) {
                        return Err(POINT_OUTSIDE);
                    }
                    let hit = unsafe { WindowFromPoint(point) };
                    if !within_window(hit, root, pid) {
                        return Err(DesktopError(409, "foreground_input_point_occluded"));
                    }
                    if unsafe { ScreenToClient(hit, &mut point) } == 0 {
                        return Err(GEOMETRY_UNAVAILABLE);
                    }
                    let x = i16::try_from(point.x).map_err(|_| POINT_OUTSIDE)? as u16;
                    let y = i16::try_from(point.y).map_err(|_| POINT_OUTSIDE)? as u16;
                    let packed = (u32::from(y) << 16 | u32::from(x)) as i32 as isize;
                    (
                        hit,
                        vec![
                            (WM_MOUSEMOVE, 0, packed),
                            (WM_LBUTTONDOWN, LEFT_BUTTON_DOWN, packed),
                            (WM_LBUTTONUP, 0, packed),
                        ],
                    )
                }
                WindowInput::TypeText { text } => (
                    self.focus as HWND,
                    text.encode_utf16()
                        .map(|unit| (WM_CHAR, usize::from(unit), 1))
                        .collect(),
                ),
                WindowInput::PressKey { key } => {
                    let (virtual_key, extended) = match key {
                        WindowKey::Enter => (0x0D, false),
                        WindowKey::Tab => (0x09, false),
                        WindowKey::Escape => (0x1B, false),
                        WindowKey::Backspace => (0x08, false),
                        WindowKey::Left => (0x25, true),
                        WindowKey::Up => (0x26, true),
                        WindowKey::Right => (0x27, true),
                        WindowKey::Down => (0x28, true),
                    };
                    let scan = unsafe { MapVirtualKeyW(virtual_key, MAPVK_VK_TO_VSC) };
                    let packed = 1 | ((scan & 0xff) << 16) | (u32::from(extended) << 24);
                    let messages = vec![
                        (WM_KEYDOWN, virtual_key as usize, packed as isize),
                        (
                            WM_KEYUP,
                            virtual_key as usize,
                            (packed | (3 << 30)) as i32 as isize,
                        ),
                    ];
                    (self.focus as HWND, messages)
                }
            };
            Ok(PendingInput { receiver, messages })
        }
    }

    pub(in super::super) struct PendingInput {
        receiver: HWND,
        messages: Vec<(u32, usize, isize)>,
    }

    impl PendingInput {
        pub(in super::super) fn dispatch(self) -> Receipt {
            for (index, (message, wparam, lparam)) in self.messages.into_iter().enumerate() {
                if unsafe { PostMessageW(self.receiver, message, wparam, lparam) } == 0 {
                    return if index == 0 {
                        Receipt::NOT_DELIVERED
                    } else {
                        Receipt::UNCERTAIN
                    };
                }
            }
            Receipt {
                delivery: "delivered_unverified",
                retry: "unsafe",
                effect: "indeterminate",
            }
        }
    }
}
