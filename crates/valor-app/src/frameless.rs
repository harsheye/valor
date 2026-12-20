use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWA_TRANSITIONS_FORCEDISABLED},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

pub fn install(context: &eframe::CreationContext<'_>) {
    let Ok(handle) = context.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(window) = handle.as_raw() else {
        return;
    };
    let hwnd = HWND(window.hwnd.get() as *mut _);
    // eframe creates the window on this thread. The subclass holds no app state.
    unsafe {
        if !SetWindowSubclass(hwnd, Some(window_proc), 1, 0).as_bool() {
            tracing::warn!("Could not install frameless window handler");
            return;
        }
        for (attribute, value) in [
            (DWMWA_WINDOW_CORNER_PREFERENCE, 2), // DWMWCP_ROUND
            (DWMWA_BORDER_COLOR, 0xffff_fffe_u32),
            (DWMWA_TRANSITIONS_FORCEDISABLED, 1),
        ] {
            let _ = DwmSetWindowAttribute(hwnd, attribute, (&value as *const u32).cast(), 4);
        }
        let style = GetWindowLongW(hwnd, GWL_STYLE);
        SetWindowLongW(hwnd, GWL_STYLE, style & !(WS_CAPTION.0 as i32));
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

// Undocumented Windows theme messages that can bypass WM_NCPAINT during a drag.
const WM_NCUAHDRAWCAPTION: u32 = 0x00AE;
const WM_NCUAHDRAWFRAME: u32 = 0x00AF;

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    unsafe {
        if msg == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(hwnd, Some(window_proc), id);
        }
        match msg {
            // Valor draws the entire window. Don't let the native caption or
            // frame paint over it between frames of the modal move loop.
            WM_NCPAINT | WM_NCUAHDRAWCAPTION | WM_NCUAHDRAWFRAME => return LRESULT(0),
            // Keep winit's focus events while suppressing DefWindowProc's repaint.
            WM_NCACTIVATE if !IsIconic(hwnd).as_bool() => {
                return DefSubclassProc(hwnd, msg, wp, LPARAM(-1));
            }
            // Strip the caption before winit and Windows apply the new style.
            WM_STYLECHANGING if wp.0 as i32 == GWL_STYLE.0 => {
                (*(lp.0 as *mut STYLESTRUCT)).styleNew &= !WS_CAPTION.0;
            }
            WM_WINDOWPOSCHANGING => {
                let pos = &mut *(lp.0 as *mut WINDOWPOS);
                if !pos.flags.contains(SWP_NOSIZE) {
                    // Do not copy stale player controls into the resized surface.
                    pos.flags |= SWP_NOCOPYBITS;
                }
            }
            _ => {}
        }
        let result = DefSubclassProc(hwnd, msg, wp, lp);
        // Windows can recreate non-client decorations when the fullscreen
        // window activates again after Alt+Tab. Reassert the style and DWM
        // border on activation, then notify Windows to recalculate its frame.
        if msg == WM_ACTIVATE && wp.0 as u32 != WA_INACTIVE {
            let style = GetWindowLongW(hwnd, GWL_STYLE);
            if style & WS_CAPTION.0 as i32 != 0 {
                SetWindowLongW(hwnd, GWL_STYLE, style & !(WS_CAPTION.0 as i32));
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            let color_none = 0xffff_fffe_u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                (&color_none as *const u32).cast(),
                4,
            );
        }
        result
    }
}
