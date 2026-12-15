//! Fractal Christmas tree: procedural generation + backend-independent rendering.
//!
//! The drawing goes through the small [`Canvas`] trait, so the same scene is
//! rendered by egui (desktop / web app) and by a software rasterizer (the DLL).
//!
//! Tree space: x is horizontal (0 = trunk axis, crown spans about -0.46..0.46),
//! y points up (0 = ground, ~0.95 = top of the trunk). [`Tree::paint`] maps it
//! into the target rectangle.
//!
//! Growth animation: every element has a `birth` time and a `dur` (duration)
//! in the global progress range 0..1. At progress `p` an element is
//! `clamp((p - birth) / dur, 0, 1)` grown.

use std::f32::consts::{PI, TAU};
use std::ops::{Add, Mul, Sub};

// ---------------------------------------------------------------------------
// Basic types
// ---------------------------------------------------------------------------

/// 2D point / vector (tree space or screen pixels, depending on context).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V2 {
    pub x: f32,
    pub y: f32,
}

pub const fn v2(x: f32, y: f32) -> V2 {
    V2 { x, y }
}

impl V2 {
    pub fn length(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
}
impl Add for V2 {
    type Output = V2;
    fn add(self, o: V2) -> V2 {
        v2(self.x + o.x, self.y + o.y)
    }
}
impl Sub for V2 {
    type Output = V2;
    fn sub(self, o: V2) -> V2 {
        v2(self.x - o.x, self.y - o.y)
    }
}
impl Mul<f32> for V2 {
    type Output = V2;
    fn mul(self, k: f32) -> V2 {
        v2(self.x * k, self.y * k)
    }
}

/// sRGB color with straight (not premultiplied) alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

pub const fn rgb(r: u8, g: u8, b: u8) -> Rgba {
    Rgba { r, g, b, a: 255 }
}

pub const WHITE: Rgba = rgb(255, 255, 255);
pub const BLACK: Rgba = rgb(0, 0, 0);

impl Rgba {
    /// Same color with alpha `a` (0..1).
    pub fn alpha(self, a: f32) -> Rgba {
        Rgba {
            a: (a.clamp(0.0, 1.0) * 255.0) as u8,
            ..self
        }
    }
    /// Multiply RGB by `k` (darken < 1 < brighten).
    pub fn shade(self, k: f32) -> Rgba {
        let f = |c: u8| (c as f32 * k).clamp(0.0, 255.0) as u8;
        Rgba {
            r: f(self.r),
            g: f(self.g),
            b: f(self.b),
            a: self.a,
        }
    }
    pub fn lerp(self, o: Rgba, t: f32) -> Rgba {
        let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
        Rgba {
            r: l(self.r, o.r),
            g: l(self.g, o.g),
            b: l(self.b, o.b),
            a: l(self.a, o.a),
        }
    }
}

/// Axis-aligned screen rectangle (pixels, y down).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Area {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

/// Drawing backend. All coordinates are screen pixels (y down), all shapes
/// should be anti-aliased and alpha-blended.
pub trait Canvas {
    /// Straight line with butt caps.
    fn line(&mut self, a: V2, b: V2, width: f32, color: Rgba);
    fn circle(&mut self, center: V2, radius: f32, color: Rgba);
    fn ellipse(&mut self, center: V2, rx: f32, ry: f32, color: Rgba);
    /// Filled convex polygon.
    fn polygon(&mut self, points: &[V2], color: Rgba);
    fn rect(&mut self, area: Area, color: Rgba);
    /// Rectangle filled with a vertical gradient from `top` to `bottom`.
    fn vertical_gradient(&mut self, area: Area, top: Rgba, bottom: Rgba);
}

// ---------------------------------------------------------------------------
// Small deterministic RNG (no external crates -> trivially WASM / DLL friendly)
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    /// SplitMix64
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in [0, 1)
    pub fn f(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }
    pub fn chance(&mut self, p: f32) -> bool {
        self.f() < p
    }
    pub fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[(self.next_u64() % items.len() as u64) as usize]
    }
}

// ---------------------------------------------------------------------------
// Model
// ---------------------------------------------------------------------------

/// One straight piece of wood (trunk, branch or twig).
struct Segment {
    a: V2,
    b: V2,
    width: f32,
    color: Rgba,
    birth: f32,
    dur: f32,
}

/// A single needle, grows outward from `base`.
struct Needle {
    base: V2,
    tip: V2,
    color: Rgba,
    birth: f32,
    dur: f32,
}

#[derive(Clone, Copy)]
enum OrnamentKind {
    Bauble,
    Gift { ribbon: Rgba, tilt: f32 },
    Drop,
}

struct Ornament {
    pos: V2,
    size: f32,
    color: Rgba,
    kind: OrnamentKind,
    birth: f32,
}

struct Light {
    pos: V2,
    color: Rgba,
    phase: f32,
    birth: f32,
}

struct BgTree {
    x: f32,
    height: f32,
    width: f32,
    shade: u8,
}

/// Branch drawing layers: back (behind the trunk), side, front.
const LAYERS: usize = 3;

pub struct Tree {
    pub seed: u64,
    segments: [Vec<Segment>; LAYERS],
    needles: [Vec<Needle>; LAYERS],
    roots: Vec<Segment>,
    trunk: Segment,
    ornaments: Vec<Ornament>,
    lights: Vec<Light>,
    bg_trees: Vec<BgTree>,
    top: f32,
}

/// Height at which the green crown starts / ends.
const CROWN_BOTTOM: f32 = 0.10;
const CROWN_TOP: f32 = 0.93;

/// Progress at which the star appears; after this only lights/ornaments change.
pub const STAR_BIRTH: f32 = 0.90;

/// Half-width of the tree cone at height `y`.
fn cone_half_width(y: f32) -> f32 {
    let t = ((y - CROWN_BOTTOM) / (CROWN_TOP - CROWN_BOTTOM)).clamp(0.0, 1.0);
    0.46 * (1.0 - t).powf(0.92) + 0.015
}

/// When the crown at height `y` starts to grow (bottom first, top last).
fn birth_at_height(y: f32) -> f32 {
    let t = ((y - CROWN_BOTTOM) / (CROWN_TOP - CROWN_BOTTOM)).clamp(0.0, 1.0);
    0.08 + 0.50 * t
}

const PALETTE: [Rgba; 9] = [
    rgb(220, 30, 50),   // red
    rgb(230, 40, 140),  // magenta
    rgb(245, 185, 40),  // gold
    rgb(40, 120, 230),  // blue
    rgb(40, 200, 220),  // cyan
    rgb(150, 60, 200),  // purple
    rgb(250, 120, 30),  // orange
    rgb(250, 90, 170),  // pink
    rgb(120, 200, 60),  // lime
];

const LIGHT_COLORS: [Rgba; 4] = [
    rgb(255, 230, 140),
    rgb(255, 200, 90),
    rgb(255, 250, 220),
    rgb(255, 160, 200),
];

fn dir(angle: f32) -> V2 {
    v2(angle.cos(), angle.sin())
}

fn local(progress: f32, birth: f32, dur: f32) -> f32 {
    ((progress - birth) / dur.max(1e-4)).clamp(0.0, 1.0)
}

/// Smooth "pop" used for ornaments: overshoots a little then settles at 1.
fn pop(t: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let s = 1.70158 * 1.4;
    let t1 = t - 1.0;
    1.0 + t1 * t1 * ((s + 1.0) * t1 + s)
}

/// Ease-out for wood growth.
fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

struct Builder<'a> {
    rng: &'a mut Rng,
    tree: &'a mut Tree,
}

impl Builder<'_> {
    /// Recursive fractal branch.
    #[allow(clippy::too_many_arguments)]
    fn branch(
        &mut self,
        layer: usize,
        start: V2,
        angle: f32,
        len: f32,
        width: f32,
        depth: u32,
        birth: f32,
        dur: f32,
        brightness: f32,
    ) {
        let end = start + dir(angle) * len;
        let wood = rgb(85, 60, 40).shade(brightness);
        self.tree.segments[layer].push(Segment {
            a: start,
            b: end,
            width,
            color: wood,
            birth,
            dur,
        });

        // needles along the segment, on both sides, pointing forward
        let needle_len = (0.010 + 0.022 * len.sqrt()).min(0.026) * self.rng.range(0.8, 1.15);
        let count = ((len / 0.0065) as usize).clamp(3, 60);
        for i in 0..count {
            let t = (i as f32 + self.rng.f()) / count as f32;
            let base = start + (end - start) * t;
            for side in [-1.0f32, 1.0] {
                if self.rng.chance(0.12) {
                    continue;
                }
                let a = angle + side * self.rng.range(0.55, 1.05);
                let l = needle_len * self.rng.range(0.7, 1.1) * (1.0 - 0.35 * t * t);
                let g = self.rng.range(0.0, 1.0);
                let base_col = rgb(18, 70, 38).lerp(rgb(70, 140, 70), g * g);
                // a touch of frost on some needle tips
                let col = if self.rng.chance(0.03) {
                    rgb(200, 225, 220)
                } else {
                    base_col.shade(brightness)
                };
                self.tree.needles[layer].push(Needle {
                    base,
                    tip: base + dir(a) * l,
                    color: col,
                    birth: birth + dur * t,
                    dur: dur * 0.6 + 0.02,
                });
            }
        }

        if depth == 0 {
            return;
        }

        // side twigs (the fractal part)
        let n_children = 2 + (self.rng.next_u64() % 3) as usize;
        for i in 0..n_children {
            let t = (i as f32 + 0.6 + self.rng.range(-0.2, 0.2)) / (n_children as f32 + 0.6);
            let side = if i % 2 == 0 { 1.0 } else { -1.0 };
            let child_start = start + (end - start) * t;
            let child_angle = angle + side * self.rng.range(0.45, 0.85) - 0.12;
            let child_len = len * self.rng.range(0.38, 0.55) * (1.0 - 0.4 * t);
            self.branch(
                layer,
                child_start,
                child_angle,
                child_len,
                width * 0.55,
                depth - 1,
                birth + dur * t,
                dur * 0.75,
                brightness,
            );
        }
    }
}

impl Tree {
    pub fn generate(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let top = CROWN_TOP + 0.02;

        let mut tree = Tree {
            seed,
            segments: Default::default(),
            needles: Default::default(),
            roots: Vec::new(),
            trunk: Segment {
                a: v2(0.0, -0.01),
                b: v2(0.0, top),
                width: 0.045,
                color: rgb(92, 64, 45),
                birth: 0.0,
                dur: 0.45,
            },
            ornaments: Vec::new(),
            lights: Vec::new(),
            bg_trees: Vec::new(),
            top,
        };

        // roots spreading at the base (like in the reference image)
        for i in 0..7 {
            let side = if i % 2 == 0 { -1.0 } else { 1.0 };
            tree.roots.push(Segment {
                a: v2(side * 0.004, 0.035),
                b: v2(side * rng.range(0.03, 0.075), rng.range(-0.008, 0.008)),
                width: rng.range(0.008, 0.016),
                color: rgb(80, 56, 40),
                birth: 0.0,
                dur: 0.10,
            });
        }

        let mut b = Builder {
            rng: &mut rng,
            tree: &mut tree,
        };

        // tiers of branches along the trunk; each branch has an azimuth around
        // the trunk so the tree looks round (pseudo 3D)
        let tiers = 34;
        for k in 0..tiers {
            let ty = k as f32 / (tiers - 1) as f32;
            let y = CROWN_BOTTOM + (CROWN_TOP - CROWN_BOTTOM - 0.02) * ty;
            let half = cone_half_width(y);
            let per_tier = 4 + (b.rng.next_u64() % 3) as usize;
            let az0 = b.rng.range(0.0, TAU);
            for j in 0..per_tier {
                let az = az0 + TAU * j as f32 / per_tier as f32 + b.rng.range(-0.3, 0.3);
                let (side_x, depth_z) = (az.cos(), az.sin());
                let projected = side_x.abs().max(0.30);
                let side = if side_x >= 0.0 { 1.0 } else { -1.0 };
                // lower branches droop, upper ones point slightly up
                let droop = (-0.38 + 0.62 * ty) + b.rng.range(-0.08, 0.08);
                let angle = if side > 0.0 { droop } else { PI - droop };
                let len = (half / droop.cos().max(0.6)) * projected * b.rng.range(0.85, 1.08);
                let layer = if depth_z < -0.35 {
                    0
                } else if depth_z > 0.35 {
                    2
                } else {
                    1
                };
                let brightness = 0.72 + 0.38 * (depth_z * 0.5 + 0.5);
                let birth = birth_at_height(y) + b.rng.range(-0.02, 0.02);
                let dur = 0.16 + 0.10 * (1.0 - ty);
                let depth = if len > 0.12 { 3 } else { 2 };
                b.branch(
                    layer,
                    v2(side * 0.006, y),
                    angle,
                    len,
                    0.010 + 0.010 * (1.0 - ty),
                    depth,
                    birth,
                    dur,
                    brightness,
                );
            }
        }

        // short twigs pointing towards the viewer, seen foreshortened: they
        // hang down from the trunk and hide it inside the crown
        for k in 0..tiers * 2 {
            let ty = k as f32 / (tiers * 2 - 1) as f32;
            let y = CROWN_BOTTOM + 0.03 + (CROWN_TOP - CROWN_BOTTOM - 0.05) * ty;
            let birth = birth_at_height(y) + 0.03;
            for side in [-1.0f32, 1.0] {
                let angle = -PI / 2.0 + side * b.rng.range(0.25, 0.9);
                let len = b.rng.range(0.035, 0.065) * (1.0 - 0.5 * ty);
                b.branch(2, v2(0.0, y), angle, len, 0.004, 1, birth, 0.12, 1.0);
            }
        }

        // ornaments: rejection sampling inside the cone so they don't overlap
        let target = 46;
        let mut attempts = 0;
        while b.tree.ornaments.len() < target && attempts < 4000 {
            attempts += 1;
            let y = b.rng.range(CROWN_BOTTOM + 0.04, CROWN_TOP - 0.06);
            let half = cone_half_width(y) * 0.88;
            let x = b.rng.range(-half, half);
            let roll = b.rng.f();
            let (kind, size) = if roll < 0.35 {
                let size = b.rng.range(0.022, 0.040) * (1.0 - 0.4 * (y / CROWN_TOP));
                (
                    OrnamentKind::Gift {
                        ribbon: b.rng.pick(&PALETTE),
                        tilt: b.rng.range(-0.18, 0.18),
                    },
                    size,
                )
            } else if roll < 0.82 {
                (OrnamentKind::Bauble, b.rng.range(0.011, 0.021))
            } else {
                (OrnamentKind::Drop, b.rng.range(0.012, 0.018))
            };
            let pos = v2(x, y);
            if b
                .tree
                .ornaments
                .iter()
                .any(|o| (o.pos - pos).length() < (o.size + size) * 1.15)
            {
                continue;
            }
            let color = b.rng.pick(&PALETTE);
            let birth = (birth_at_height(y) + 0.22).min(0.90) + b.rng.range(0.0, 0.05);
            b.tree.ornaments.push(Ornament {
                pos,
                size,
                color,
                kind,
                birth,
            });
        }
        // draw from top to bottom so lower (closer) ornaments overlap upper ones
        b.tree
            .ornaments
            .sort_by(|a, b| b.pos.y.partial_cmp(&a.pos.y).unwrap());

        // fairy lights
        for _ in 0..90 {
            let y = b.rng.range(CROWN_BOTTOM + 0.02, CROWN_TOP - 0.03);
            let half = cone_half_width(y) * 0.95;
            let pos = v2(b.rng.range(-half, half), y);
            let color = b.rng.pick(&LIGHT_COLORS);
            let phase = b.rng.range(0.0, TAU);
            let birth = 0.78 + 0.15 * b.rng.f();
            b.tree.lights.push(Light {
                pos,
                color,
                phase,
                birth,
            });
        }

        // misty snowy trees in the background
        for _ in 0..9 {
            let x = b.rng.range(-1.3, 1.3);
            b.tree.bg_trees.push(BgTree {
                x,
                height: b.rng.range(0.55, 1.15),
                width: b.rng.range(0.22, 0.42),
                shade: b.rng.range(200.0, 232.0) as u8,
            });
        }
        b.tree.bg_trees.sort_by_key(|t| std::cmp::Reverse(t.shade));

        tree
    }

    // -----------------------------------------------------------------------
    // Rendering
    // -----------------------------------------------------------------------

    /// Paint the whole scene into `area`.
    /// `progress` is the grow state 0..1, `time` (seconds) drives twinkling.
    pub fn paint(&self, c: &mut impl Canvas, area: Area, progress: f32, time: f32, twinkle: bool) {
        self.paint_base(c, area, progress);
        self.paint_decorations(c, area, progress, time, twinkle);
    }

    /// Background, trunk, branches and needles: everything that does not change
    /// over time once `progress` is fixed (so it can be cached).
    pub fn paint_base(&self, c: &mut impl Canvas, area: Area, progress: f32) {
        let m = Mapping::new(area);
        self.paint_background(c, area, &m);

        for r in &self.roots {
            let t = ease_out(local(progress, r.birth, r.dur));
            if t > 0.0 {
                c.line(m.p(r.a), m.p(r.a + (r.b - r.a) * t), r.width * m.scale, r.color);
            }
        }

        // trunk first: the crown hides it, like on a real fir
        let t_trunk = ease_out(local(progress, self.trunk.birth, self.trunk.dur));
        if t_trunk > 0.0 {
            let tr = &self.trunk;
            let end = tr.a + (tr.b - tr.a) * t_trunk;
            let w0 = tr.width * m.scale * 0.5;
            let w1 = (tr.width * 0.15 + tr.width * 0.85 * (1.0 - t_trunk)) * m.scale * 0.5;
            let (pa, pb) = (m.p(tr.a), m.p(end));
            c.polygon(
                &[
                    pa + v2(-w0, 0.0),
                    pa + v2(w0, 0.0),
                    pb + v2(w1, 0.0),
                    pb + v2(-w1, 0.0),
                ],
                tr.color,
            );
            c.line(
                pa + v2(-w0 * 0.4, 0.0),
                pb + v2(-w1 * 0.4, 0.0),
                (w0 * 0.25).max(1.0),
                rgb(120, 88, 62),
            );
        }

        for layer in 0..LAYERS {
            self.paint_layer(c, layer, progress, &m);
        }
    }

    /// Lights, ornaments and the star (drawn on top of [`Self::paint_base`]).
    pub fn paint_decorations(
        &self,
        c: &mut impl Canvas,
        area: Area,
        progress: f32,
        time: f32,
        twinkle: bool,
    ) {
        let m = Mapping::new(area);

        for l in &self.lights {
            let t = local(progress, l.birth, 0.05);
            if t <= 0.0 {
                continue;
            }
            let tw = if twinkle {
                0.55 + 0.45 * (time * 2.3 + l.phase).sin()
            } else {
                1.0
            };
            let p = m.p(l.pos);
            let r = 0.004 * m.scale;
            c.circle(p, r * 3.2, l.color.alpha(0.18 * t * tw));
            c.circle(p, r * 1.8, l.color.alpha(0.35 * t * tw));
            c.circle(p, r * 0.9, WHITE.alpha((0.6 + 0.4 * tw) * t));
        }

        for o in &self.ornaments {
            let t = pop(local(progress, o.birth, 0.07));
            if t > 0.0 {
                paint_ornament(c, o, t, &m);
            }
        }

        let star_t = pop(local(progress, STAR_BIRTH, 0.08));
        if star_t > 0.0 {
            let center = m.p(v2(0.0, self.top + 0.015));
            let r = 0.042 * m.scale * star_t;
            let glow = if twinkle { 0.8 + 0.2 * (time * 1.7).sin() } else { 1.0 };
            for (k, a) in [(2.6, 0.08), (1.9, 0.14), (1.35, 0.22)] {
                c.circle(center, r * k, rgb(255, 220, 120).alpha(a * glow));
            }
            star(c, center, r, r * 0.45, rgb(255, 196, 40));
            star(c, center - v2(0.0, r * 0.05), r * 0.55, r * 0.25, rgb(255, 236, 150));
        }
    }

    fn paint_layer(&self, c: &mut impl Canvas, layer: usize, progress: f32, m: &Mapping) {
        for s in &self.segments[layer] {
            let t = ease_out(local(progress, s.birth, s.dur));
            if t <= 0.0 {
                continue;
            }
            c.line(
                m.p(s.a),
                m.p(s.a + (s.b - s.a) * t),
                (s.width * m.scale * 0.75).max(0.6),
                s.color,
            );
        }
        let needle_w = (0.0022 * m.scale).max(0.8);
        for n in &self.needles[layer] {
            let t = ease_out(local(progress, n.birth, n.dur));
            if t <= 0.0 {
                continue;
            }
            c.line(m.p(n.base), m.p(n.base + (n.tip - n.base) * t), needle_w, n.color);
        }
    }

    fn paint_background(&self, c: &mut impl Canvas, area: Area, m: &Mapping) {
        c.vertical_gradient(area, rgb(168, 184, 200), rgb(226, 232, 238));

        // misty snowy fir silhouettes
        for t in &self.bg_trees {
            let base = v2(m.cx + t.x * m.scale, m.ground_y + 0.01 * m.scale);
            let col = rgb(t.shade, t.shade.saturating_add(6), t.shade.saturating_add(12));
            let tiers = 5;
            for k in 0..tiers {
                let f0 = k as f32 / tiers as f32;
                let f1 = (k + 1) as f32 / tiers as f32 + 0.12;
                let y0 = base.y - t.height * m.scale * f0 * 0.92;
                let y1 = base.y - t.height * m.scale * f1.min(1.0);
                let w = t.width * m.scale * (1.0 - f0) * 0.5;
                c.polygon(&[v2(base.x - w, y0), v2(base.x + w, y0), v2(base.x, y1)], col);
            }
        }
        // fog over the background trees
        c.rect(area, rgb(235, 240, 245).alpha(0.25));

        // snowy ground
        let gy = m.ground_y - 0.01 * m.scale;
        c.rect(
            Area {
                x: area.x,
                y: gy,
                w: area.w,
                h: area.bottom() - gy,
            },
            rgb(240, 244, 248),
        );
        c.ellipse(
            v2(m.cx, m.ground_y),
            0.45 * m.scale,
            0.035 * m.scale,
            rgb(214, 222, 232),
        );
    }
}

/// Tree space -> screen pixels.
struct Mapping {
    cx: f32,
    ground_y: f32,
    scale: f32,
}

impl Mapping {
    fn new(area: Area) -> Self {
        Self {
            cx: area.x + area.w * 0.5,
            ground_y: area.bottom() - area.h * 0.07,
            scale: (area.h * 0.86).min(area.w),
        }
    }
    fn p(&self, p: V2) -> V2 {
        v2(self.cx + p.x * self.scale, self.ground_y - p.y * self.scale)
    }
}

fn paint_ornament(c: &mut impl Canvas, o: &Ornament, t: f32, m: &Mapping) {
    let p = m.p(o.pos);
    let r = o.size * m.scale * t;
    let thread = rgb(230, 200, 120);
    match o.kind {
        OrnamentKind::Bauble => {
            c.line(p - v2(0.0, r * 1.9), p - v2(0.0, r), 1.0, thread);
            c.rect(
                Area {
                    x: p.x - r * 0.3,
                    y: p.y - r * 1.05 - r * 0.175,
                    w: r * 0.6,
                    h: r * 0.35,
                },
                rgb(235, 190, 70),
            );
            c.circle(p, r, o.color.shade(0.75));
            c.circle(p - v2(r * 0.12, r * 0.12), r * 0.8, o.color);
            c.circle(p - v2(r * 0.35, r * 0.38), r * 0.28, WHITE.alpha(0.75));
        }
        OrnamentKind::Drop => {
            c.line(p - v2(0.0, r * 2.6), p - v2(0.0, r * 1.6), 1.0, thread);
            c.polygon(
                &[p - v2(0.0, r * 1.7), p + v2(r * 0.9, r * 0.1), p + v2(-r * 0.9, r * 0.1)],
                o.color.shade(0.85),
            );
            c.circle(p + v2(0.0, r * 0.25), r * 0.92, o.color);
            c.circle(p + v2(-r * 0.3, 0.0), r * 0.25, WHITE.alpha(0.7));
        }
        OrnamentKind::Gift { ribbon, tilt } => {
            let h = r;
            let (s, co) = tilt.sin_cos();
            let rot = |v: V2| p + v2(v.x * co - v.y * s, v.x * s + v.y * co);
            let edge = o.color.shade(0.6);
            let corners = [
                rot(v2(-h, -h * 0.85)),
                rot(v2(h, -h * 0.85)),
                rot(v2(h, h * 0.85)),
                rot(v2(-h, h * 0.85)),
            ];
            c.polygon(&corners, o.color);
            // shading on the right part
            c.polygon(
                &[
                    rot(v2(h * 0.2, -h * 0.85)),
                    rot(v2(h, -h * 0.85)),
                    rot(v2(h, h * 0.85)),
                    rot(v2(h * 0.2, h * 0.85)),
                ],
                BLACK.alpha(0.18),
            );
            for i in 0..4 {
                c.line(corners[i], corners[(i + 1) % 4], 1.0, edge);
            }
            let rib = (h * 0.28).max(1.0);
            c.line(rot(v2(0.0, -h * 0.85)), rot(v2(0.0, h * 0.85)), rib, ribbon);
            c.line(rot(v2(-h, 0.0)), rot(v2(h, 0.0)), rib, ribbon);
            // bow
            let top = rot(v2(0.0, -h * 0.85));
            c.circle(top + v2(-h * 0.32, -h * 0.18), h * 0.28, ribbon);
            c.circle(top + v2(h * 0.32, -h * 0.18), h * 0.28, ribbon);
            c.circle(top + v2(0.0, -h * 0.1), h * 0.16, ribbon.shade(0.75));
        }
    }
}

/// Five-point star built from convex pieces (a pentagon + 5 tips).
fn star(c: &mut impl Canvas, center: V2, r_out: f32, r_in: f32, color: Rgba) {
    let pt = |i: usize, r: f32| {
        let a = -PI / 2.0 + i as f32 * PI / 5.0;
        center + v2(a.cos(), a.sin()) * r
    };
    let inner: Vec<V2> = (0..5).map(|k| pt(2 * k + 1, r_in)).collect();
    c.polygon(&inner, color);
    for k in 0..5 {
        c.polygon(&[pt((2 * k + 9) % 10, r_in), pt(2 * k, r_out), pt(2 * k + 1, r_in)], color);
    }
}

// ---------------------------------------------------------------------------
// Falling snow: stateless, position is a pure function of time, so the DLL can
// render any frame index directly and the app just advances a clock.
// ---------------------------------------------------------------------------

pub struct Snow {
    /// x0, y0 (0..1), radius factor, drift phase, fall speed
    flakes: Vec<[f32; 5]>,
}

impl Snow {
    pub fn new(seed: u64, count: usize) -> Self {
        let mut rng = Rng::new(seed ^ 0x5A0F_1A4E);
        Self {
            flakes: (0..count)
                .map(|_| {
                    let r = rng.range(0.8, 2.6);
                    [rng.f(), rng.f(), r, rng.range(0.0, TAU), 0.03 + 0.025 * r]
                })
                .collect(),
        }
    }

    /// Paint the flakes as they are at `time` seconds.
    /// Flake size scales with the area so small/large images look alike.
    pub fn paint(&self, c: &mut impl Canvas, area: Area, time: f32) {
        let size = (area.w.min(area.h) / 900.0).clamp(0.5, 3.0);
        for f in &self.flakes {
            let [x0, y0, r, phase, speed] = *f;
            let y = (y0 + time * speed).rem_euclid(1.04) - 0.02;
            let x = (x0 + 0.012 * (phase + time * 0.7).sin() + 0.004 * time).rem_euclid(1.0);
            c.circle(
                v2(area.x + x * area.w, area.y + y * area.h),
                r * size,
                WHITE.alpha(0.85),
            );
        }
    }
}
