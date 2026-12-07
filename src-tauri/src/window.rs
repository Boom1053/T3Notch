use std::ffi::c_void;
use tauri::WebviewWindow;
#[repr(C)]
#[derive(Clone, Copy)]
struct Point {
    x: i32,
    y: i32,
}
#[link(name = "user32")]
extern "system" {
    fn GetCursorPos(p: *mut Point) -> i32;
    fn SetWindowRgn(hwnd: *mut c_void, rgn: *mut c_void, redraw: i32) -> i32;
    fn GetWindowRgn(hwnd: *mut c_void, rgn: *mut c_void) -> i32;
}
#[link(name = "gdi32")]
extern "system" {
    fn CreatePolygonRgn(points: *const Point, count: i32, mode: i32) -> *mut c_void;
    fn DeleteObject(p: *mut c_void) -> i32;
    fn CreateRectRgn(left: i32, top: i32, right: i32, bottom: i32) -> *mut c_void;
    fn PtInRegion(rgn: *mut c_void, x: i32, y: i32) -> i32;
}
fn curve(points: &mut Vec<Point>, a: (f64, f64), b: (f64, f64), c: (f64, f64)) {
    for i in 1..=12 {
        let t = i as f64 / 12.;
        let q = 1. - t;
        points.push(Point {
            x: (q * q * a.0 + 2. * q * t * b.0 + t * t * c.0).round() as i32,
            y: (q * q * a.1 + 2. * q * t * b.1 + t * t * c.1).round() as i32,
        });
    }
}
pub fn apply_region(
    window: &WebviewWindow,
    w: u32,
    h: u32,
    scale: f64,
    offset: i32,
) -> Result<(), String> {
    let (w, h) = (w as f64, h as f64);
    let r = (14. * scale).min(w / 2.);
    let b = (14. * scale + 12. * scale * ((h / scale - 32.) / 40.).clamp(0., 1.))
        .min(h - r)
        .min(w / 2. - r)
        .max(0.);
    let mut pts = vec![Point { x: 0, y: 0 }];
    curve(&mut pts, (0., 0.), (r, 0.), (r, r));
    pts.push(Point {
        x: r.round() as i32,
        y: (h - b).round() as i32,
    });
    curve(&mut pts, (r, h - b), (r, h), (r + b, h));
    pts.push(Point {
        x: (w - r - b).round() as i32,
        y: h.round() as i32,
    });
    curve(&mut pts, (w - r - b, h), (w - r, h), (w - r, h - b));
    pts.push(Point {
        x: (w - r).round() as i32,
        y: r.round() as i32,
    });
    curve(&mut pts, (w - r, r), (w - r, 0.), (w, 0.));
    for point in &mut pts {
        point.x += offset;
    }
    let hwnd = window.hwnd().map_err(|e| e.to_string())?.0;
    unsafe {
        let region = CreatePolygonRgn(pts.as_ptr(), pts.len() as i32, 1);
        if region.is_null() {
            return Err("Could not create notch region".into());
        }
        if SetWindowRgn(hwnd.cast(), region, 1) == 0 {
            DeleteObject(region);
            return Err("Could not set notch region".into());
        }
    }
    Ok(())
}
#[tauri::command]
pub fn cursor_near(window: WebviewWindow, expanded: bool) -> Result<bool, String> {
    let pos = window.outer_position().map_err(|e| e.to_string())?;
    let size = window.outer_size().map_err(|e| e.to_string())?;
    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    let mut p = Point { x: 0, y: 0 };
    if unsafe { GetCursorPos(&mut p) } == 0 {
        return Ok(false);
    }
    let middle = pos.x + size.width as i32 / 2;
    let half = (130. * scale) as i32;
    let near = (p.x - middle).abs() <= half && p.y >= pos.y && p.y <= pos.y + (38. * scale) as i32;
    let over = if expanded {
        let hwnd = window.hwnd().map_err(|e| e.to_string())?.0;
        unsafe {
            let rgn = CreateRectRgn(0, 0, 0, 0);
            if rgn.is_null() {
                false
            } else {
                let hit = GetWindowRgn(hwnd.cast(), rgn) > 0
                    && PtInRegion(rgn, p.x - pos.x, p.y - pos.y) != 0;
                DeleteObject(rgn);
                hit
            }
        }
    } else {
        false
    };
    Ok(near || over)
}
