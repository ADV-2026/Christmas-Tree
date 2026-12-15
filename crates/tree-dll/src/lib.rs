//! Fractal Christmas tree renderer as a C ABI shared library.
//!
//! Built as `christmas_tree.dll` on Windows (cdylib), meant to be called from
//! LabVIEW through a *Call Library Function Node* (calling convention: **C**).
//!
//! Output: one `int32` per pixel, `0x00RRGGBB`, row-major (row 0 = top), i.e. a
//! LabVIEW 2D I32 array of `height` rows × `width` columns. That is exactly the
//! "image data" (24-bit) expected by *Draw Unflattened Pixmap.vi*.
//!
//! See `christmas_tree.h` for the C prototypes.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;

use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, Rect,
    SpreadMode, Stroke, Transform,
};
use tree_core::{Area, Canvas, Rgba, Snow, Tree, V2};

// ---------------------------------------------------------------------------
// Error codes (returned by the exported functions)
// ---------------------------------------------------------------------------

pub const CT_OK: i32 = 0;
/// `width` or `height` out of range 1..=8192.
pub const CT_ERR_SIZE: i32 = -1;
/// `pixels` is NULL or `len` < width * height.
pub const CT_ERR_BUFFER: i32 = -2;
/// Internal error (Rust panic caught at the boundary).
pub const CT_ERR_INTERNAL: i32 = -3;

/// Draw falling snow.
pub const CT_FLAG_SNOW: u32 = 1;
/// Let the fairy lights and the star twinkle.
pub const CT_FLAG_TWINKLE: u32 = 2;
pub const CT_FLAGS_DEFAULT: u32 = CT_FLAG_SNOW | CT_FLAG_TWINKLE;

const MAX_SIZE: i32 = 8192;
const DEFAULT_FPS: f64 = 30.0;

// ---------------------------------------------------------------------------
// tiny-skia canvas
// ---------------------------------------------------------------------------

pub struct SkiaCanvas<'a> {
    pub pixmap: &'a mut Pixmap,
}

fn paint(c: Rgba) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c.r, c.g, c.b, c.a);
    p.anti_alias = true;
    p
}

impl Canvas for SkiaCanvas<'_> {
    fn line(&mut self, a: V2, b: V2, width: f32, color: Rgba) {
        if (a.x - b.x).abs() + (a.y - b.y).abs() < 0.01 || color.a == 0 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(a.x, a.y);
        pb.line_to(b.x, b.y);
        if let Some(path) = pb.finish() {
            let stroke = Stroke {
                width,
                ..Stroke::default()
            };
            self.pixmap
                .stroke_path(&path, &paint(color), &stroke, Transform::identity(), None);
        }
    }

    fn circle(&mut self, center: V2, radius: f32, color: Rgba) {
        if radius <= 0.05 || color.a == 0 {
            return;
        }
        if let Some(path) = PathBuilder::from_circle(center.x, center.y, radius) {
            self.pixmap.fill_path(
                &path,
                &paint(color),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn ellipse(&mut self, center: V2, rx: f32, ry: f32, color: Rgba) {
        let Some(rect) = Rect::from_xywh(center.x - rx, center.y - ry, 2.0 * rx, 2.0 * ry) else {
            return;
        };
        if let Some(path) = PathBuilder::from_oval(rect) {
            self.pixmap.fill_path(
                &path,
                &paint(color),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn polygon(&mut self, points: &[V2], color: Rgba) {
        if points.len() < 3 || color.a == 0 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(points[0].x, points[0].y);
        for p in &points[1..] {
            pb.line_to(p.x, p.y);
        }
        pb.close();
        if let Some(path) = pb.finish() {
            self.pixmap.fill_path(
                &path,
                &paint(color),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn rect(&mut self, a: Area, color: Rgba) {
        if let Some(r) = Rect::from_xywh(a.x, a.y, a.w, a.h) {
            self.pixmap
                .fill_rect(r, &paint(color), Transform::identity(), None);
        }
    }

    fn vertical_gradient(&mut self, a: Area, top: Rgba, bottom: Rgba) {
        let c = |c: Rgba| Color::from_rgba8(c.r, c.g, c.b, c.a);
        let Some(shader) = LinearGradient::new(
            Point::from_xy(0.0, a.y),
            Point::from_xy(0.0, a.y + a.h),
            vec![GradientStop::new(0.0, c(top)), GradientStop::new(1.0, c(bottom))],
            SpreadMode::Pad,
            Transform::identity(),
        ) else {
            return self.rect(a, top);
        };
        let p = Paint {
            shader,
            anti_alias: true,
            ..Paint::default()
        };
        if let Some(r) = Rect::from_xywh(a.x, a.y, a.w, a.h) {
            self.pixmap.fill_rect(r, &p, Transform::identity(), None);
        }
    }
}

// ---------------------------------------------------------------------------
// Renderer with caching
// ---------------------------------------------------------------------------

/// Everything except lights/ornaments/star/snow depends only on
/// (seed, size, growth), so that part is rendered once and reused while the
/// caller only advances the frame index.
struct BaseCache {
    width: u32,
    height: u32,
    progress: f32,
    pixmap: Pixmap,
}

struct Renderer {
    tree: Tree,
    base: Option<BaseCache>,
}

static RENDERER: Mutex<Option<Renderer>> = Mutex::new(None);

/// Render one frame into a new pixmap. Safe Rust API (also used by tests).
///
/// * `progress` – growth 0..1
/// * `time` – animation time in seconds (snow, twinkle)
pub fn render_pixmap(width: u32, height: u32, seed: u32, progress: f32, time: f32, flags: u32) -> Option<Pixmap> {
    let mut guard = RENDERER.lock().unwrap_or_else(|e| e.into_inner());
    if guard.as_ref().is_none_or(|r| r.tree.seed != seed as u64) {
        *guard = Some(Renderer {
            tree: Tree::generate(seed as u64),
            base: None,
        });
    }
    let r = guard.as_mut()?;
    let area = Area {
        x: 0.0,
        y: 0.0,
        w: width as f32,
        h: height as f32,
    };

    let cached = r
        .base
        .as_ref()
        .is_some_and(|b| b.width == width && b.height == height && b.progress == progress);
    if !cached {
        let mut pixmap = Pixmap::new(width, height)?;
        r.tree
            .paint_base(&mut SkiaCanvas { pixmap: &mut pixmap }, area, progress);
        r.base = Some(BaseCache {
            width,
            height,
            progress,
            pixmap,
        });
    }

    let mut frame = r.base.as_ref()?.pixmap.clone();
    let mut canvas = SkiaCanvas { pixmap: &mut frame };
    r.tree.paint_decorations(
        &mut canvas,
        area,
        progress,
        time,
        flags & CT_FLAG_TWINKLE != 0,
    );
    if flags & CT_FLAG_SNOW != 0 {
        // keep the flake density constant whatever the image size
        let count = ((width as f32 * height as f32) / 3300.0).clamp(40.0, 4000.0) as usize;
        Snow::new(seed as u64, count).paint(&mut canvas, area, time);
    }
    Some(frame)
}

/// Copy a pixmap into a `0x00RRGGBB` i32 buffer (the scene is opaque, so the
/// premultiplied RGBA from tiny-skia is plain RGB).
fn write_rgb(pixmap: &Pixmap, out: &mut [i32]) {
    for (dst, px) in out.iter_mut().zip(pixmap.data().chunks_exact(4)) {
        *dst = ((px[0] as i32) << 16) | ((px[1] as i32) << 8) | px[2] as i32;
    }
}

#[allow(clippy::too_many_arguments)]
fn render_into(
    width: i32,
    height: i32,
    seed: u32,
    frame: i32,
    growth_percent: f64,
    fps: f64,
    flags: u32,
    pixels: *mut i32,
    len: i32,
) -> i32 {
    if !(1..=MAX_SIZE).contains(&width) || !(1..=MAX_SIZE).contains(&height) {
        return CT_ERR_SIZE;
    }
    let n = width as usize * height as usize;
    if pixels.is_null() || len < 0 || (len as usize) < n {
        return CT_ERR_BUFFER;
    }
    let fps = if fps.is_finite() && fps > 0.0 { fps } else { DEFAULT_FPS };
    let progress = if growth_percent.is_finite() {
        (growth_percent / 100.0).clamp(0.0, 1.0) as f32
    } else {
        1.0
    };
    let time = (frame as f64 / fps) as f32;

    let result = catch_unwind(AssertUnwindSafe(|| {
        let pixmap = render_pixmap(width as u32, height as u32, seed, progress, time, flags)?;
        // SAFETY: caller guarantees `pixels` points to at least `len` >= n i32s.
        let out = unsafe { std::slice::from_raw_parts_mut(pixels, n) };
        write_rgb(&pixmap, out);
        Some(())
    }));
    match result {
        Ok(Some(())) => CT_OK,
        _ => CT_ERR_INTERNAL,
    }
}

// ---------------------------------------------------------------------------
// Exported C API
// ---------------------------------------------------------------------------

/// Render a fully grown, decorated tree with falling snow and twinkling lights.
///
/// * `width`, `height` – image size in pixels (1..=8192)
/// * `seed` – tree shape; the same seed always gives the same tree
/// * `frame` – frame index; snow and lights are animated at 30 frames/s
/// * `pixels` – output buffer, `width * height` int32, `0x00RRGGBB`, row-major
/// * `len` – number of elements in `pixels`
///
/// Returns 0 on success or a negative error code.
#[unsafe(no_mangle)]
pub extern "C" fn ct_render(
    width: i32,
    height: i32,
    seed: u32,
    frame: i32,
    pixels: *mut i32,
    len: i32,
) -> i32 {
    render_into(
        width,
        height,
        seed,
        frame,
        100.0,
        DEFAULT_FPS,
        CT_FLAGS_DEFAULT,
        pixels,
        len,
    )
}

/// Extended version of [`ct_render`].
///
/// * `growth_percent` – grow animation state, 0.0 ..= 100.0
/// * `fps` – frames per second used to turn `frame` into time (<= 0 → 30)
/// * `flags` – bit 0: snow, bit 1: twinkle (3 = both)
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn ct_render_ex(
    width: i32,
    height: i32,
    seed: u32,
    frame: i32,
    growth_percent: f64,
    fps: f64,
    flags: u32,
    pixels: *mut i32,
    len: i32,
) -> i32 {
    render_into(
        width,
        height,
        seed,
        frame,
        growth_percent,
        fps,
        flags,
        pixels,
        len,
    )
}

/// Library version as 0xMMmmpp (e.g. 0x000100 = 0.1.0).
#[unsafe(no_mangle)]
pub extern "C" fn ct_version() -> i32 {
    0x00_01_00
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_and_validates() {
        let (w, h) = (120, 140);
        let mut buf = vec![0i32; w * h];
        assert_eq!(ct_render(w as i32, h as i32, 7, 0, buf.as_mut_ptr(), buf.len() as i32), CT_OK);
        assert!(buf.iter().all(|&p| (p as u32) >> 24 == 0));
        assert!(buf.iter().any(|&p| p != buf[0]));
        assert_eq!(ct_render(0, 10, 1, 0, buf.as_mut_ptr(), buf.len() as i32), CT_ERR_SIZE);
        assert_eq!(ct_render(w as i32, h as i32, 1, 0, buf.as_mut_ptr(), 10), CT_ERR_BUFFER);
        assert_eq!(ct_render(w as i32, h as i32, 1, 0, std::ptr::null_mut(), 0), CT_ERR_BUFFER);
    }

    #[test]
    fn frames_differ_but_are_deterministic() {
        let (w, h) = (100, 100);
        let mut a = vec![0i32; w * h];
        let mut b = vec![0i32; w * h];
        let mut c = vec![0i32; w * h];
        ct_render(w as i32, h as i32, 3, 5, a.as_mut_ptr(), a.len() as i32);
        ct_render(w as i32, h as i32, 3, 6, b.as_mut_ptr(), b.len() as i32);
        ct_render(w as i32, h as i32, 3, 5, c.as_mut_ptr(), c.len() as i32);
        assert_ne!(a, b);
        assert_eq!(a, c);
    }
}
