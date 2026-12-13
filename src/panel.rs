//! The Flip panel: a small native popup at the cursor to pick what to do with the selected files.
//! Plain Win32 + GDI so it opens instantly. Type to filter, arrows + Enter, Esc or click away to close.

use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicPtr, Ordering};

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::actions::{ACTIONS, Action, Kind, Out, kind_of};
use crate::ui::wide;

pub const CLASS: &str = "flipfile.panel";
const MUTEX: &str = r"Local\flipfile.panel";
/// Tags our WM_COPYDATA hand-off.
const HANDOFF: usize = 0xF11F;
/// The single-instance mutex, held while this process owns the panel.
static OWNER: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(null_mut());

// Layout in device-independent pixels (96 dpi).
const WIDTH: i32 = 380;
const HEADER: i32 = 66;
const SECTION: i32 = 30;
const ROW: i32 = 52;
const CHIP_H: i32 = 32;
const CHIP_GAP: i32 = 6;
const FOOTER: i32 = 36;
const SIDE: i32 = 8;

#[derive(Clone, Copy)]
struct Theme {
    bg: u32,
    text: u32,
    muted: u32,
    line: u32,
    sel: u32,
    chip: u32,
    accent: u32,
}

/// COLORREF is 0x00BBGGRR.
const fn rgb(hex: u32) -> u32 {
    ((hex & 0xFF) << 16) | (hex & 0xFF00) | ((hex >> 16) & 0xFF)
}

const LIGHT: Theme = Theme {
    bg: rgb(0xFFFFFF), text: rgb(0x16161D), muted: rgb(0x6B6B78), line: rgb(0xE8E8EC),
    sel: rgb(0xFFF0E9), chip: rgb(0xF2F2F5), accent: rgb(0xFF5A1F),
};
const DARK: Theme = Theme {
    bg: rgb(0x1F1F23), text: rgb(0xF5F5F7), muted: rgb(0xA0A0AB), line: rgb(0x34343B),
    sel: rgb(0x3B261D), chip: rgb(0x2D2D33), accent: rgb(0xFF6A33),
};

fn system_theme() -> Theme {
    let (key, name) = (wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), wide("AppsUseLightTheme"));
    let (mut light, mut size) = (1u32, 4u32);
    let err = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, null_mut(),
                     &mut light as *mut u32 as *mut _, &mut size)
    };
    if err == 0 && light == 0 { DARK } else { LIGHT }
}

/// Segoe MDL2 Assets glyph (ships with Windows 10 and 11).
fn glyph(a: &Action) -> char {
    match a.id {
        "small" if matches!(a.out, Out::Ext("jpg")) => '\u{E715}', // mail
        "small" => '\u{E72D}',                                      // share
        "mute" => '\u{E74F}',
        "rotate" => '\u{E7AD}',
        "still" => '\u{E722}',
        "level" => '\u{E767}',
        "denoise" => '\u{E720}',
        "half" => '\u{E744}',
        "fit1920" => '\u{E7F4}',
        "clean" => '\u{E72E}',
        _ => '\u{E8A5}',
    }
}

struct Fonts {
    title: HFONT,
    body: HFONT,
    small: HFONT,
    section: HFONT,
    glyph: HFONT,
    big_glyph: HFONT,
}

impl Fonts {
    fn new(dpi: u32) -> Self {
        let f = |px: i32, weight: i32, face: &str| {
            let face = wide(face);
            unsafe {
                CreateFontW(-(px * dpi as i32 / 96), 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0,
                            CLEARTYPE_QUALITY as u32, 0, face.as_ptr())
            }
        };
        Fonts {
            title: f(15, 600, "Segoe UI"),
            body: f(14, 400, "Segoe UI"),
            small: f(12, 400, "Segoe UI"),
            section: f(11, 600, "Segoe UI"),
            glyph: f(16, 400, "Segoe MDL2 Assets"),
            big_glyph: f(22, 400, "Segoe MDL2 Assets"),
        }
    }

    fn delete(&self) {
        for f in [self.title, self.body, self.small, self.section, self.glyph, self.big_glyph] {
            unsafe { DeleteObject(f as HGDIOBJ) };
        }
    }
}

struct Item {
    action: &'static Action,
    rect: RECT,
}

struct Panel {
    files: Vec<PathBuf>,
    /// Opened without files (from Start): a drop zone that stays open until closed.
    sticky: bool,
    title: String,
    subtitle: String,
    /// Actions that work on every selected file, in menu order.
    all: Vec<&'static Action>,
    /// Every file is a kind flipfile knows.
    supported: bool,
    filter: String,
    items: Vec<Item>,
    sel: usize,
    quick_y: Option<i32>,
    formats_y: Option<i32>,
    empty_y: Option<i32>,
    size: (i32, i32),
    dpi: u32,
    fonts: Fonts,
    icon: HICON,
    theme: Theme,
    chosen: Option<&'static Action>,
    closing: bool,
}

fn human_size(bytes: u64) -> String {
    let b = bytes as f64;
    match bytes {
        0..1_000 => format!("{bytes} B"),
        1_000..1_000_000 => format!("{:.0} KB", b / 1e3),
        1_000_000..1_000_000_000 => format!("{:.1} MB", b / 1e6),
        _ => format!("{:.1} GB", b / 1e9),
    }
}

/// Title and subtitle for the header, e.g. ("holiday.mov", "Video · 8.1 MB").
fn describe(files: &[PathBuf]) -> (String, String) {
    if files.is_empty() {
        return ("Drop files here".into(), "Videos, audio and images. Nothing is uploaded.".into());
    }
    let bytes: u64 = files.iter().filter_map(|f| std::fs::metadata(f).ok()).map(|m| m.len()).sum();
    let kinds: Vec<Option<Kind>> = files.iter().map(|f| kind_of(f)).collect();
    let same = kinds.windows(2).all(|w| w[0] == w[1]);
    let (one, many) = match kinds.first().copied().flatten() {
        Some(Kind::Video) if same => ("Video", "videos"),
        Some(Kind::Gif) if same => ("GIF", "GIFs"),
        Some(Kind::Audio) if same => ("Audio", "audio files"),
        Some(Kind::Image) if same => ("Image", "images"),
        _ => ("File", "files"),
    };
    match files {
        [one_file] => (
            one_file.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            format!("{one} · {}", human_size(bytes)),
        ),
        _ => (format!("{} {many}", files.len()), format!("{} {many} · {}", files.len(), human_size(bytes))),
    }
}

/// Actions that work on every file. Format changes stay if at least one file isn't already in it.
fn common_actions(files: &[PathBuf]) -> Vec<&'static Action> {
    if files.is_empty() {
        return Vec::new();
    }
    ACTIONS
        .iter()
        .filter(|a| files.iter().all(|f| kind_of(f).is_some_and(|k| a.kinds.contains(&k))))
        .filter(|a| a.quick() || files.iter().any(|f| a.applies_to(f)))
        .collect()
}

impl Panel {
    fn s(&self, v: i32) -> i32 {
        v * self.dpi as i32 / 96
    }

    /// Add files (dropped or handed over by another flipfile), skipping ones already listed.
    fn add_files(&mut self, more: impl IntoIterator<Item = PathBuf>) {
        for f in more {
            if !self.files.contains(&f) {
                self.files.push(f);
            }
        }
        (self.title, self.subtitle) = describe(&self.files);
        self.all = common_actions(&self.files);
        self.supported = self.files.iter().all(|f| kind_of(f).is_some());
        self.filter.clear();
        self.sel = 0;
    }

    fn close_rect(&self) -> RECT {
        let w = self.size.0;
        RECT { left: w - self.s(42), top: self.s(14), right: w - self.s(12), bottom: self.s(44) }
    }

    fn visible(&self) -> Vec<&'static Action> {
        let f = self.filter.to_lowercase();
        self.all
            .iter()
            .copied()
            .filter(|a| f.is_empty() || [a.label, a.hint, a.id].iter().any(|t| t.to_lowercase().contains(&f)))
            .collect()
    }

    /// Place every item; returns the window size in pixels.
    fn layout(&mut self, hwnd: HWND) -> (i32, i32) {
        let w = self.s(WIDTH);
        let vis = self.visible();
        let (quick, formats): (Vec<_>, Vec<_>) = vis.iter().partition(|a| a.quick());
        self.items.clear();
        self.quick_y = None;
        self.formats_y = None;
        self.empty_y = None;
        let mut y = self.s(HEADER) + self.s(4);
        if !quick.is_empty() {
            self.quick_y = Some(y);
            y += self.s(SECTION);
            for a in quick {
                let rect = RECT { left: self.s(SIDE), top: y, right: w - self.s(SIDE), bottom: y + self.s(ROW) - self.s(2) };
                self.items.push(Item { action: a, rect });
                y += self.s(ROW);
            }
        }
        if !formats.is_empty() {
            self.formats_y = Some(y);
            y += self.s(SECTION);
            let dc = unsafe { GetDC(hwnd) };
            unsafe { SelectObject(dc, self.fonts.body as HGDIOBJ) };
            let left = self.s(SIDE + 8);
            let (mut x, mut row_y) = (left, y);
            for a in formats {
                let label = wide(a.label);
                let mut size = SIZE { cx: 0, cy: 0 };
                unsafe { GetTextExtentPoint32W(dc, label.as_ptr(), label.len() as i32 - 1, &mut size) };
                let cw = size.cx + self.s(28);
                if x + cw > w - left {
                    x = left;
                    row_y += self.s(CHIP_H + CHIP_GAP);
                }
                let rect = RECT { left: x, top: row_y, right: x + cw, bottom: row_y + self.s(CHIP_H) };
                self.items.push(Item { action: a, rect });
                x += cw + self.s(CHIP_GAP);
            }
            unsafe { ReleaseDC(hwnd, dc) };
            y = row_y + self.s(CHIP_H) + self.s(12);
        }
        if self.items.is_empty() {
            self.empty_y = Some(y);
            y += self.s(if self.files.is_empty() { 150 } else { 56 });
        }
        self.sel = self.sel.min(self.items.len().saturating_sub(1));
        self.size = (w, y + self.s(FOOTER));
        self.size
    }

    fn hit(&self, x: i32, y: i32) -> Option<usize> {
        self.items.iter().position(|it| x >= it.rect.left && x < it.rect.right && y >= it.rect.top && y < it.rect.bottom)
    }

    fn paint(&self, dc: HDC) {
        let t = self.theme;
        let (w, h) = self.size;
        let s = |v| self.s(v);
        unsafe {
            fill(dc, RECT { left: 0, top: 0, right: w, bottom: h }, t.bg);
            SetBkMode(dc, TRANSPARENT as i32);

            // header: app icon, file name, kind and size (or the search text)
            DrawIconEx(dc, s(18), s(17), self.icon, s(32), s(32), 0, null_mut(), DI_NORMAL);
            text(dc, self.fonts.title, t.text, &self.title, RECT { left: s(62), top: s(13), right: w - s(16), bottom: s(35) }, DT_LEFT);
            let (sub, color) = match self.filter.is_empty() {
                true => (self.subtitle.clone(), t.muted),
                false => (format!("Search: {}", self.filter), t.accent),
            };
            text(dc, self.fonts.small, color, &sub, RECT { left: s(62), top: s(35), right: w - s(16), bottom: s(53) }, DT_LEFT);
            fill(dc, RECT { left: 0, top: s(HEADER), right: w, bottom: s(HEADER) + 1 }, t.line);

            let section = |label: &str, y: i32| {
                text(dc, self.fonts.section, t.muted, label, RECT { left: s(SIDE + 10), top: y, right: w, bottom: y + s(SECTION) }, DT_LEFT);
            };
            if let Some(y) = self.quick_y {
                section("QUICK ACTIONS", y);
            }
            if let Some(y) = self.formats_y {
                section("CONVERT TO", y);
            }

            for (i, it) in self.items.iter().enumerate() {
                let r = it.rect;
                let selected = i == self.sel;
                if it.action.quick() {
                    if selected {
                        round(dc, r, t.sel, s(8));
                        fill(dc, RECT { left: r.left, top: r.top + s(12), right: r.left + s(3), bottom: r.bottom - s(12) }, t.accent);
                    }
                    let g = glyph(it.action).to_string();
                    text(dc, self.fonts.glyph, t.accent, &g, RECT { left: r.left + s(12), right: r.left + s(40), ..r }, DT_CENTER);
                    text(dc, self.fonts.body, t.text, it.action.label,
                         RECT { left: r.left + s(48), top: r.top + s(6), right: r.right - s(10), bottom: r.top + s(27) }, DT_LEFT);
                    text(dc, self.fonts.small, t.muted, it.action.hint,
                         RECT { left: r.left + s(48), top: r.top + s(26), right: r.right - s(10), bottom: r.bottom - s(4) }, DT_LEFT);
                } else {
                    let (bg, fg) = if selected { (t.accent, rgb(0xFFFFFF)) } else { (t.chip, t.text) };
                    round(dc, r, bg, s(8));
                    text(dc, self.fonts.body, fg, it.action.label, r, DT_CENTER);
                }
            }

            let close = self.close_rect();
            text(dc, self.fonts.glyph, t.muted, "\u{E711}", close, DT_CENTER);
            if let (Some(y), true) = (self.empty_y, self.files.is_empty()) {
                let zone = RECT { left: s(16), top: y + s(4), right: w - s(16), bottom: y + s(140) };
                let pen = CreatePen(PS_DOT, 1, t.muted);
                let old_p = SelectObject(dc, pen as HGDIOBJ);
                let old_b = SelectObject(dc, GetStockObject(NULL_BRUSH));
                RoundRect(dc, zone.left, zone.top, zone.right, zone.bottom, s(12), s(12));
                SelectObject(dc, old_p);
                SelectObject(dc, old_b);
                DeleteObject(pen as HGDIOBJ);
                text(dc, self.fonts.big_glyph, t.accent, "\u{E896}", RECT { top: zone.top + s(24), bottom: zone.top + s(64), ..zone }, DT_CENTER);
                text(dc, self.fonts.body, t.text, "Drag videos, audio or images here",
                     RECT { top: zone.top + s(70), bottom: zone.top + s(94), ..zone }, DT_CENTER);
                text(dc, self.fonts.small, t.muted, "or right-click a file \u{2192} Open in flipfile\u{2026}",
                     RECT { top: zone.top + s(94), bottom: zone.top + s(116), ..zone }, DT_CENTER);
            } else if let Some(y) = self.empty_y {
                let msg = match (self.all.is_empty(), self.supported) {
                    (true, true) => "These files have nothing in common. Try one kind at a time.".to_string(),
                    (true, false) => "flipfile can't work with these files yet.".to_string(),
                    (false, _) => format!("Nothing matches \u{201C}{}\u{201D}", self.filter),
                };
                text(dc, self.fonts.body, t.muted, &msg, RECT { left: 0, top: y, right: w, bottom: y + s(56) }, DT_CENTER);
            }

            let foot = RECT { left: s(18), top: h - s(FOOTER), right: w - s(18), bottom: h - s(2) };
            fill(dc, RECT { left: 0, top: foot.top, right: w, bottom: foot.top + 1 }, t.line);
            text(dc, self.fonts.small, t.muted, "Saved next to the original", foot, DT_LEFT);
            text(dc, self.fonts.small, t.muted, "Type to search · Enter · Esc", foot, DT_RIGHT);
        }
    }
}

unsafe fn fill(dc: HDC, r: RECT, color: u32) {
    unsafe {
        let brush = CreateSolidBrush(color);
        FillRect(dc, &r, brush);
        DeleteObject(brush as HGDIOBJ);
    }
}

unsafe fn round(dc: HDC, r: RECT, color: u32, radius: i32) {
    unsafe {
        let (brush, pen) = (CreateSolidBrush(color), CreatePen(PS_SOLID, 1, color));
        let (old_b, old_p) = (SelectObject(dc, brush as HGDIOBJ), SelectObject(dc, pen as HGDIOBJ));
        RoundRect(dc, r.left, r.top, r.right, r.bottom, radius, radius);
        SelectObject(dc, old_b);
        SelectObject(dc, old_p);
        DeleteObject(brush as HGDIOBJ);
        DeleteObject(pen as HGDIOBJ);
    }
}

unsafe fn text(dc: HDC, font: HFONT, color: u32, s: &str, mut r: RECT, align: DRAW_TEXT_FORMAT) {
    let w = wide(s);
    unsafe {
        SelectObject(dc, font as HGDIOBJ);
        SetTextColor(dc, color);
        DrawTextW(dc, w.as_ptr(), w.len() as i32 - 1, &mut r,
                  align | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX);
    }
}

fn close(hwnd: HWND, p: &mut Panel) {
    if !std::mem::replace(&mut p.closing, true) {
        unsafe { DestroyWindow(hwnd) };
    }
}

fn relayout(hwnd: HWND, p: &mut Panel) {
    let (w, h) = p.layout(hwnd);
    unsafe {
        SetWindowPos(hwnd, null_mut(), 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        InvalidateRect(hwnd, null(), 0);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let p = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut Panel;
    if p.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
    }
    // SAFETY: set by `pick` before the window is shown, freed only after the message loop ends.
    let p = unsafe { &mut *p };
    let (x, y) = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
    match msg {
        WM_PAINT => unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            // draw off-screen, then copy: no flicker while typing
            let (w, h) = p.size;
            let mem = CreateCompatibleDC(dc);
            let bmp = CreateCompatibleBitmap(dc, w, h);
            let old = SelectObject(mem, bmp as HGDIOBJ);
            p.paint(mem);
            BitBlt(dc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
            SelectObject(mem, old);
            DeleteObject(bmp as HGDIOBJ);
            DeleteDC(mem);
            EndPaint(hwnd, &ps);
        },
        WM_ERASEBKGND => return 1,
        WM_MOUSEMOVE => {
            if let Some(i) = p.hit(x, y).filter(|i| *i != p.sel) {
                p.sel = i;
                unsafe { InvalidateRect(hwnd, null(), 0) };
            }
        }
        WM_LBUTTONUP => {
            let c = p.close_rect();
            if x >= c.left && x < c.right && y >= c.top && y < c.bottom {
                close(hwnd, p);
            } else if let Some(i) = p.hit(x, y) {
                p.chosen = Some(p.items[i].action);
                close(hwnd, p);
            }
        }
        WM_KEYDOWN => {
            let n = p.items.len();
            match wp as VIRTUAL_KEY {
                VK_ESCAPE => close(hwnd, p),
                VK_RETURN if n > 0 => {
                    p.chosen = Some(p.items[p.sel].action);
                    close(hwnd, p);
                }
                VK_DOWN | VK_RIGHT | VK_TAB if n > 0 => p.sel = (p.sel + 1) % n,
                VK_UP | VK_LEFT if n > 0 => p.sel = (p.sel + n - 1) % n,
                _ => return 0,
            }
            unsafe { InvalidateRect(hwnd, null(), 0) };
        }
        WM_CHAR => {
            let c = char::from_u32(wp as u32).unwrap_or('\0');
            if c == '\u{8}' {
                p.filter.pop();
            } else if !c.is_control() {
                p.filter.push(c);
            } else {
                return 0;
            }
            p.sel = 0;
            relayout(hwnd, p);
        }
        // clicked elsewhere: a popup goes away, the drop zone stays
        WM_ACTIVATE if (wp & 0xFFFF) as u32 == WA_INACTIVE && !p.sticky => close(hwnd, p),
        // the drop zone can be dragged around by its header
        WM_NCHITTEST if p.sticky => {
            let mut pt = POINT { x, y };
            unsafe { ScreenToClient(hwnd, &mut pt) };
            let c = p.close_rect();
            let on_close = pt.x >= c.left && pt.x < c.right && pt.y >= c.top && pt.y < c.bottom;
            return if pt.y < p.s(HEADER) && !on_close { HTCAPTION as LRESULT } else { HTCLIENT as LRESULT };
        }
        WM_DROPFILES => {
            let drop = wp as HDROP;
            let count = unsafe { DragQueryFileW(drop, u32::MAX, null_mut(), 0) };
            let files: Vec<PathBuf> = (0..count)
                .map(|i| {
                    let len = unsafe { DragQueryFileW(drop, i, null_mut(), 0) } as usize;
                    let mut buf = vec![0u16; len + 1];
                    unsafe { DragQueryFileW(drop, i, buf.as_mut_ptr(), buf.len() as u32) };
                    PathBuf::from(String::from_utf16_lossy(&buf[..len]))
                })
                .collect();
            unsafe { DragFinish(drop) };
            p.add_files(files);
            relayout(hwnd, p);
            unsafe { SetForegroundWindow(hwnd) };
        }
        WM_COPYDATA => {
            // SAFETY: WM_COPYDATA's lParam is a COPYDATASTRUCT valid for this call.
            let cds = unsafe { &*(lp as *const COPYDATASTRUCT) };
            if cds.dwData != HANDOFF || p.closing {
                return 0;
            }
            let data = unsafe { std::slice::from_raw_parts(cds.lpData as *const u16, cds.cbData as usize / 2) };
            p.add_files(String::from_utf16_lossy(data).split('\n').filter(|l| !l.is_empty()).map(PathBuf::from));
            relayout(hwnd, p);
            return 1;
        }
        WM_DPICHANGED => {
            p.dpi = ((wp >> 16) & 0xFFFF) as u32;
            p.fonts.delete();
            p.fonts = Fonts::new(p.dpi);
            relayout(hwnd, p);
        }
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    0
}

/// Give `files` to a panel another flipfile process is showing (Explorer starts one process per
/// selected file). Returns false if this process should show the panel itself.
pub fn hand_off(files: &[PathBuf]) -> bool {
    let name = wide(MUTEX);
    unsafe {
        let mutex = CreateMutexW(null(), 0, name.as_ptr());
        if GetLastError() != ERROR_ALREADY_EXISTS {
            OWNER.store(mutex, Ordering::SeqCst);
            return false;
        }
        CloseHandle(mutex);
    }
    let joined: Vec<u16> = files.iter().map(|f| f.to_string_lossy()).collect::<Vec<_>>().join("\n").encode_utf16().collect();
    let cds = COPYDATASTRUCT { dwData: HANDOFF, cbData: (joined.len() * 2) as u32, lpData: joined.as_ptr() as *mut _ };
    let class = wide(CLASS);
    // the owner may still be creating its window: retry for a moment
    for _ in 0..75 {
        let hwnd = unsafe { FindWindowW(class.as_ptr(), null()) };
        if !hwnd.is_null() && unsafe { SendMessageW(hwnd, WM_COPYDATA, 0, &cds as *const _ as LPARAM) } == 1 {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    false
}

/// Show the panel for `files` at the cursor, or an empty drop zone if there are none.
/// Returns the chosen action and every file it applies to, or None if dismissed.
pub fn pick(files: Vec<PathBuf>) -> Option<(&'static Action, Vec<PathBuf>)> {
    let class = wide(CLASS);
    let title = wide("flipfile");
    unsafe {
        let inst = GetModuleHandleW(null());
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DROPSHADOW,
            lpfnWndProc: Some(wndproc),
            hInstance: inst,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&wc);

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        let sticky = files.is_empty();
        // the drop zone gets a taskbar button; the popup doesn't
        let ex = if sticky { WS_EX_TOPMOST } else { WS_EX_TOPMOST | WS_EX_TOOLWINDOW };
        let hwnd = CreateWindowExW(ex, class.as_ptr(), title.as_ptr(), WS_POPUP,
                                   pt.x, pt.y, 1, 1, null_mut(), null_mut(), inst, null());
        if hwnd.is_null() {
            return None;
        }
        DragAcceptFiles(hwnd, 1);
        let dpi = GetDpiForWindow(hwnd).max(96);
        let (title, subtitle) = describe(&files);
        let panel = Box::into_raw(Box::new(Panel {
            all: common_actions(&files),
            supported: files.iter().all(|f| kind_of(f).is_some()),
            files,
            sticky,
            title,
            subtitle,
            filter: String::new(),
            items: Vec::new(),
            sel: 0,
            quick_y: None,
            formats_y: None,
            empty_y: None,
            size: (0, 0),
            dpi,
            fonts: Fonts::new(dpi),
            icon: LoadImageW(inst, 1 as _, IMAGE_ICON, 32 * dpi as i32 / 96, 32 * dpi as i32 / 96, LR_DEFAULTCOLOR) as HICON,
            theme: system_theme(),
            chosen: None,
            closing: false,
        }));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, panel as isize);
        let (w, h) = (*panel).layout(hwnd);

        // open just above-left of the cursor, kept inside the monitor's work area
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut mi);
        let wa = mi.rcWork;
        let (x, y) = match sticky {
            true => ((wa.left + wa.right - w) / 2, (wa.top + wa.bottom - h) / 3),
            false => (pt.x - (*panel).s(24), pt.y - (*panel).s(20)),
        };
        let x = x.clamp(wa.left, (wa.right - w).max(wa.left));
        let y = y.clamp(wa.top, (wa.bottom - h).max(wa.top));
        let corner = DWMWCP_ROUND;
        DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &corner as *const _ as *const _, 4);
        SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_SHOWWINDOW);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let panel = Box::from_raw(panel);
        panel.fonts.delete();
        DestroyIcon(panel.icon);
        // let the next "Open in flipfile…" show its own panel while we convert
        let owner = OWNER.swap(null_mut(), Ordering::SeqCst);
        if !owner.is_null() {
            CloseHandle(owner);
        }
        let files = panel.files;
        panel.chosen.map(|a| (a, files))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn mixed_selections_only_get_shared_actions() {
        let ids = |names: &[&str]| common_actions(&paths(names)).iter().map(|a| a.id).collect::<Vec<_>>();
        let videos = ids(&["a.mp4", "b.mov"]);
        assert!(videos.contains(&"small") && videos.contains(&"mp4"), "{videos:?}");
        assert!(!ids(&["a.mp4"]).contains(&"mp4"), "mp4 -> mp4 offered");
        let video_and_audio = ids(&["a.mp4", "b.wav"]);
        assert_eq!(video_and_audio, vec!["mp3", "wav"]);
        assert!(ids(&["a.mp4", "b.png"]).is_empty());
        assert!(ids(&["notes.txt"]).is_empty());
        assert!(ids(&[]).is_empty(), "empty drop zone offers actions");
    }

    #[test]
    fn header_describes_selection() {
        assert_eq!(describe(&paths(&["C:/x/holiday.mov"])).0, "holiday.mov");
        assert!(describe(&paths(&["a.mp4", "b.mov"])).1.starts_with("2 videos"));
        assert!(describe(&paths(&["a.mp4", "b.png"])).1.starts_with("2 files"));
        assert_eq!(human_size(8_062_591), "8.1 MB");
    }
}
