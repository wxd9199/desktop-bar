use std::mem::zeroed;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject, SetWindowRgn,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, GetWindowLongW, GetWindowRect, SetWindowLongW, UpdateLayeredWindow, GWL_EXSTYLE,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, ULW_ALPHA, WS_EX_LAYERED,
};

const MARGIN: i32 = 22;

pub struct GlassFrame {
    pub collapsed: bool,
    pub radius: i32,
    pub glass: u32,
    pub header: u32,
    pub alpha: f64,
    pub glowing: bool,
    pub glow: u32,
    pub inks: [u32; 24],
    pub ink_len: usize,
    pub fills: [u32; 64],
    pub fill_len: usize,
}

struct Cache {
    valid: bool,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    cap_x: i32,
    cap_y: i32,
    cap_w: i32,
    cap_h: i32,
    pixels: Vec<u8>,
}

static mut CACHE: Cache = Cache {
    valid: false,
    x: 0,
    y: 0,
    w: 0,
    h: 0,
    cap_x: 0,
    cap_y: 0,
    cap_w: 0,
    cap_h: 0,
    pixels: Vec::new(),
};

static mut POPUP_CACHE: Cache = Cache {
    valid: false,
    x: 0,
    y: 0,
    w: 0,
    h: 0,
    cap_x: 0,
    cap_y: 0,
    cap_w: 0,
    cap_h: 0,
    pixels: Vec::new(),
};

fn rgb_parts(hex: u32) -> (f32, f32, f32) {
    (((hex >> 16) & 0xFF) as f32, ((hex >> 8) & 0xFF) as f32, (hex & 0xFF) as f32)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn near(b: u8, g: u8, r: u8, hex: u32, tol: i32) -> bool {
    let (rr, gg, bb) = rgb_parts(hex);
    (r as i32 - rr as i32).abs() + (g as i32 - gg as i32).abs() + (b as i32 - bb as i32).abs() <= tol
}

fn round_cover(x: f32, y: f32, w: f32, h: f32, radius: f32) -> f32 {
    let r = radius.min(w * 0.5).min(h * 0.5).max(1.0);
    let px = x + 0.5;
    let py = y + 0.5;
    let cx = px.clamp(r, (w - r).max(r));
    let cy = py.clamp(r, (h - r).max(r));
    let dx = px - cx;
    let dy = py - cy;
    let d = (dx * dx + dy * dy).sqrt();
    (r - d + 0.55).clamp(0.0, 1.0)
}

unsafe fn capture_behind(cache: &mut Cache, hwnd: HWND, x: i32, y: i32, w: i32, h: i32) -> bool {
    let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
    let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
    let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
    let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
    let cap_x = (x - MARGIN).max(vx);
    let cap_y = (y - MARGIN).max(vy);
    let cap_r = (x + w + MARGIN).min(vx + vw);
    let cap_b = (y + h + MARGIN).min(vy + vh);
    let cap_w = cap_r - cap_x;
    let cap_h = cap_b - cap_y;
    if cap_w <= 0 || cap_h <= 0 {
        return false;
    }

    clear_for_capture(hwnd, x, y, w, h);
    DwmFlush();

    let screen = GetDC(null_mut());
    let mem = CreateCompatibleDC(screen);
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: cap_w,
        biHeight: -cap_h,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB as u32,
        biSizeImage: 0,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };
    let mut bits: *mut core::ffi::c_void = null_mut();
    let dib = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    let mut ok = false;
    if !dib.is_null() && !bits.is_null() {
        let old = SelectObject(mem, dib);
        windows_sys::Win32::Graphics::Gdi::BitBlt(
            mem,
            0,
            0,
            cap_w,
            cap_h,
            screen,
            cap_x,
            cap_y,
            windows_sys::Win32::Graphics::Gdi::SRCCOPY,
        );
        let len = (cap_w * cap_h * 4) as usize;
        let src = std::slice::from_raw_parts(bits as *const u8, len);
        cache.pixels = src.to_vec();
        cache.cap_x = cap_x;
        cache.cap_y = cap_y;
        cache.cap_w = cap_w;
        cache.cap_h = cap_h;
        cache.x = x;
        cache.y = y;
        cache.w = w;
        cache.h = h;
        cache.valid = true;
        ok = true;
        SelectObject(mem, old);
        DeleteObject(dib);
    }
    DeleteDC(mem);
    ReleaseDC(null_mut(), screen);
    ok
}

unsafe fn clear_for_capture(hwnd: HWND, x: i32, y: i32, w: i32, h: i32) {
    let screen = GetDC(null_mut());
    let mem = CreateCompatibleDC(screen);
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w,
        biHeight: -h,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB as u32,
        biSizeImage: 0,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };
    let mut bits: *mut core::ffi::c_void = null_mut();
    let dib = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if !dib.is_null() && !bits.is_null() {
        let old = SelectObject(mem, dib);
        let out = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
        out.fill(0);
        let dst = POINT { x, y };
        let size = SIZE { cx: w, cy: h };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(hwnd, screen, &dst, &size, mem, &src, 0, &blend, ULW_ALPHA);
        SelectObject(mem, old);
        DeleteObject(dib);
    }
    DeleteDC(mem);
    ReleaseDC(null_mut(), screen);
}

fn blur(pixels: &mut [u8], w: i32, h: i32, radius: i32) {
    if w <= 0 || h <= 0 || radius <= 0 {
        return;
    }
    let mut tmp = pixels.to_vec();
    let r = radius;
    for y in 0..h {
        for x in 0..w {
            let mut b = 0u32;
            let mut g = 0u32;
            let mut rr = 0u32;
            let mut n = 0u32;
            let x0 = (x - r).max(0);
            let x1 = (x + r).min(w - 1);
            for xx in x0..=x1 {
                let i = ((y * w + xx) * 4) as usize;
                b += pixels[i] as u32;
                g += pixels[i + 1] as u32;
                rr += pixels[i + 2] as u32;
                n += 1;
            }
            let o = ((y * w + x) * 4) as usize;
            tmp[o] = (b / n) as u8;
            tmp[o + 1] = (g / n) as u8;
            tmp[o + 2] = (rr / n) as u8;
            tmp[o + 3] = 255;
        }
    }
    for y in 0..h {
        for x in 0..w {
            let mut b = 0u32;
            let mut g = 0u32;
            let mut rr = 0u32;
            let mut n = 0u32;
            let y0 = (y - r).max(0);
            let y1 = (y + r).min(h - 1);
            for yy in y0..=y1 {
                let i = ((yy * w + x) * 4) as usize;
                b += tmp[i] as u32;
                g += tmp[i + 1] as u32;
                rr += tmp[i + 2] as u32;
                n += 1;
            }
            let o = ((y * w + x) * 4) as usize;
            pixels[o] = (b / n) as u8;
            pixels[o + 1] = (g / n) as u8;
            pixels[o + 2] = (rr / n) as u8;
            pixels[o + 3] = 255;
        }
    }
}

fn sample_pixels(pixels: &[u8], cap_x: i32, cap_y: i32, cap_w: i32, cap_h: i32, x: i32, y: i32) -> (f32, f32, f32) {
    if cap_w <= 0 || cap_h <= 0 || pixels.is_empty() {
        return rgb_parts(0x1A3836);
    }
    let sx = (x - cap_x).clamp(0, cap_w - 1);
    let sy = (y - cap_y).clamp(0, cap_h - 1);
    let i = ((sy * cap_w + sx) * 4) as usize;
    if i + 2 >= pixels.len() {
        return rgb_parts(0x1A3836);
    }
    (pixels[i + 2] as f32, pixels[i + 1] as f32, pixels[i] as f32)
}

unsafe fn enter(hwnd: HWND) {
    let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
    if ex & WS_EX_LAYERED as i32 == 0 {
        SetWindowLongW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED as i32);
    }
}

fn material(cache: &Cache, frame: &GlassFrame, blurred: &[u8], x: i32, y: i32, px: i32, py: i32, h: i32, cover: f32) -> (f32, f32, f32) {
    let (mut r, mut g, mut b) = if cache.valid {
        sample_pixels(blurred, cache.cap_x, cache.cap_y, cache.cap_w, cache.cap_h, x + px, y + py)
    } else {
        rgb_parts(frame.glass)
    };
    let gray = 0.299 * r + 0.587 * g + 0.114 * b;
    r = gray + (r - gray) * 1.22;
    g = gray + (g - gray) * 1.22;
    b = gray + (b - gray) * 1.22;
    let tint = if frame.glowing && frame.collapsed { frame.glow } else { frame.glass };
    let (tr, tg, tb) = rgb_parts(tint);
    let light_glass = {
        let (gr, gg, gb) = rgb_parts(frame.glass);
        0.299 * gr + 0.587 * gg + 0.114 * gb > 160.0
    };
    let frost = if frame.glowing && frame.collapsed {
        0.58
    } else if light_glass {
        (0.62 + frame.alpha as f32 * 0.24).clamp(0.74, 0.86)
    } else {
        (0.42 + frame.alpha as f32 * 0.30).clamp(0.58, 0.70)
    };
    r = mix(r, tr, frost);
    g = mix(g, tg, frost);
    b = mix(b, tb, frost);
    let light = {
        let (gr, gg, gb) = rgb_parts(frame.glass);
        0.299 * gr + 0.587 * gg + 0.114 * gb > 160.0
    };
    let top = (1.0 - py as f32 / (h as f32 * 0.28).max(1.0)).clamp(0.0, 1.0);
    let shine = top * top * if light { 28.0 } else { 12.0 };
    r = (r + shine).min(255.0);
    g = (g + shine).min(255.0);
    b = (b + shine).min(255.0);
    if cover < 0.96 {
        let rim = (1.0 - cover) * if light { 48.0 } else { 28.0 };
        r = (r + rim).min(255.0);
        g = (g + rim).min(255.0);
        b = (b + rim).min(255.0);
    }
    (r, g, b)
}

pub unsafe fn present(hwnd: HWND, frame: &GlassFrame, ui: &[u8], recapture: bool) {
    present_on(&mut CACHE, hwnd, frame, ui, recapture);
}

pub unsafe fn present_popup(hwnd: HWND, frame: &GlassFrame, ui: &[u8], recapture: bool) {
    present_on(&mut POPUP_CACHE, hwnd, frame, ui, recapture);
}

unsafe fn present_on(cache: &mut Cache, hwnd: HWND, frame: &GlassFrame, ui: &[u8], recapture: bool) {
    enter(hwnd);
    let mut rc = zeroed();
    GetWindowRect(hwnd, &mut rc);
    let x = rc.left;
    let y = rc.top;
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    if w <= 0 || h <= 0 || ui.len() < (w * h * 4) as usize {
        return;
    }
    let moved = !cache.valid || cache.x != x || cache.y != y || cache.w != w || cache.h != h;
    if recapture || moved || !cache.valid {
        if !capture_behind(cache, hwnd, x, y, w, h) && !cache.valid {
            cache.pixels.clear();
        }
    }
    let mut blurred = cache.pixels.clone();
    if cache.valid {
        blur(&mut blurred, cache.cap_w, cache.cap_h, 8);
        blur(&mut blurred, cache.cap_w, cache.cap_h, 5);
    }

    SetWindowRgn(hwnd, null_mut(), 1);
    let screen = GetDC(null_mut());
    let mem = CreateCompatibleDC(screen);
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w,
        biHeight: -h,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB as u32,
        biSizeImage: 0,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };
    let mut bits: *mut core::ffi::c_void = null_mut();
    let dib = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if dib.is_null() || bits.is_null() {
        DeleteDC(mem);
        ReleaseDC(null_mut(), screen);
        return;
    }
    let old = SelectObject(mem, dib);
    let out = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
    let radius = frame.radius as f32;

    for py in 0..h {
        for px in 0..w {
            let cover = round_cover(px as f32, py as f32, w as f32, h as f32, radius);
            let i = ((py * w + px) * 4) as usize;
            if cover <= 0.01 {
                out[i] = 0;
                out[i + 1] = 0;
                out[i + 2] = 0;
                out[i + 3] = 0;
                continue;
            }
            let (gr, gg, gb) = material(cache, frame, &blurred, x, y, px, py, h, cover);
            let ub = ui[i];
            let ug = ui[i + 1];
            let ur = ui[i + 2];
            let light_glass = {
                let (tr, tg, tb) = rgb_parts(frame.glass);
                0.299 * tr + 0.587 * tg + 0.114 * tb > 160.0
            };
            let ui_lum = 0.299 * ur as f32 + 0.587 * ug as f32 + 0.114 * ub as f32;
            let (mut r, mut g, mut b) = if near(ub, ug, ur, frame.glass, 8) {
                (gr, gg, gb)
            } else if near(ub, ug, ur, frame.header, 10) || (frame.glowing && near(ub, ug, ur, frame.glow, 18)) {
                let (hr, hg, hb) = rgb_parts(if frame.glowing { frame.glow } else { frame.header });
                let ht = if light_glass { 0.62 } else { 0.28 };
                (mix(gr, hr, ht), mix(gg, hg, ht), mix(gb, hb, ht))
            } else if frame.inks[..frame.ink_len].iter().any(|ink| near(ub, ug, ur, *ink, 36)) || (light_glass && ui_lum < 120.0) {
                (ur as f32, ug as f32, ub as f32)
            } else if frame.fills[..frame.fill_len].iter().any(|fill| near(ub, ug, ur, *fill, 16)) {
                let shine = if py > 0 && py < h - 1 { 8.0 } else { 0.0 };
                let ft = if light_glass { 0.78 } else { 0.42 };
                (
                    (mix(gr, ur as f32, ft) + shine).min(255.0),
                    (mix(gg, ug as f32, ft) + shine).min(255.0),
                    (mix(gb, ub as f32, ft) + shine).min(255.0),
                )
            } else {
                (ur as f32, ug as f32, ub as f32)
            };
            let alpha = (cover * 255.0).round() as u16;
            r = r.clamp(0.0, 255.0);
            g = g.clamp(0.0, 255.0);
            b = b.clamp(0.0, 255.0);
            out[i] = ((b as u16 * alpha) / 255) as u8;
            out[i + 1] = ((g as u16 * alpha) / 255) as u8;
            out[i + 2] = ((r as u16 * alpha) / 255) as u8;
            out[i + 3] = alpha as u8;
        }
    }

    let dst = POINT { x, y };
    let size = SIZE { cx: w, cy: h };
    let src = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    UpdateLayeredWindow(hwnd, screen, &dst, &size, mem, &src, 0, &blend, ULW_ALPHA);

    SelectObject(mem, old);
    DeleteObject(dib);
    DeleteDC(mem);
    ReleaseDC(null_mut(), screen);
}
