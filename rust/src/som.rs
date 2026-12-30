//! Zero-dependency Set-of-Marks (SoM) PNG annotator using ImageIO + CGBitmapContext + 5x7 bitmap font.
#![allow(non_camel_case_types)]

use std::ffi::{c_void, CString};
use std::ptr;

type CFTypeRef = *const c_void;
type CFStringRef = *const c_void;
type CFURLRef = *const c_void;
type CGImageRef = *const c_void;
type CGImageSourceRef = *const c_void;
type CGImageDestinationRef = *const c_void;
type CGColorSpaceRef = *const c_void;
type CGContextRef = *const c_void;

const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const K_CG_IMAGE_ALPHA_PREMULTIPLIED_LAST: u32 = 1;
const K_CG_BITMAP_BYTE_ORDER_32_BIG: u32 = 4 << 12;

#[repr(C)]
#[derive(Clone, Copy)]
struct CGRect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

extern "C" {
    fn CFRelease(cf: CFTypeRef);
    fn CFStringCreateWithCString(alloc: *const c_void, c_str: *const i8, encoding: u32) -> CFStringRef;
    fn CFURLCreateFromFileSystemRepresentation(alloc: *const c_void, buf: *const u8, buf_len: isize, is_dir: u8) -> CFURLRef;

    fn CGColorSpaceCreateDeviceRGB() -> CGColorSpaceRef;
    fn CGColorSpaceRelease(space: CGColorSpaceRef);
    fn CGImageGetWidth(image: CGImageRef) -> usize;
    fn CGImageGetHeight(image: CGImageRef) -> usize;
    fn CGImageRelease(image: CGImageRef);

    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits_per_component: usize,
        bytes_per_row: usize,
        space: CGColorSpaceRef,
        bitmap_info: u32,
    ) -> CGContextRef;
    fn CGBitmapContextCreateImage(context: CGContextRef) -> CGImageRef;
    fn CGContextRelease(c: CGContextRef);
    fn CGContextDrawImage(c: CGContextRef, rect: CGRect, image: CGImageRef);

    fn CGImageSourceCreateWithURL(url: CFURLRef, options: *const c_void) -> CGImageSourceRef;
    fn CGImageSourceCreateImageAtIndex(isrc: CGImageSourceRef, index: usize, options: *const c_void) -> CGImageRef;

    fn CGImageDestinationCreateWithURL(url: CFURLRef, type_uti: CFStringRef, count: usize, options: *const c_void) -> CGImageDestinationRef;
    fn CGImageDestinationAddImage(idst: CGImageDestinationRef, image: CGImageRef, properties: *const c_void);
    fn CGImageDestinationFinalize(idst: CGImageDestinationRef) -> u8;
}

#[derive(Clone)]
pub struct SomMark {
    pub label: String,
    pub source: String, // "ax" | "ocr"
    pub element_index: Option<usize>,
    pub text: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub mid_x: f64,
    pub mid_y: f64,
}

pub fn box_iou(ax: i32, ay: i32, aw: i32, ah: i32, bx: i32, by: i32, bw: i32, bh: i32) -> f64 {
    if aw <= 0 || ah <= 0 || bw <= 0 || bh <= 0 {
        return 0.0;
    }
    let x1 = (ax as i64).max(bx as i64);
    let y1 = (ay as i64).max(by as i64);
    let x2 = ((ax as i64) + (aw as i64)).min((bx as i64) + (bw as i64));
    let y2 = ((ay as i64) + (ah as i64)).min((by as i64) + (bh as i64));
    if x2 <= x1 || y2 <= y1 {
        return 0.0;
    }
    let inter = ((x2 - x1) as f64) * ((y2 - y1) as f64);
    let area_a = (aw as f64) * (ah as f64);
    let area_b = (bw as f64) * (bh as f64);
    let uni = area_a + area_b - inter;
    if uni <= 0.0 { 0.0 } else { inter / uni }
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x06, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        _ => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
    }
}

fn put_px(buf: &mut [u8], w: i32, h: i32, x: i32, y: i32, rgba: [u8; 4]) {
    if x < 0 || y < 0 || x >= w || y >= h {
        return;
    }
    let idx = ((y as usize) * (w as usize) + (x as usize)) * 4;
    if idx + 4 <= buf.len() {
        buf[idx] = rgba[0];
        buf[idx + 1] = rgba[1];
        buf[idx + 2] = rgba[2];
        buf[idx + 3] = rgba[3];
    }
}

fn fill_rect(buf: &mut [u8], w: i32, h: i32, rx: i32, ry: i32, rw: i32, rh: i32, rgba: [u8; 4]) {
    if w <= 0 || h <= 0 || rw <= 0 || rh <= 0 {
        return;
    }
    let y_start = ry.max(0);
    let y_end = ry.saturating_add(rh).min(h);
    let x_start = rx.max(0);
    let x_end = rx.saturating_add(rw).min(w);
    for yy in y_start..y_end {
        for xx in x_start..x_end {
            put_px(buf, w, h, xx, yy, rgba);
        }
    }
}

fn draw_border(buf: &mut [u8], w: i32, h: i32, rx: i32, ry: i32, rw: i32, rh: i32, thick: i32, rgba: [u8; 4]) {
    if w <= 0 || h <= 0 || rw <= 0 || rh <= 0 || thick <= 0 {
        return;
    }
    fill_rect(buf, w, h, rx, ry, rw, thick, rgba);
    fill_rect(buf, w, h, rx, ry.saturating_add(rh).saturating_sub(thick), rw, thick, rgba);
    fill_rect(buf, w, h, rx, ry, thick, rh, rgba);
    fill_rect(buf, w, h, rx.saturating_add(rw).saturating_sub(thick), ry, thick, rh, rgba);
}

fn sanitize_origin(v: f64) -> f64 {
    if v.is_finite() { v } else { 0.0 }
}

fn badge_width_px(label: &str) -> i32 {
    let chars = label.chars().count().min(256) as i32;
    chars.saturating_mul(12).saturating_add(8)
}

fn draw_label_2x(buf: &mut [u8], w: i32, h: i32, x: i32, y: i32, text: &str, fg: [u8; 4]) {
    let mut cx = x;
    for ch in text.chars() {
        let g = glyph_5x7(ch);
        for (row_i, &bits) in g.iter().enumerate() {
            for col_i in 0..5 {
                if (bits >> (4 - col_i)) & 1 == 1 {
                    let px = cx + (col_i as i32) * 2;
                    let py = y + (row_i as i32) * 2;
                    fill_rect(buf, w, h, px, py, 2, 2, fg);
                }
            }
        }
        cx += 12;
    }
}

pub fn annotate_png(
    src_png: &str,
    dst_png: &str,
    frame_origin_x: f64,
    frame_origin_y: f64,
    marks: &[SomMark],
) -> bool {
    unsafe {
        let src_bytes = src_png.as_bytes();
        let src_url = CFURLCreateFromFileSystemRepresentation(ptr::null(), src_bytes.as_ptr(), src_bytes.len() as isize, 0);
        if src_url.is_null() {
            return false;
        }
        let img_src = CGImageSourceCreateWithURL(src_url, ptr::null());
        CFRelease(src_url);
        if img_src.is_null() {
            return false;
        }
        let cg_img = CGImageSourceCreateImageAtIndex(img_src, 0, ptr::null());
        CFRelease(img_src);
        if cg_img.is_null() {
            return false;
        }

        let pw = CGImageGetWidth(cg_img);
        let ph = CGImageGetHeight(cg_img);
        if pw == 0 || ph == 0 {
            CGImageRelease(cg_img);
            return false;
        }

        let cs = CGColorSpaceCreateDeviceRGB();
        let mut rgba = vec![0u8; pw * ph * 4];
        let ctx = CGBitmapContextCreate(
            rgba.as_mut_ptr() as *mut c_void,
            pw,
            ph,
            8,
            pw * 4,
            cs,
            K_CG_IMAGE_ALPHA_PREMULTIPLIED_LAST | K_CG_BITMAP_BYTE_ORDER_32_BIG,
        );
        if ctx.is_null() {
            CGColorSpaceRelease(cs);
            CGImageRelease(cg_img);
            return false;
        }
        CGContextDrawImage(ctx, CGRect { x: 0.0, y: 0.0, w: pw as f64, h: ph as f64 }, cg_img);
        CGImageRelease(cg_img);

        let scale_x = (pw as f64) / ((pw as f64).max(1.0)); // logical==pixel on 1x; if Retina 2x we infer from frame if needed
        let _ = scale_x;
        let iw = pw as i32;
        let ih = ph as i32;
        let mut placed_badges: Vec<(i32, i32, i32, i32)> = Vec::new();

        let ox = sanitize_origin(frame_origin_x);
        let oy = sanitize_origin(frame_origin_y);
        for m in marks {
            let rx = ((m.x as f64) - ox).round() as i32;
            let ry = ((m.y as f64) - oy).round() as i32;
            let rw = m.width.max(4);
            let rh = m.height.max(4);
            let color = if m.source == "ax" { [0x00, 0x7A, 0xFF, 0xFF] } else { [0xFF, 0x6B, 0x00, 0xFF] };
            draw_border(&mut rgba, iw, ih, rx, ry, rw, rh, 2, color);

            let bw = badge_width_px(&m.label);
            let bh = 18;
            let bx = rx.max(0).min((iw - bw).max(0));
            let mut by = (ry - bh).max(0).min((ih - bh).max(0));
            for &(px, py, pw_b, ph_b) in &placed_badges {
                if bx < px + pw_b && bx + bw > px && by < py + ph_b && by + bh > py {
                    by = (py + ph_b + 2).min((ih - bh).max(0));
                }
            }
            placed_badges.push((bx, by, bw, bh));
            fill_rect(&mut rgba, iw, ih, bx, by, bw, bh, color);
            draw_label_2x(&mut rgba, iw, ih, bx + 4, by + 2, &m.label, [0xFF, 0xFF, 0xFF, 0xFF]);
        }

        let out_img = CGBitmapContextCreateImage(ctx);
        CGContextRelease(ctx);
        CGColorSpaceRelease(cs);
        if out_img.is_null() {
            return false;
        }

        let dst_bytes = dst_png.as_bytes();
        let dst_url = CFURLCreateFromFileSystemRepresentation(ptr::null(), dst_bytes.as_ptr(), dst_bytes.len() as isize, 0);
        let uti_c = CString::new("public.png").unwrap();
        let uti = CFStringCreateWithCString(ptr::null(), uti_c.as_ptr(), K_CF_STRING_ENCODING_UTF8);
        let mut ok = false;
        if !dst_url.is_null() && !uti.is_null() {
            let dest = CGImageDestinationCreateWithURL(dst_url, uti, 1, ptr::null());
            if !dest.is_null() {
                CGImageDestinationAddImage(dest, out_img, ptr::null());
                ok = CGImageDestinationFinalize(dest) != 0;
                CFRelease(dest);
            }
        }
        if !uti.is_null() { CFRelease(uti); }
        if !dst_url.is_null() { CFRelease(dst_url); }
        CGImageRelease(out_img);
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_box_iou_normal_and_disjoint() {
        assert!((box_iou(0, 0, 10, 10, 0, 0, 10, 10) - 1.0).abs() < 1e-9);
        assert!((box_iou(0, 0, 10, 10, 5, 0, 10, 10) - (50.0 / 150.0)).abs() < 1e-9);
        assert_eq!(box_iou(0, 0, 10, 10, 20, 20, 10, 10), 0.0);
    }

    #[test]
    fn test_box_iou_negative_zero_and_i32_overflow_safe() {
        assert_eq!(box_iou(0, 0, 0, 10, 0, 0, 10, 10), 0.0);
        assert_eq!(box_iou(0, 0, -5, 10, 0, 0, 10, 10), 0.0);
        assert!((box_iou(i32::MAX - 10, 0, 100, 10, i32::MAX - 10, 0, 100, 10) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn test_fill_rect_and_draw_border_clamping_and_overflow() {
        let mut buf = vec![0u8; 4 * 4 * 4];
        let red = [255, 0, 0, 255];
        fill_rect(&mut buf, 4, 4, -2, -2, 3, 3, red);
        assert_eq!(&buf[0..4], &red);
        assert_eq!(&buf[4..8], &[0, 0, 0, 0]);
        // Extreme overflow coordinates and negative thickness must not panic
        fill_rect(&mut buf, 4, 4, i32::MAX - 2, i32::MAX - 2, 100, 100, red);
        draw_border(&mut buf, 4, 4, i32::MAX - 2, 0, 100, 100, 2, red);
        draw_border(&mut buf, 4, 4, 0, 0, 4, 4, -1, red);
    }

    #[test]
    fn test_badge_width_utf8_and_finite_origin() {
        assert_eq!(badge_width_px("A1"), 2 * 12 + 8);
        assert_eq!(badge_width_px("中1"), 2 * 12 + 8);
        assert_eq!(sanitize_origin(f64::NAN), 0.0);
        assert_eq!(sanitize_origin(f64::INFINITY), 0.0);
        assert_eq!(sanitize_origin(-12.5), -12.5);
    }
}
