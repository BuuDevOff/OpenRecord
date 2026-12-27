//! The notice's window and the sound's playback. The only unsafe code of
//! the clip notice.

#![allow(unsafe_code)]
#![deny(clippy::undocumented_unsafe_blocks)]

use std::sync::mpsc::Receiver;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use ::windows::core::{w, PCWSTR};
use ::windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use ::windows::Win32::Graphics::Dwm::DwmFlush;
use ::windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW, GdiFlush,
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, SelectObject, SetBkMode, SetTextColor,
    AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    BLENDFUNCTION, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_END_ELLIPSIS,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, HBITMAP, HDC, HGDIOBJ, MONITORINFO,
    MONITOR_DEFAULTTOPRIMARY, OUT_DEFAULT_PRECIS, TRANSPARENT,
};
use ::windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
use ::windows::Win32::System::LibraryLoader::GetModuleHandleW;
use ::windows::Win32::UI::HiDpi::GetDpiForWindow;
use ::windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow, DispatchMessageW, DrawIconEx,
    GetForegroundWindow, LoadImageW, PeekMessageW, RegisterClassExW, ShowWindow,
    UpdateLayeredWindow, DI_NORMAL, HICON, IMAGE_ICON, LR_DEFAULTCOLOR, MSG, PM_REMOVE,
    SW_SHOWNOACTIVATE, ULW_ALPHA, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use openrecord_application::ports::clip_notice::ClipNews;
use openrecord_application::ports::system_motion::SystemMotion;

use super::card::{self, Course, Picture, Pose};
use crate::motion::SystemAnimations;

const CLASS: PCWSTR = w!("OpenRecordClipNotice");

/// How often the thread handles the window's messages while it holds still.
const TICK: Duration = Duration::from_millis(100);
/// The shortest time between two pictures.
const FRAME: Duration = Duration::from_millis(4);

/// From the display's edges to the card at 96 DPI.
const MARGIN: f32 = 24.0;

/// The program's icon: the resource the desktop app embeds, and the side of
/// the largest picture in it.
const ICON: u16 = 1;
const ICON_SIDE: usize = 256;

/// Blue, green and red.
const TEXT: [u8; 3] = [247, 242, 244];
const DIM: [u8; 3] = [190, 178, 182];

/// Show `news` for `length`. One that comes to `queue` while it stands takes
/// its place, for as long.
pub(super) fn show(news: ClipNews, length: Duration, queue: &Receiver<ClipNews>) {
    let mut next = Some(news);
    let mut before = None;
    while let Some(news) = next.take() {
        let Some(mut notice) = Notice::open(&news) else {
            return;
        };
        let course = Course {
            length,
            replaces: before.is_some(),
            reduced: SystemAnimations.reduces_motion() == Some(true),
        };
        let start = Instant::now();
        while let Some((pose, holds)) = course.at(start.elapsed()) {
            notice.pose(pose);
            // The one replaced goes once this one is there.
            drop(before.take());
            pump();
            let Some(holds) = holds else {
                next_frame();
                continue;
            };
            if let Ok(newer) = queue.recv_timeout(holds.min(TICK)) {
                next = Some(newer);
                break;
            }
        }
        before = Some(notice);
    }
}

/// Wait until the display shows the picture just drawn.
fn next_frame() {
    let start = Instant::now();
    // SAFETY: no arguments; it returns at the next composition.
    let _ = unsafe { DwmFlush() };
    // It returns at once when nothing is composed.
    if let Some(left) = FRAME.checked_sub(start.elapsed()) {
        std::thread::sleep(left);
    }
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

/// The window of one notice, destroyed with it.
struct Notice {
    window: HWND,
    /// Where its picture goes when it stands still.
    place: POINT,
    scale: f32,
    canvas: Canvas,
    /// The card with its text, without the logo.
    card: Vec<[u8; 4]>,
    logo: Option<Picture>,
    shown: Option<Pose>,
}

impl Notice {
    /// The notice of `news` at the top right of the display the window in
    /// front is on. Nothing shows before its first [`Self::pose`].
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_precision_loss
    )]
    fn open(news: &ClipNews) -> Option<Self> {
        let area = display_in_front()?;
        let window = window_at(area)?;
        // SAFETY: the window just created, on its display.
        let scale = unsafe { GetDpiForWindow(window) }.max(96) as f32 / 96.0;
        let tall = !news.detail.is_empty();
        let (width, height) = card::size(tall, scale);
        let Some(canvas) = Canvas::new(width, height) else {
            // SAFETY: the window was created on this thread.
            let _ = unsafe { DestroyWindow(window) };
            return None;
        };
        let around = MARGIN - card::SHADOW;
        let mut notice = Self {
            window,
            place: POINT {
                x: area.right - width as i32 - (around * scale) as i32,
                y: area.top + (around * scale) as i32,
            },
            scale,
            canvas,
            card: vec![[0; 4]; width * height],
            logo: logo(scale),
            shown: None,
        };
        card::paint_card(&mut notice.card, width, scale, news.saved);
        if tall {
            notice.write(&news.title, (15.0, 38.0), 15.0, 600, TEXT);
            notice.write(&news.detail, (38.0, 60.0), 13.0, 400, DIM);
        } else {
            notice.write(&news.title, (0.0, card::SHORT), 15.0, 600, TEXT);
        }
        Some(notice)
    }

    /// Write one line on the card, between two heights from its top.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss
    )]
    fn write(&mut self, text: &str, rows: (f32, f32), size: f32, weight: i32, colour: [u8; 3]) {
        let at = |length: f32| (length * self.scale).round() as usize;
        let place = (
            at(card::SHADOW + card::TEXT_LEFT),
            at(card::SHADOW + rows.0),
        );
        let (across, down) = (
            at(card::WIDTH - card::TEXT_LEFT - 16.0) * card::FINER,
            at(rows.1 - rows.0) * card::FINER,
        );
        let Some(mut large) = Canvas::new(across, down) else {
            return;
        };
        let size = size * self.scale * card::FINER as f32;
        write(&large, text, size as i32, weight);
        let width = self.canvas.width;
        card::paint_text(&mut self.card, width, place, large.pixels(), across, colour);
    }

    /// Show the notice in `pose`. Its picture is drawn again only when the
    /// logo changed; Windows moves and fades it.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        clippy::float_cmp
    )]
    fn pose(&mut self, pose: Pose) {
        if self.shown == Some(pose) {
            return;
        }
        if self.shown.is_none_or(|shown| shown.logo != pose.logo) {
            let width = self.canvas.width;
            let pixels = self.canvas.pixels();
            pixels.copy_from_slice(&self.card);
            if let Some(logo) = &self.logo {
                card::paint_logo(pixels, width, self.scale, logo, pose.logo);
            }
        }
        let place = POINT {
            x: self.place.x + (pose.offset * self.scale).round() as i32,
            y: self.place.y,
        };
        let size = SIZE {
            cx: self.canvas.width as i32,
            cy: self.canvas.height as i32,
        };
        let origin = POINT::default();
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: (pose.opacity * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..BLENDFUNCTION::default()
        };
        // SAFETY: this thread's layered window and a memory context of
        // `size` with premultiplied pixels; the structures outlive the call.
        let _ = unsafe {
            UpdateLayeredWindow(
                self.window,
                None,
                Some(&raw const place),
                Some(&raw const size),
                Some(self.canvas.context),
                Some(&raw const origin),
                COLORREF(0),
                Some(&raw const blend),
                ULW_ALPHA,
            )
        };
        if self.shown.is_none() {
            // SAFETY: this thread's window, shown without the focus.
            let _ = unsafe { ShowWindow(self.window, SW_SHOWNOACTIVATE) };
        }
        self.shown = Some(pose);
    }
}

impl Drop for Notice {
    fn drop(&mut self) {
        // SAFETY: the window was created on this thread and not destroyed.
        let _ = unsafe { DestroyWindow(self.window) };
        pump();
    }
}

/// The display of the window in front, or the main one.
fn display_in_front() -> Option<RECT> {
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
    unsafe { GetMonitorInfoW(monitor, &raw mut info) }
        .as_bool()
        .then_some(info.rcMonitor)
}

/// A hidden layered window on the display `area`, above the others, that
/// takes neither the focus nor a click.
fn window_at(area: RECT) -> Option<HWND> {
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
    // SAFETY: a registered class, static strings, no parent and no data.
    unsafe {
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
    .ok()
}

/// The notice's window procedure. Its picture is given to Windows whole:
/// there is nothing to paint.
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
    // SAFETY: the arguments Windows gave.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// The program's icon at the size it has at `scale`; none in a program
/// without one, such as a test.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn logo(scale: f32) -> Option<Picture> {
    let side = i32::try_from(ICON_SIDE).ok()?;
    let mut canvas = Canvas::new(ICON_SIDE, ICON_SIDE)?;
    // SAFETY: this program's module and the number of a resource, which
    // `LoadImageW` takes in place of a name. The icon is drawn whole in a
    // bitmap of its size, then freed.
    let drawn = unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        let name = PCWSTR(usize::from(ICON) as *const u16);
        let icon = LoadImageW(
            Some(instance.into()),
            name,
            IMAGE_ICON,
            side,
            side,
            LR_DEFAULTCOLOR,
        )
        .ok()?;
        let icon = HICON(icon.0);
        let drawn = DrawIconEx(canvas.context, 0, 0, icon, side, side, 0, None, DI_NORMAL);
        let _ = DestroyIcon(icon);
        drawn
    };
    drawn.ok()?;
    let picture = Picture {
        side: ICON_SIDE,
        pixels: canvas.pixels().to_vec(),
    };
    Some(picture.shrunk((card::LOGO * scale).round() as usize))
}

/// A bitmap in memory and the context that draws in it, from the top row.
struct Canvas {
    context: HDC,
    bitmap: HBITMAP,
    /// What the context held before.
    before: HGDIOBJ,
    pixels: *mut [u8; 4],
    width: usize,
    height: usize,
}

impl Canvas {
    /// A clear bitmap of `width` by `height`.
    fn new(width: usize, height: usize) -> Option<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).ok()?,
                biWidth: i32::try_from(width).ok()?,
                biHeight: -i32::try_from(height).ok()?,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..BITMAPINFOHEADER::default()
            },
            ..BITMAPINFO::default()
        };
        let mut pixels = std::ptr::null_mut();
        // SAFETY: `info` describes a bitmap without a palette; the context
        // and the bitmap are freed on drop, or here when one is missing.
        unsafe {
            let context = CreateCompatibleDC(None);
            if context.is_invalid() {
                return None;
            }
            let bitmap = CreateDIBSection(
                Some(context),
                &raw const info,
                DIB_RGB_COLORS,
                &raw mut pixels,
                None,
                0,
            );
            let Some(bitmap) = bitmap.ok().filter(|_| !pixels.is_null()) else {
                let _ = DeleteDC(context);
                return None;
            };
            Some(Self {
                context,
                bitmap,
                before: SelectObject(context, bitmap.into()),
                pixels: pixels.cast(),
                width,
                height,
            })
        }
    }

    fn pixels(&mut self) -> &mut [[u8; 4]] {
        // SAFETY: the bitmap holds `width * height` pixels of four bytes
        // and lives as long as `self`; GDI has finished drawing in it.
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.pixels, self.width * self.height)
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: made by `new` and used by nothing else now.
        unsafe {
            SelectObject(self.context, self.before);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.context);
        }
    }
}

/// Write `text` in white across `canvas`, which is clear.
fn write(canvas: &Canvas, text: &str, size: i32, weight: i32) {
    let context = canvas.context;
    let mut area = RECT {
        right: i32::try_from(canvas.width).unwrap_or(0),
        bottom: i32::try_from(canvas.height).unwrap_or(0),
        ..RECT::default()
    };
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    if wide.is_empty() {
        return;
    }
    // SAFETY: a memory context; `wide` and `area` outlive the calls and
    // `DrawTextW` is given the length; without DT_MODIFYSTRING it does not
    // write to the text. The font is put back, then freed.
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
            ANTIALIASED_QUALITY,
            0,
            w!("Segoe UI"),
        );
        let old = SelectObject(context, font.into());
        SetBkMode(context, TRANSPARENT);
        SetTextColor(context, COLORREF(0x00FF_FFFF));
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
