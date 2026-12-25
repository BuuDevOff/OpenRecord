//! The notice's window and the sound's playback. The only unsafe code of
//! the clip notice.

#![allow(unsafe_code)]
#![deny(clippy::undocumented_unsafe_blocks)]

use std::cell::RefCell;
use std::sync::mpsc::Receiver;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use ::windows::core::{w, PCWSTR};
use ::windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use ::windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateRoundRectRgn, CreateSolidBrush, DeleteObject, DrawTextW,
    EndPaint, FillRect, GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, SelectObject,
    SetBkMode, SetTextColor, SetWindowRgn, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, HDC, MONITORINFO,
    MONITOR_DEFAULTTOPRIMARY, OUT_DEFAULT_PRECIS, PAINTSTRUCT, TRANSPARENT,
};
use ::windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
use ::windows::Win32::System::LibraryLoader::GetModuleHandleW;
use ::windows::Win32::UI::HiDpi::GetDpiForWindow;
use ::windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetForegroundWindow,
    PeekMessageW, RegisterClassExW, SetLayeredWindowAttributes, SetWindowPos, ShowWindow,
    HWND_TOPMOST, LWA_ALPHA, MSG, PM_REMOVE, SWP_NOACTIVATE, SW_SHOWNOACTIVATE, WM_PAINT,
    WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use openrecord_application::ports::clip_notice::ClipNews;

const CLASS: PCWSTR = w!("OpenRecordClipNotice");

/// How often the thread looks for a newer notice while one shows.
const TICK: Duration = Duration::from_millis(30);

/// The notice at 96 DPI, in pixels.
const WIDTH: i32 = 320;
const HEIGHT: i32 = 44;
const TALL: i32 = 66;
const MARGIN: i32 = 24;
const PADDING: i32 = 16;
/// The bar at its left edge.
const BAR: i32 = 4;

/// Colours as `0x00BBGGRR`: the app's graphite, its text, its violet and
/// its red.
const BACKGROUND: COLORREF = COLORREF(0x0020_1618);
const TEXT: COLORREF = COLORREF(0x00F7_F2F4);
const DIM: COLORREF = COLORREF(0x00BE_B2B6);
const SAVED: COLORREF = COLORREF(0x00FF_6C9B);
const FAILED: COLORREF = COLORREF(0x006B_5CF2);

thread_local! {
    /// What the window of this thread draws, and its scale's DPI.
    static DRAWN: RefCell<Option<(ClipNews, i32)>> = const { RefCell::new(None) };
}

/// Show `news` for `length`, or until `queue` holds a newer one, which is
/// returned.
pub(super) fn show(
    news: &ClipNews,
    length: Duration,
    queue: &Receiver<ClipNews>,
) -> Option<ClipNews> {
    let window = open(news);
    let until = Instant::now() + length;
    let mut newer = None;
    while newer.is_none() && Instant::now() < until {
        pump();
        newer = queue.recv_timeout(TICK).ok();
    }
    if let Some(window) = window {
        // SAFETY: the window was created on this thread and not destroyed.
        let _ = unsafe { DestroyWindow(window) };
        pump();
    }
    DRAWN.with(|drawn| drawn.borrow_mut().take());
    newer
}

/// Handle what the window was sent.
fn pump() {
    let mut message = MSG::default();
    // SAFETY: `message` outlives both calls; only this thread's messages.
    while unsafe { PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
        // SAFETY: a message just read.
        unsafe { DispatchMessageW(&raw const message) };
    }
}

/// The notice's window, shown at the top right of the display the window
/// in front is on.
fn open(news: &ClipNews) -> Option<HWND> {
    static CLASS_REGISTERED: OnceLock<bool> = OnceLock::new();
    // SAFETY: the handle of this program's own module.
    let instance = unsafe { GetModuleHandleW(None) }.ok()?;
    let registered = *CLASS_REGISTERED.get_or_init(|| {
        let class = WNDCLASSEXW {
            cbSize: u32::try_from(size_of::<WNDCLASSEXW>()).unwrap_or(0),
            lpfnWndProc: Some(procedure),
            hInstance: instance.into(),
            lpszClassName: CLASS,
            ..WNDCLASSEXW::default()
        };
        // SAFETY: a complete class whose name and procedure are static.
        unsafe { RegisterClassExW(&raw const class) != 0 }
    });
    if !registered {
        return None;
    }
    // SAFETY: no arguments; a null window is allowed below.
    let front = unsafe { GetForegroundWindow() };
    let monitor = if front.is_invalid() {
        // SAFETY: a plain query.
        unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) }
    } else {
        // SAFETY: a plain query; a window gone since gives the main display.
        unsafe { MonitorFromWindow(front, MONITOR_DEFAULTTOPRIMARY) }
    };
    let mut info = MONITORINFO {
        cbSize: u32::try_from(size_of::<MONITORINFO>()).unwrap_or(0),
        ..MONITORINFO::default()
    };
    // SAFETY: `info` says its size and outlives the call.
    if !unsafe { GetMonitorInfoW(monitor, &raw mut info) }.as_bool() {
        return None;
    }
    let area = info.rcMonitor;
    // SAFETY: a registered class, static strings, no parent and no data.
    let window = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            CLASS,
            w!(""),
            WS_POPUP,
            area.left,
            area.top,
            1,
            1,
            None,
            None,
            Some(instance.into()),
            None,
        )
    }
    .ok()?;
    // SAFETY: the window just created, on its display.
    let dpi = i32::try_from(unsafe { GetDpiForWindow(window) })
        .unwrap_or(96)
        .max(96);
    let scaled = |length: i32| length * dpi / 96;
    let height = if news.detail.is_empty() { HEIGHT } else { TALL };
    let (width, height, margin) = (scaled(WIDTH), scaled(height), scaled(MARGIN));
    DRAWN.with(|drawn| *drawn.borrow_mut() = Some((news.clone(), dpi)));
    // SAFETY: the window is this thread's; the region goes to it, which
    // frees it.
    unsafe {
        let _ = SetLayeredWindowAttributes(window, COLORREF(0), 240, LWA_ALPHA);
        let round = scaled(12);
        let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, round, round);
        SetWindowRgn(window, Some(region), false);
        let _ = SetWindowPos(
            window,
            Some(HWND_TOPMOST),
            area.right - width - margin,
            area.top + margin,
            width,
            height,
            SWP_NOACTIVATE,
        );
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
    }
    Some(window)
}

/// The notice's window procedure: it draws and does nothing else.
///
/// # Safety
///
/// Called by Windows alone, for a window of [`CLASS`].
unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message != WM_PAINT {
        // SAFETY: the arguments Windows gave.
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    }
    let mut paint = PAINTSTRUCT::default();
    // SAFETY: inside WM_PAINT, ended below.
    let context = unsafe { BeginPaint(window, &raw mut paint) };
    DRAWN.with(|drawn| {
        if let Ok(drawn) = drawn.try_borrow() {
            if let Some((news, dpi)) = drawn.as_ref() {
                draw(context, news, *dpi);
            }
        }
    });
    // SAFETY: the structure BeginPaint filled.
    let _ = unsafe { EndPaint(window, &raw const paint) };
    LRESULT(0)
}

fn draw(context: HDC, news: &ClipNews, dpi: i32) {
    let scaled = |length: i32| length * dpi / 96;
    let tall = !news.detail.is_empty();
    let (width, height) = (scaled(WIDTH), scaled(if tall { TALL } else { HEIGHT }));
    let all = RECT {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    };
    fill(context, &all, BACKGROUND);
    let bar = RECT {
        right: scaled(BAR),
        ..all
    };
    fill(context, &bar, if news.saved { SAVED } else { FAILED });
    let line = |top: i32, bottom: i32| RECT {
        left: scaled(PADDING),
        top: scaled(top),
        right: width - scaled(PADDING),
        bottom: scaled(bottom),
    };
    if tall {
        write(context, &news.title, line(9, 33), scaled(15), 600, TEXT);
        write(context, &news.detail, line(33, 57), scaled(13), 400, DIM);
    } else {
        write(context, &news.title, line(0, HEIGHT), scaled(15), 600, TEXT);
    }
}

fn fill(context: HDC, area: &RECT, colour: COLORREF) {
    // SAFETY: a context being painted; the brush is freed once used.
    unsafe {
        let brush = CreateSolidBrush(colour);
        FillRect(context, area, brush);
        let _ = DeleteObject(brush.into());
    }
}

fn write(context: HDC, text: &str, mut area: RECT, size: i32, weight: i32, colour: COLORREF) {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    if wide.is_empty() {
        return;
    }
    // SAFETY: a context being painted; `wide` and `area` outlive the calls
    // and `DrawTextW` is given the length; without DT_MODIFYSTRING it does
    // not write to the text. The font is put back, then freed.
    unsafe {
        let font = CreateFontW(
            -size,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        );
        let old = SelectObject(context, font.into());
        SetBkMode(context, TRANSPARENT);
        SetTextColor(context, colour);
        DrawTextW(
            context,
            &mut wide,
            &raw mut area,
            DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
        SelectObject(context, old);
        let _ = DeleteObject(font.into());
    }
}

/// Play `file`, a WAV file, on the default output without waiting.
pub(super) fn play(file: &'static [u8]) {
    // SAFETY: with SND_MEMORY the pointer is that of a WAV file, which
    // must live as long as it plays: it is static.
    let _ = unsafe {
        PlaySoundW(
            PCWSTR(file.as_ptr().cast()),
            None,
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        )
    };
}
