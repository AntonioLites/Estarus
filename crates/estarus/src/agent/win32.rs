//! Las llamadas Win32 del control del ordenador, port de las secciones
//! `Win32` de `Estarus/internal/estarus/computer_use.go` (SendInput, GDI para
//! capturas, enumeración de monitores y ventanas) y `computer_use_uia.go`
//! queda para un módulo aparte. Todo viaja tras `windows-sys` con unsafe
//! acotado a este módulo; el lazo lo consume a través del trait
//! `ComputerUseExec` (computer_use.rs).

#![allow(unsafe_code)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi as gdi;
use windows_sys::Win32::UI::Input::KeyboardAndMouse as kb;
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

// ---------------------------------------------------------------------------
// Constantes (computer_use.go const block)
// ---------------------------------------------------------------------------

const SM_XVIRTUALSCREEN: i32 = 76;
const SM_YVIRTUALSCREEN: i32 = 77;
const SM_CXVIRTUALSCREEN: i32 = 78;
const SM_CYVIRTUALSCREEN: i32 = 79;

const MOUSEEVENTF_MOVE: u32 = 0x0001;
const MOUSEEVENTF_LEFTDOWN: u32 = 0x0002;
const MOUSEEVENTF_LEFTUP: u32 = 0x0004;
const MOUSEEVENTF_RIGHTDOWN: u32 = 0x0008;
const MOUSEEVENTF_RIGHTUP: u32 = 0x0010;
const MOUSEEVENTF_MIDDLEDOWN: u32 = 0x0020;
const MOUSEEVENTF_MIDDLEUP: u32 = 0x0040;
const MOUSEEVENTF_WHEEL: u32 = 0x0800;
const MOUSEEVENTF_HWHEEL: u32 = 0x1000;
const MOUSEEVENTF_ABSOLUTE: u32 = 0x8000;
const MOUSEEVENTF_VIRTUALDESK: u32 = 0x4000;

const KEYEVENTF_EXTENDEDKEY: u32 = 0x0001;
const KEYEVENTF_KEYUP: u32 = 0x0002;
const KEYEVENTF_UNICODE: u32 = 0x0004;

const SRCCOPY: u32 = 0x00CC_0020;
const PW_RENDERFULLCONTENT: u32 = 2;

const MAX_TYPE_RUNES: usize = 8192;
/// `screenshotMaxWidth`.
pub const SCREENSHOT_MAX_WIDTH: i32 = 2560;

const MONITORINFOF_PRIMARY: u32 = 0x00000001;

// ---------------------------------------------------------------------------
// SendInput (mouseINPUT/keyboardINPUT del Go; windows-sys da las structs
// MOUSEINPUT/KEYBDINPUT reales)
// ---------------------------------------------------------------------------

/// `sendMouseInput`.
pub fn send_mouse_input(dx: i32, dy: i32, data: u32, flags: u32) -> Result<(), String> {
    let mut mouse: kb::MOUSEINPUT = unsafe { std::mem::zeroed() };
    mouse.dx = dx;
    mouse.dy = dy;
    mouse.mouseData = data;
    mouse.dwFlags = flags;
    let mut input: kb::INPUT = unsafe { std::mem::zeroed() };
    input.r#type = kb::INPUT_MOUSE;
    input.Anonymous.mi = mouse;
    let ret = unsafe { kb::SendInput(1, &input, std::mem::size_of::<kb::INPUT>() as i32) };
    if ret != 1 {
        return Err("SendInput ratón falló".to_string());
    }
    Ok(())
}

/// `sendKeyInput`.
pub fn send_key_input(vk: u16, scan: u16, flags: u32) -> Result<(), String> {
    let mut keyboard: kb::KEYBDINPUT = unsafe { std::mem::zeroed() };
    keyboard.wVk = vk;
    keyboard.wScan = scan;
    keyboard.dwFlags = flags;
    let mut input: kb::INPUT = unsafe { std::mem::zeroed() };
    input.r#type = kb::INPUT_KEYBOARD;
    input.Anonymous.ki = keyboard;
    let ret = unsafe { kb::SendInput(1, &input, std::mem::size_of::<kb::INPUT>() as i32) };
    if ret != 1 {
        return Err("SendInput teclado falló".to_string());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Geometría
// ---------------------------------------------------------------------------

/// `virtualScreenOriginSize`: el escritorio virtual completo (todos los
/// monitores), con el origen que puede ser negativo.
pub fn virtual_screen_origin_size() -> (i32, i32, i32, i32) {
    unsafe {
        let x = wm::GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y = wm::GetSystemMetrics(SM_YVIRTUALSCREEN);
        let w = wm::GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let h = wm::GetSystemMetrics(SM_CYVIRTUALSCREEN);
        (x, y, w, h)
    }
}

/// `MONITORINFO` propio (los campos que usamos).
#[derive(Debug, Clone, Copy, Default)]
pub struct MonitorInfo {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub primary: bool,
}

/// `normalizePointerPosition`: mapea coords de pantalla virtual al rango
/// normalizado 0..65535 de MOUSEEVENTF_ABSOLUTE|VIRTUALDESK. ok=false si
/// fuera de la pantalla.
pub fn normalize_pointer_position(w: i32, h: i32, x: i32, y: i32) -> (i32, i32, bool) {
    if w < 2 || h < 2 {
        return (0, 0, false);
    }
    if x < 0 || y < 0 || x >= w || y >= h {
        return (0, 0, false);
    }
    let nx = ((x as f64) * 65535.0 / ((w - 1) as f64)).round() as i32;
    let ny = ((y as f64) * 65535.0 / ((h - 1) as f64)).round() as i32;
    (nx, ny, true)
}

// ---------------------------------------------------------------------------
// Monitores
// ---------------------------------------------------------------------------

/// `monitorRects`: lista los monitores con su rect físico (estado por lparam).
pub fn monitor_rects() -> Vec<MonitorInfo> {
    let mut mons: Vec<MonitorInfo> = Vec::with_capacity(4);
    unsafe {
        gdi::EnumDisplayMonitors(
            0,
            std::ptr::null_mut(),
            Some(enum_monitors_cb),
            &mut mons as *mut Vec<MonitorInfo> as isize,
        );
    }
    // Principal primero para que «pantalla 1» sea la de la barra de tareas.
    if let Some(pos) = mons.iter().position(|m| m.primary) {
        if pos != 0 {
            mons.swap(0, pos);
        }
    }
    mons
}

unsafe extern "system" fn enum_monitors_cb(
    _hmon: HWND,
    _hdc: HWND,
    _rect: *mut RECT,
    data: isize,
) -> i32 {
    let out = &mut *(data as *mut Vec<MonitorInfo>);
    let mut mi: gdi::MONITORINFO = std::mem::zeroed();
    mi.cbSize = std::mem::size_of::<gdi::MONITORINFO>() as u32;
    if gdi::GetMonitorInfoW(_hmon, &mut mi) != 0 {
        out.push(MonitorInfo {
            left: mi.rcMonitor.left,
            top: mi.rcMonitor.top,
            right: mi.rcMonitor.right,
            bottom: mi.rcMonitor.bottom,
            primary: (mi.dwFlags & MONITORINFOF_PRIMARY) != 0,
        });
    }
    1
}

/// `monitorLabelAt`: nombre humano del monitor que contiene un punto.
pub fn monitor_label_at(ox: i32, oy: i32, mons: &[MonitorInfo], x: i32, y: i32) -> String {
    for (i, m) in mons.iter().enumerate() {
        if x >= m.left - ox && x < m.right - ox && y >= m.top - oy && y < m.bottom - oy {
            if m.primary {
                return "pantalla principal".to_string();
            }
            return format!("pantalla #{}", i + 1);
        }
    }
    String::new()
}

// ---------------------------------------------------------------------------
// Puntero / teclado de alto nivel
// ---------------------------------------------------------------------------

/// `movePointerTo`.
pub fn move_pointer_to(x: i32, y: i32) -> Result<(), String> {
    let (_, _, w, h) = virtual_screen_origin_size();
    let (nx, ny, ok) = normalize_pointer_position(w, h, x, y);
    if !ok {
        return Err(format!(
            "coordenada ({x},{y}) fuera del escritorio virtual ({w}×{h}); llama screen_size para ver los rangos"
        ));
    }
    send_mouse_input(
        nx,
        ny,
        0,
        MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
    )
}

/// `clickButton`.
pub fn click_button(button: &str, double: bool) -> Result<(), String> {
    let (down, up) = match button.trim().to_lowercase().as_str() {
        "right" => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        "middle" => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        _ => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
    };
    let presses = if double { 2 } else { 1 };
    for i in 0..presses {
        send_mouse_input(0, 0, 0, down)?;
        std::thread::sleep(Duration::from_millis(20));
        send_mouse_input(0, 0, 0, up)?;
        if double && i == 0 {
            std::thread::sleep(Duration::from_millis(40));
        }
    }
    Ok(())
}

/// `scrollWheel`.
pub fn scroll_wheel(direction: &str, amount: i32) -> Result<(), String> {
    let amount = if amount <= 0 { 3 } else { amount };
    let mut delta = amount * 120;
    let mut flags = MOUSEEVENTF_WHEEL;
    match direction.trim().to_lowercase().as_str() {
        "up" => {}
        "down" => delta = -delta,
        "right" => {
            delta = -delta;
            flags = MOUSEEVENTF_HWHEEL;
        }
        "left" => flags = MOUSEEVENTF_HWHEEL,
        _ => return Err(format!("dirección de scroll desconocida: {direction}")),
    }
    send_mouse_input(0, 0, delta as u32, flags)
}

/// `typeUnicodeText`.
pub fn type_unicode_text(text: &str) -> Result<(), String> {
    if text.is_empty() {
        return Ok(());
    }
    let runes: Vec<char> = text.chars().collect();
    if runes.len() > MAX_TYPE_RUNES {
        return Err(format!(
            "texto demasiado largo para teclear ({} caracteres; máx {})",
            runes.len(),
            MAX_TYPE_RUNES
        ));
    }
    let utf16: Vec<u16> = text.encode_utf16().collect();
    for u in utf16 {
        send_key_input(0, u, KEYEVENTF_UNICODE)?;
        send_key_input(0, u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)?;
    }
    Ok(())
}

/// `pressKeySpec` (usa el parseKeyPress de computer_use.rs).
pub fn press_key_spec(_spec: &str, parsed: &(Vec<u16>, String, u16)) -> Result<(), String> {
    let (mods, main, vk) = parsed;
    let mut ext = 0u32;
    if key_requires_extended(main) {
        ext = KEYEVENTF_EXTENDEDKEY;
    }
    for m in mods {
        send_key_input(*m, 0, 0)?;
    }
    send_key_input(*vk, 0, ext)?;
    send_key_input(*vk, 0, ext | KEYEVENTF_KEYUP)?;
    for m in mods.iter().rev() {
        send_key_input(*m, 0, KEYEVENTF_KEYUP)?;
    }
    Ok(())
}

/// `keysRequiringExtended` del Go (incluye enter/numlock/printscreen).
pub fn key_requires_extended(name: &str) -> bool {
    matches!(
        name.to_lowercase().as_str(),
        "up" | "down"
            | "left"
            | "right"
            | "home"
            | "end"
            | "pageup"
            | "pagedown"
            | "pgup"
            | "pgdn"
            | "insert"
            | "delete"
            | "del"
            | "enter"
            | "numlock"
            | "printscreen"
    )
}

// ---------------------------------------------------------------------------
// Capturas (GDI)
// ---------------------------------------------------------------------------

/// El buffer RGBA top-down de una captura (el `image.RGBA` del Go).
pub struct RgbaImage {
    pub w: i32,
    pub h: i32,
    pub pix: Vec<u8>,
}

/// `captureVirtualScreen`: la pantalla virtual completa vía gdi32.
pub fn capture_virtual_screen() -> Result<RgbaImage, String> {
    std::thread::sleep(Duration::from_millis(150)); // asentar animaciones/menús
    let (ox, oy, w, h) = virtual_screen_origin_size();
    if w <= 0 || h <= 0 {
        return Err("no se pudo medir la pantalla".to_string());
    }
    unsafe {
        let hdc = gdi::GetDC(0);
        if hdc == 0 {
            return Err("GetDC falló".to_string());
        }
        let result = grab_dc_into_rgba(hdc, ox, oy, w, h);
        gdi::ReleaseDC(0, hdc);
        result
    }
}

/// `grabDCIntoRGBA`.
pub fn grab_dc_into_rgba(
    hdc: gdi::HDC,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Result<RgbaImage, String> {
    unsafe {
        let mem_dc = gdi::CreateCompatibleDC(hdc);
        if mem_dc == 0 {
            return Err("CreateCompatibleDC falló".to_string());
        }
        let bmp = gdi::CreateCompatibleBitmap(hdc, w, h);
        if bmp == 0 {
            gdi::DeleteDC(mem_dc);
            return Err("CreateCompatibleBitmap falló".to_string());
        }
        let old = gdi::SelectObject(mem_dc, bmp as gdi::HGDIOBJ);
        gdi::BitBlt(mem_dc, 0, 0, w, h, hdc, x, y, SRCCOPY);
        let result = dib_into_rgba(mem_dc, bmp, w, h);
        gdi::SelectObject(mem_dc, old);
        gdi::DeleteObject(bmp as gdi::HGDIOBJ);
        gdi::DeleteDC(mem_dc);
        result
    }
}

/// `dibIntoRGBA`: GetDIBits top-down BGRA → RGBA con alpha 255.
pub fn dib_into_rgba(
    mem_dc: gdi::HDC,
    bmp: gdi::HBITMAP,
    w: i32,
    h: i32,
) -> Result<RgbaImage, String> {
    let mut bi: gdi::BITMAPINFOHEADER = unsafe { std::mem::zeroed() };
    bi.biSize = std::mem::size_of::<gdi::BITMAPINFOHEADER>() as u32;
    bi.biWidth = w;
    bi.biHeight = -h; // top-down
    bi.biPlanes = 1;
    bi.biBitCount = 32;
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let ret = unsafe {
        gdi::GetDIBits(
            mem_dc,
            bmp,
            0,
            h as u32,
            buf.as_mut_ptr() as *mut _,
            &mut bi as *mut gdi::BITMAPINFOHEADER as *mut gdi::BITMAPINFO,
            0,
        )
    };
    if ret == 0 {
        return Err("GetDIBits falló".to_string());
    }
    let mut pix = vec![0u8; (w * h * 4) as usize];
    for i in 0..(w * h) as usize {
        let b = buf[i * 4];
        let g = buf[i * 4 + 1];
        let r = buf[i * 4 + 2];
        pix[i * 4] = r;
        pix[i * 4 + 1] = g;
        pix[i * 4 + 2] = b;
        pix[i * 4 + 3] = 255;
    }
    Ok(RgbaImage { w, h, pix })
}

/// `isMostlyBlack`: el detector de captura vacía (PrintWindow negro).
pub fn is_mostly_black(img: &RgbaImage) -> bool {
    if img.w == 0 || img.h == 0 {
        return true;
    }
    let mut step: i32 = 16;
    if img.w * step < 4096 {
        step = 4;
    }
    let mut samples = 0;
    let mut lit = 0;
    let mut y = 0;
    while y < img.h {
        let mut x = 0;
        while x < img.w {
            let i = ((y * img.w + x) * 4) as usize;
            samples += 1;
            if (img.pix[i] as i32 + img.pix[i + 1] as i32 + img.pix[i + 2] as i32) > 30 {
                lit += 1;
            }
            x += step;
        }
        y += step;
    }
    if samples == 0 {
        return true;
    }
    lit * 100 / samples < 2
}

/// `captureWindow`: PrintWindow con PW_RENDERFULLCONTENT; si sale negro cae al
/// recorte de la región desde la pantalla.
pub fn capture_window(hwnd: HWND) -> Result<(RgbaImage, RECT), String> {
    unsafe {
        let mut rect: RECT = std::mem::zeroed();
        if wm::GetWindowRect(hwnd, &mut rect) == 0 {
            return Err("GetWindowRect falló".to_string());
        }
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w <= 0 || h <= 0 || w > 20000 || h > 20000 {
            return Err(format!("tamaño de ventana no válido ({w}×{h})"));
        }
        let hdc = gdi::GetDC(0);
        if hdc == 0 {
            return Err("GetDC falló".to_string());
        }
        let result = (|| -> Result<RgbaImage, String> {
            let mem_dc = gdi::CreateCompatibleDC(hdc);
            if mem_dc == 0 {
                return Err("CreateCompatibleDC falló".to_string());
            }
            let bmp = gdi::CreateCompatibleBitmap(hdc, w, h);
            if bmp == 0 {
                gdi::DeleteDC(mem_dc);
                return Err("CreateCompatibleBitmap falló".to_string());
            }
            gdi::SelectObject(mem_dc, bmp);
            windows_sys::Win32::Storage::Xps::PrintWindow(hwnd, mem_dc, PW_RENDERFULLCONTENT);
            let img = dib_into_rgba(mem_dc, bmp, w, h);
            gdi::DeleteObject(bmp as gdi::HGDIOBJ);
            gdi::DeleteDC(mem_dc);
            let img = img?;
            if !is_mostly_black(&img) {
                return Ok(img);
            }
            // Fallback: recorte de la región desde la pantalla (apps GPU).
            grab_dc_into_rgba(hdc, rect.left, rect.top, w, h)
        })();
        gdi::ReleaseDC(0, hdc);
        result.map(|img| (img, rect))
    }
}

/// `downscaleImageMaxWidth`: box-filter a un ancho máximo (puro, sobre el
/// buffer RGBA).
pub fn downscale_image_max_width(src: &RgbaImage, max_w: i32) -> RgbaImage {
    if max_w <= 0 || src.w <= max_w {
        return RgbaImage {
            w: src.w,
            h: src.h,
            pix: src.pix.clone(),
        };
    }
    let nw = max_w;
    let nh = (((src.h as f64) * (nw as f64) / (src.w as f64)).round() as i32).max(1);
    let mut dst = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        let sy0 = y * src.h / nh;
        let mut sy1 = (y + 1) * src.h / nh;
        if sy1 <= sy0 {
            sy1 = sy0 + 1;
        }
        if sy1 > src.h {
            sy1 = src.h;
        }
        for x in 0..nw {
            let sx0 = x * src.w / nw;
            let mut sx1 = (x + 1) * src.w / nw;
            if sx1 <= sx0 {
                sx1 = sx0 + 1;
            }
            if sx1 > src.w {
                sx1 = src.w;
            }
            let mut r = 0u64;
            let mut g = 0u64;
            let mut b = 0u64;
            let mut a = 0u64;
            let mut n = 0u64;
            for sy in sy0..sy1 {
                for sx in sx0..sx1 {
                    let i = ((sy * src.w + sx) * 4) as usize;
                    r += src.pix[i] as u64;
                    g += src.pix[i + 1] as u64;
                    b += src.pix[i + 2] as u64;
                    a += src.pix[i + 3] as u64;
                    n += 1;
                }
            }
            if n == 0 {
                continue;
            }
            let o = ((y * nw + x) * 4) as usize;
            dst[o] = (r / n) as u8;
            dst[o + 1] = (g / n) as u8;
            dst[o + 2] = (b / n) as u8;
            dst[o + 3] = (a / n) as u8;
        }
    }
    RgbaImage {
        w: nw,
        h: nh,
        pix: dst,
    }
}

/// `pngDataURL`: el PNG en base64 (con el crate `png`, mismo formato que
/// image/png del Go).
pub fn png_data_url(img: &RgbaImage) -> Result<String, String> {
    let mut buf = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut buf, img.w as u32, img.h as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer
            .write_image_data(&img.pix)
            .map_err(|e| e.to_string())?;
    }
    Ok(format!(
        "data:image/png;base64,{}",
        crate::base64_encode(&buf)
    ))
}

// ---------------------------------------------------------------------------
// Ventanas
// ---------------------------------------------------------------------------

/// `topWindow`.
#[derive(Debug, Clone, Default)]
pub struct TopWindow {
    pub id: isize,
    pub title: String,
    pub pid: u32,
    pub foreground: bool,
    /// Posición en el escritorio virtual (0-based).
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

struct EnumWindowsState {
    out: Vec<TopWindow>,
    fg: isize,
    ox: i32,
    oy: i32,
}

/// `listTopWindows`: el estado viaja por el lparam del callback (el callback
/// es síncrono en el mismo hilo; sin estado global).
pub fn list_top_windows() -> Vec<TopWindow> {
    let (ox, oy, _, _) = virtual_screen_origin_size();
    let fg = unsafe { wm::GetForegroundWindow() };
    let mut state = EnumWindowsState {
        out: Vec::with_capacity(32),
        fg,
        ox,
        oy,
    };
    unsafe {
        wm::EnumWindows(
            Some(enum_windows_cb),
            &mut state as *mut EnumWindowsState as isize,
        );
    }
    state.out
}

unsafe extern "system" fn enum_windows_cb(hwnd: HWND, data: isize) -> i32 {
    let state = &mut *(data as *mut EnumWindowsState);
    if wm::IsWindowVisible(hwnd) == 0 {
        return 1;
    }
    let mut buf = [0u16; 512];
    let n = wm::GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    if n == 0 {
        return 1;
    }
    let title = String::from_utf16_lossy(&buf[..n as usize])
        .trim()
        .to_string();
    if title.is_empty() {
        return 1;
    }
    let mut pid: u32 = 0;
    wm::GetWindowThreadProcessId(hwnd, &mut pid);
    let mut rect: RECT = std::mem::zeroed();
    if wm::GetWindowRect(hwnd, &mut rect) != 0 {
        state.out.push(TopWindow {
            id: hwnd,
            title,
            pid,
            foreground: hwnd == state.fg,
            x: rect.left - state.ox,
            y: rect.top - state.oy,
            w: rect.right - rect.left,
            h: rect.bottom - rect.top,
        });
        return 1;
    }
    state.out.push(TopWindow {
        id: hwnd,
        title,
        pid,
        foreground: hwnd == state.fg,
        ..Default::default()
    });
    1
}

/// `resolveWindowHandle`: por id numérico, por título o la enfocada.
pub fn resolve_window_handle(window_arg: &str, title_arg: &str) -> Result<TopWindow, String> {
    let windows = list_top_windows();
    let id = window_arg.trim();
    if !id.is_empty() {
        if let Ok(n) = id.parse::<u64>() {
            for w in &windows {
                if w.id as u64 == n {
                    return Ok(w.clone());
                }
            }
            return Err(format!(
                "No se encontró la ventana con id {id}. Usa list_windows."
            ));
        }
        // puede que hayan pasado el título como window
    }
    let title = if title_arg.trim().is_empty() {
        id
    } else {
        title_arg.trim()
    };
    if !title.is_empty() {
        let lower = title.to_lowercase();
        for w in &windows {
            if w.title.to_lowercase().contains(&lower) {
                return Ok(w.clone());
            }
        }
        return Err(format!(
            "Ninguna ventana contiene «{title}» en el título. Usa list_windows."
        ));
    }
    for w in &windows {
        if w.foreground {
            return Ok(w.clone());
        }
    }
    if let Some(first) = windows.first() {
        return Ok(first.clone());
    }
    Err("No hay ventanas visibles.".to_string())
}

/// `GetCursorPos` virtual (el `nativeToolCursorPosition` del Go).
pub fn cursor_position() -> Result<(i32, i32), String> {
    unsafe {
        let mut pt = POINT { x: 0, y: 0 };
        if wm::GetCursorPos(&mut pt) == 0 {
            return Err("GetCursorPos falló".to_string());
        }
        let (ox, oy, _, _) = virtual_screen_origin_size();
        Ok((pt.x - ox, pt.y - oy))
    }
}

// El reloj de actividad del overlay (el `computerUseOverlaySetBusy` del Go va
// con el overlay en F8/F9).
static OVERLAY_BUSY_UNTIL: AtomicI64 = AtomicI64::new(0);

/// Marca el overlay como ocupado (el Go pinta un punto verde siguiendo al
/// puntero mientras corre la herramienta).
pub fn overlay_set_busy(ms: i64) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    OVERLAY_BUSY_UNTIL.store(now + ms, Ordering::SeqCst);
}

// Re-export de lo que el despachador de computer_use.rs consume.
pub use super::computer_use::{capture_scale_note, is_computer_write_tool, parse_key_press};

// Los VK que el Go declara en su init() (los no triviales).
pub fn extra_vk_by_name() -> HashMap<&'static str, u16> {
    HashMap::from([
        ("comma", 0xBCu16),
        ("period", 0xBE),
        ("slash", 0xBF),
        ("semicolon", 0xBA),
        ("quote", 0xDE),
        ("backslash", 0xDC),
        ("minus", 0xBD),
        ("equals", 0xBB),
        ("backquote", 0xC0),
        ("pgup", 0x21),
        ("pgdn", 0x22),
        ("numlock", 0x90),
    ])
}
