//! The Grow trees window's tree in 3D, seen through a camera as the World
//! 3D view's: a drag turns it about the tree, from above or from below, a
//! right or middle drag (or a drag with Shift) moves it, the wheel brings
//! it nearer. A model is quads (a triangle is a quad of its last corner
//! twice), shaded once; every frame that the view moves they are turned,
//! seen in perspective, the ones facing away left out, and sorted from the
//! back to the front into one mesh that egui paints on the graphics card:
//! no depth buffer, no renderer of its own. The blocks' cutouts (leaves)
//! are see-through.
//!
//! Two kinds of model: a tree's blocks, each of its own model and
//! textures as the game draws it (an atlas of them; a whole cube as a box,
//! a mod's branch or leaves of its model's faces), and the tree as it grows before it is laid in
//! blocks (`massif_core::treegen::Plant`): its wood as bands turned to the
//! eye and shaded round, of its species' bark, down to twigs a pixel thin,
//! and its leaves as cards, each a spray of leaves or needles, lit by
//! their share of the sky, over the shadow the tree casts on the ground.

use crate::tree_atlas;
use egui::epaint::Vertex;
use egui::{Color32, Mesh, Pos2, Rect, Shape, pos2};
use massif_core::objects::ObjectDef;
use massif_core::treegen::{Leaf, Plant};
use std::sync::{Arc, Mutex};

type V3 = [f32; 3];

/// How a model is seen: turned about the up axis, from above (radians,
/// below the horizon under 0), brought nearer (`zoom` times nearer than
/// what shows it whole), and moved across the view (`pan`, in halves of
/// the view's height where the tree stands).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub pan: [f32; 2],
}

impl Default for View {
    fn default() -> Self {
        View { yaw: 0.6, pitch: 0.3, zoom: 1.0, pan: [0.0, 0.0] }
    }
}

/// The camera's vertical field of view, the World 3D view's.
const FOV: f32 = 50.0 * std::f32::consts::PI / 180.0;

impl View {
    /// Turned by a drag of `d` points, as the World 3D view turns.
    pub fn dragged(self, d: egui::Vec2) -> View {
        View { yaw: self.yaw - d.x * 0.008, pitch: (self.pitch + d.y * 0.006).clamp(-1.2, 1.55), ..self }
    }

    /// Moved by a drag of `d` points in a view `height` points tall.
    pub fn panned(self, d: egui::Vec2, height: f32) -> View {
        let k = 2.0 / height.max(1.0);
        View { pan: [self.pan[0] - d.x * k, self.pan[1] + d.y * k], ..self }
    }

    /// Brought nearer by a wheel's `scroll` points.
    pub fn scrolled(self, scroll: f32) -> View {
        View { zoom: (self.zoom * (scroll * 0.004).exp()).clamp(0.4, 12.0), ..self }
    }
}

/// A model, in blocks: x east, y up, z south, the ground at y = 0.
#[derive(Default)]
pub struct Model {
    pos: Vec<V3>,
    uv: Vec<Pos2>,
    color: Vec<Color32>,
    /// Corners counter-clockwise seen from outside, and whether it is seen
    /// from behind too.
    quads: Vec<([u32; 4], bool)>,
    texture: Option<egui::TextureHandle>,
    /// The middle of what stands over the ground, how far it reaches from
    /// it across and up.
    centre: V3,
    radius: f32,
    half_height: f32,
    /// How far the ground goes around the foot.
    ground: f32,
    /// Branches drawn as bands turned to the eye.
    bands: Vec<Band>,
    /// The cards' corners in the small sprays, for a tree seen small (as
    /// `uv`, or none), and how long a card is.
    uv_small: Vec<Pos2>,
    card: f32,
    /// The shadow it casts on the ground, over the ground's square.
    shadow: Option<egui::TextureHandle>,
    /// The ground under its foot (`lay_floor`), and its square: its
    /// north-west corner and its side, in blocks.
    floor: Option<egui::TextureHandle>,
    floor_at: [f32; 3],
    /// Whether it is of blocks (the foot's block from 0 to 1), not grown.
    blocky: bool,
    /// The last mesh made and what for.
    last: Mutex<Option<(Rect, View, Arc<Mesh>)>>,
    /// A grown tree as the graphics card draws it, and its pictures there.
    scene: Option<crate::tree_gpu::Scene>,
    gpu: Mutex<Option<crate::tree_gpu::Gpu>>,
}

/// A branch drawn as a band turned to the eye, shaded as round: its points
/// (where, its radius, how far along its bark in tiles, its colour and its
/// share of the sky), and its bark's tile if it shows one.
struct Band {
    pts: Vec<(V3, f32, f32, [u8; 3], f32)>,
    bark: Option<Rect>,
}

/// The sun, high in the south-west, in the model's axes.
const SUN: V3 = [-0.367, 0.816, 0.449];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn mul(a: V3, s: f32) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l > 1e-6 { mul(a, 1.0 / l) } else { [0.0, 1.0, 0.0] }
}
fn shade(c: [u8; 3], k: f32) -> Color32 {
    let f = |v: u8| (v as f32 * k).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(f(c[0]), f(c[1]), f(c[2]))
}
fn hash(a: u32, b: u32) -> f32 {
    let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    (h & 0xFFFF) as f32 / 65535.0
}

/// `base` whitened where snow lies, on what faces the sky (normal `n`).
fn snowy(base: [u8; 3], n: V3, snow: f32) -> [u8; 3] {
    if snow <= 0.0 || n[1] < 0.35 {
        return base;
    }
    let w = (snow * (n[1] - 0.35) / 0.65 * 1.6).min(1.0);
    let white = [240.0, 244.0, 250.0];
    [0, 1, 2].map(|i| (base[i] as f32 + (white[i] - base[i] as f32) * w) as u8)
}

/// Light on a face of normal `n`, the sun high in the south-west.
fn lit(n: V3) -> f32 {
    let sun = norm([-0.45, 1.0, 0.55]);
    let sky = 0.5 + 0.5 * n[1];
    0.42 + 0.18 * sky + 0.5 * dot(n, sun).max(0.0)
}

impl Model {
    fn vertex(&mut self, p: V3, uv: Pos2, c: Color32) -> u32 {
        self.pos.push(p);
        self.uv.push(uv);
        self.color.push(c);
        (self.pos.len() - 1) as u32
    }

    /// A quad of corners counter-clockwise seen from outside.
    fn quad(&mut self, corners: [V3; 4], uv: [Pos2; 4], c: Color32, both: bool) {
        let i = [0, 1, 2, 3].map(|j| self.vertex(corners[j], uv[j], c));
        self.quads.push((i, both));
    }

    /// Frames what stands over the ground (not what lies on it: fallen
    /// leaves, patches of roots).
    fn frame(&mut self, ground: f32) {
        let up: Vec<&V3> = self.pos.iter().chain(self.bands.iter().flat_map(|b| b.pts.iter().map(|p| &p.0))).filter(|p| p[1] > 0.1).collect();
        if up.is_empty() {
            (self.centre, self.radius, self.half_height) = ([0.0, 1.0, 0.0], 2.0, 1.0);
        } else {
            let lo = up.iter().fold([f32::MAX; 3], |m, p| [m[0].min(p[0]), m[1].min(p[1]), m[2].min(p[2])]);
            let hi = up.iter().fold([f32::MIN; 3], |m, p| [m[0].max(p[0]), m[1].max(p[1]), m[2].max(p[2])]);
            let lo = [lo[0], 0.0, lo[2]];
            self.centre = mul(add(lo, hi), 0.5);
            self.radius = up.iter().map(|p| (p[0] - self.centre[0]).hypot(p[2] - self.centre[2])).fold(1.0f32, f32::max);
            self.half_height = ((hi[1] - lo[1]) * 0.5).max(1.0);
        }
        self.ground = ground.max(self.radius * 0.8);
    }

    /// Lays the ground under its foot: a square of `ground`'s blocks a few
    /// wide (their textures in `cat`, else their colours), coarse dirt
    /// among them round the foot where the roots break it, fading out to
    /// its edges; a tree of blocks darkens it under its crown and at its
    /// foot (a grown one casts its own shadow over it).
    pub fn lay_floor(&mut self, ctx: &egui::Context, cat: Option<&massif_assets::Catalogue>, ground: &str) {
        const P: usize = 16;
        const S: usize = 4;
        let n = (self.radius * 0.9).round().clamp(3.0, 8.0) as i32;
        let cells = (2 * n + 1) as usize;
        let x0 = -(n as f32) - if self.blocky { 0.0 } else { 0.5 };
        let mid = x0 + cells as f32 * 0.5;
        // Each block's top: its texture, else its colour a little uneven.
        let top = |id: &str, colour: [u8; 3]| -> Vec<[u8; 4]> {
            let t = cat.and_then(|c| c.block(id).and_then(|b| b.top.as_deref().and_then(|k| c.texture(k)).map(|t| t.tinted(b.top_tint))));
            match t.filter(|t| t.width > 0 && t.height > 0) {
                Some(t) => {
                    let (w, h) = (t.width as usize, (t.height as usize).min(t.width as usize));
                    (0..P * P)
                        .map(|i| {
                            let (sx, sy) = ((i % P) * w / P, (i / P) * h / P);
                            let k = (sy * w + sx) * 4;
                            [t.rgba[k], t.rgba[k + 1], t.rgba[k + 2], 255]
                        })
                        .collect()
                }
                None => (0..P * P)
                    .map(|i| {
                        let k = 0.88 + 0.24 * hash(i as u32, colour[0] as u32 * 7 + colour[2] as u32);
                        let f = |c: u8| (c as f32 * k).min(255.0) as u8;
                        [f(colour[0]), f(colour[1]), f(colour[2]), 255]
                    })
                    .collect(),
            }
        };
        let fallback = if ground.ends_with("podzol") { [106, 78, 46] } else if ground.ends_with("dirt") { [121, 86, 58] } else { [104, 142, 68] };
        let (grass, coarse, rooted) = (top(ground, fallback), top("minecraft:coarse_dirt", [119, 85, 59]), top("minecraft:rooted_dirt", [128, 94, 68]));
        // (A tree of blocks: its crown's shadow under a sun high in the
        // south-west, and its foot's.)
        let mut dark = vec![0.0f32; cells * S * cells * S];
        if self.shadow.is_none() {
            let texel = 1.0 / S as f32;
            let side = cells * S;
            for (q, _) in &self.quads {
                let p = mul(q.iter().fold([0.0; 3], |a, &i| add(a, self.pos[i as usize])), 0.25);
                if p[1] < 0.2 {
                    continue;
                }
                let g = sub(p, mul(SUN, p[1] / SUN[1]));
                let sigma = (0.45 + 0.03 * p[1]) / texel;
                let (cx, cy) = ((g[0] - x0) / texel, (g[2] - x0) / texel);
                let reach = (sigma * 2.5).ceil() as i32;
                let w = 0.3 / (sigma * sigma * std::f32::consts::TAU) / (texel * texel);
                for y in (cy as i32 - reach).max(0)..(cy as i32 + reach + 1).min(side as i32) {
                    for x in (cx as i32 - reach).max(0)..(cx as i32 + reach + 1).min(side as i32) {
                        let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                        dark[y as usize * side + x as usize] += w * (-(dx * dx + dy * dy) / (2.0 * sigma * sigma)).exp();
                    }
                }
            }
        }
        let side = cells * P;
        let mut img = egui::ColorImage::new([side, side], vec![Color32::TRANSPARENT; side * side]);
        for j in 0..cells {
            for i in 0..cells {
                let (cx, cz) = (x0 + i as f32 + 0.5 - mid, x0 + j as f32 + 0.5 - mid);
                let d = cx.hypot(cz);
                let h = hash(i as u32 * 31 + 7, j as u32 * 17 + 3);
                let tile = if d < 1.2 { &rooted } else if d < 2.8 && h < 0.45 || h < 0.05 { &coarse } else { &grass };
                for y in 0..P {
                    for x in 0..P {
                        let (px, py) = (i * P + x, j * P + y);
                        let (wx, wz) = ((px as f32 + 0.5) / P as f32 - cells as f32 * 0.5, (py as f32 + 0.5) / P as f32 - cells as f32 * 0.5);
                        let r = cells as f32 * 0.5;
                        let e = ((wx.abs() / r).powi(4) + (wz.abs() / r).powi(4)).powf(0.25);
                        let fade = 1.0 - ((e - 0.55) / 0.43).clamp(0.0, 1.0).powi(2) * (3.0 - 2.0 * ((e - 0.55) / 0.43).clamp(0.0, 1.0));
                        let shade = if self.shadow.is_none() {
                            let k = dark[(py * S / P) * cells * S + px * S / P];
                            let foot = 0.32 * (-(wx.hypot(wz) / 1.5).powi(2)).exp();
                            1.0 - (0.42 * (1.0 - (-0.6 * k).exp()) + foot).min(0.55)
                        } else {
                            1.0
                        };
                        let c = tile[y * P + x];
                        let k = 0.95 * shade;
                        img.pixels[py * side + px] = Color32::from_rgba_unmultiplied((c[0] as f32 * k) as u8, (c[1] as f32 * k) as u8, (c[2] as f32 * k) as u8, (fade * 255.0) as u8);
                    }
                }
            }
        }
        self.floor = Some(ctx.load_texture("tree floor", img, egui::TextureOptions::NEAREST));
        self.floor_at = [x0, x0, cells as f32];
    }

    /// Draws a grown tree into `rect` on the graphics card (see
    /// `tree_gpu`), rounded by `corner`, its grass swaying if `sways` and
    /// the theme does not reduce motion. False when it cannot (a tree of
    /// blocks, no graphics card): `paint` it then.
    pub fn paint_gpu(&self, ui: &egui::Ui, rect: Rect, view: View, corner: f32, sways: bool) -> bool {
        let Some(scene) = &self.scene else { return false };
        let frame = crate::tree_gpu::Frame { centre: self.centre.into(), radius: self.radius, half_height: self.half_height };
        let camera = crate::tree_gpu::camera(frame, rect.size(), view, FOV);
        let still = !sways || crate::theme::reduce_motion(ui.ctx());
        let time = if still { 0.0 } else { ui.input(|i| i.time) as f32 };
        let drawn = crate::tree_gpu::paint(&self.gpu, scene, frame, ui.ctx(), ui.painter(), rect, &camera, time, corner);
        if drawn && !still {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        }
        drawn
    }

    /// Paints it into `rect` as `view` shows it, with the ground under it
    /// (`lay_floor`) and its shadow if `ground`.
    pub fn paint(&self, painter: &egui::Painter, rect: Rect, view: View, ground: bool) {
        let (sy, cy) = view.yaw.sin_cos();
        let (sp, cp) = view.pitch.sin_cos();
        let c = self.centre;
        let mid = rect.center();
        // The camera far enough back for the tree to fit, as wide as 92 %
        // of the view and as tall as 85 %, whichever way it is turned (its
        // near side nearer by its reach), and `zoom` times nearer.
        let tan = (FOV * 0.5).tan();
        let aspect = rect.width() / rect.height().max(1.0);
        let tall = self.half_height * cp.abs() + self.radius * sp.abs();
        let back = (tall / (0.85 * tan)).max(self.radius / (0.92 * tan * aspect)) + self.radius;
        let distance = back / view.zoom;
        // (Pixels a block at the distance of the tree's middle.)
        let focal = rect.height() * 0.5 / tan;
        let scale = focal / distance;
        let pan = [view.pan[0] * distance * tan, view.pan[1] * distance * tan];
        // (Screen x, screen up, depth towards the eye from the tree's middle.)
        let turn = |p: V3| -> V3 {
            let (x, y, z) = (p[0] - c[0], p[1] - c[1], p[2] - c[2]);
            let (xr, zr) = (x * cy + z * sy, -x * sy + z * cy);
            [xr - pan[0], y * cp - zr * sp - pan[1], zr * cp + y * sp]
        };
        // What comes nearer than this to the eye is left out.
        let near = (distance * 0.02).max(0.05);
        let to_screen = |v: V3| {
            let k = focal / (distance - v[2]).max(near);
            pos2(mid.x + v[0] * k, mid.y - v[1] * k)
        };
        let near_z = distance - near;
        // (The ground hides the tree from under it: not drawn.)
        let eye_y = c[1] + pan[1] * cp + distance * sp;
        if ground && eye_y > 0.05 {
            // Its ground, block by block (none come nearer than the near
            // plane), then its shadow.
            if let Some(floor) = &self.floor {
                let [x0, z0, side] = self.floor_at;
                let n = side.round().max(1.0) as usize;
                let mut m = Mesh::with_texture(floor.id());
                for j in 0..n {
                    for i in 0..n {
                        let corners = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)].map(|(a, b)| turn([x0 + side * a as f32 / n as f32, 0.0, z0 + side * b as f32 / n as f32]));
                        if corners.iter().any(|v| v[2] > near_z) {
                            continue;
                        }
                        let base = m.vertices.len() as u32;
                        for (k, (a, b)) in [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)].into_iter().enumerate() {
                            m.vertices.push(Vertex { pos: to_screen(corners[k]), uv: pos2(a as f32 / n as f32, b as f32 / n as f32), color: Color32::WHITE });
                        }
                        m.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
                    }
                }
                painter.add(Shape::Mesh(m.into()));
            }
            if let Some(shadow) = &self.shadow {
                let g = self.ground;
                let mut m = Mesh::with_texture(shadow.id());
                for (k, (x, z)) in [(-g, -g), (g, -g), (g, g), (-g, g)].into_iter().enumerate() {
                    m.vertices.push(Vertex { pos: to_screen(turn([x, 0.0, z])), uv: pos2((k == 1 || k == 2) as u8 as f32, (k >= 2) as u8 as f32), color: Color32::WHITE });
                }
                m.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
                painter.add(Shape::Mesh(m.into()));
            }
        }
        let mesh = {
            let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
            match &*last {
                Some((r, v, m)) if *r == rect && *v == view => m.clone(),
                _ => {
                    let m = Arc::new(self.mesh(&turn, &to_screen, near_z, scale));
                    *last = Some((rect, view, m.clone()));
                    m
                }
            }
        };
        painter.add(Shape::Mesh(mesh));
    }

    /// Moved by `d` blocks, with what the camera centres on.
    pub fn translate(&mut self, d: V3) {
        for p in &mut self.pos {
            *p = add(*p, d);
        }
        for b in &mut self.bands {
            for p in &mut b.pts {
                p.0 = add(p.0, d);
            }
        }
        self.centre = add(self.centre, d);
        self.floor_at = [self.floor_at[0] + d[0], self.floor_at[1] + d[2], self.floor_at[2]];
        *self.last.get_mut().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// What the camera centres on, and how far the model reaches from it
    /// across and up.
    pub fn framing(&self) -> (V3, f32, f32) {
        (self.centre, self.radius, self.half_height)
    }

    /// Framed as `framing` says (see [`framing`](Self::framing)) rather
    /// than as its own blocks would be: to keep the camera where it was.
    pub fn frame_as(&mut self, (centre, radius, half_height): (V3, f32, f32)) {
        (self.centre, self.radius, self.half_height) = (centre, radius, half_height);
        *self.last.get_mut().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// Where a point of the model shows in `rect` as [`paint`](Self::paint)
    /// lays it out for `view`, and how near the eye it is (more is nearer);
    /// `None` when it is behind the eye. To find what the pointer is over.
    pub fn projector(&self, rect: Rect, view: View) -> impl Fn(V3) -> Option<(Pos2, f32)> + use<> {
        let (sy, cy) = view.yaw.sin_cos();
        let (sp, cp) = view.pitch.sin_cos();
        let c = self.centre;
        let mid = rect.center();
        let tan = (FOV * 0.5).tan();
        let aspect = rect.width() / rect.height().max(1.0);
        let tall = self.half_height * cp.abs() + self.radius * sp.abs();
        let back = (tall / (0.85 * tan)).max(self.radius / (0.92 * tan * aspect)) + self.radius;
        let distance = back / view.zoom;
        let focal = rect.height() * 0.5 / tan;
        let pan = [view.pan[0] * distance * tan, view.pan[1] * distance * tan];
        let near = (distance * 0.02).max(0.05);
        move |p: V3| {
            let (x, y, z) = (p[0] - c[0], p[1] - c[1], p[2] - c[2]);
            let (xr, zr) = (x * cy + z * sy, -x * sy + z * cy);
            let v = [xr - pan[0], y * cp - zr * sp - pan[1], zr * cp + y * sp];
            if v[2] > distance - near {
                return None;
            }
            let k = focal / (distance - v[2]);
            Some((pos2(mid.x + v[0] * k, mid.y - v[1] * k), v[2]))
        }
    }

    /// Its mesh as `turn` turns it and `to_screen` lays it out, `scale`
    /// pixels a block where the tree stands; what is turned nearer than
    /// `near_z` left out.
    fn mesh(&self, turn: &dyn Fn(V3) -> V3, to_screen: &dyn Fn(V3) -> Pos2, near_z: f32, scale: f32) -> Mesh {
        let at: Vec<V3> = self.pos.iter().map(|&p| turn(p)).collect();
        let screen: Vec<Pos2> = at.iter().map(|&p| to_screen(p)).collect();
        // The quads seen, by their depth.
        let mut seen: Vec<(f32, [u32; 4])> = Vec::with_capacity(self.quads.len());
        for (q, both) in &self.quads {
            if q.iter().any(|&i| at[i as usize][2] > near_z) {
                continue;
            }
            if !both {
                // (By the diagonals on the screen, its y down: a quad
                // narrowed to a triangle too.)
                let [a, b, cc, d] = q.map(|i| screen[i as usize]);
                let facing = (cc.x - a.x) * (d.y - b.y) - (cc.y - a.y) * (d.x - b.x);
                if facing >= 0.0 {
                    continue;
                }
            }
            let [a, b, cc, d] = q.map(|i| at[i as usize]);
            seen.push(((a[2] + b[2] + cc[2] + d[2]) * 0.25, *q));
        }
        let mut mesh = Mesh::with_texture(self.texture.as_ref().map_or(egui::TextureId::default(), |t| t.id()));
        // (A card a few pixels long shows the small sprays.)
        let uv = if !self.uv_small.is_empty() && self.card * scale < 40.0 { &self.uv_small } else { &self.uv };
        mesh.vertices = screen.iter().zip(uv).zip(&self.color).map(|((&pos, &uv), &color)| Vertex { pos, uv, color }).collect();
        self.bands(&mut mesh, &mut seen, turn, to_screen, near_z, scale);
        seen.sort_unstable_by(|x, y| x.0.total_cmp(&y.0));
        mesh.indices.reserve(seen.len() * 6);
        for (_, [a, b, c, d]) in seen {
            mesh.indices.extend_from_slice(&[a, b, c]);
            if d != c {
                mesh.indices.extend_from_slice(&[a, c, d]);
            }
        }
        mesh
    }

    /// Its branches into `mesh`, as bands turned to the eye: five vertices
    /// across, shaded as a round branch's sides are, its bark laid round
    /// it as on a cylinder fixed on the tree (so that it turns with the
    /// tree), those a pixel thin and less as one line fading out. Their
    /// quads into `seen` at the depth of the branch's near side.
    fn bands(&self, mesh: &mut Mesh, seen: &mut Vec<(f32, [u32; 4])>, turn: &dyn Fn(V3) -> V3, to_screen: &dyn Fn(V3) -> Pos2, near_z: f32, scale: f32) {
        if self.bands.is_empty() {
            return;
        }
        let o = turn(self.centre);
        let sun = norm(sub(turn(add(self.centre, SUN)), o));
        let pixel = 1.0 / scale;
        let white = tree_atlas::white();
        /// A band's row across: its corners, their colours and where they
        /// are across the bark's tile.
        #[derive(Clone, Copy)]
        struct Row {
            p: [V3; 5],
            c: [Color32; 5],
            u: [f32; 5],
            v: f32,
        }
        let lerp = |a: &Row, b: &Row, t: f32| -> Row {
            let mix = |x: Color32, y: Color32| Color32::from_rgba_premultiplied((x.r() as f32 + (y.r() as f32 - x.r() as f32) * t) as u8, (x.g() as f32 + (y.g() as f32 - x.g() as f32) * t) as u8, (x.b() as f32 + (y.b() as f32 - x.b() as f32) * t) as u8, (x.a() as f32 + (y.a() as f32 - x.a() as f32) * t) as u8);
            Row { p: [0, 1, 2, 3, 4].map(|i| add(a.p[i], mul(sub(b.p[i], a.p[i]), t))), c: [0, 1, 2, 3, 4].map(|i| mix(a.c[i], b.c[i])), u: [0, 1, 2, 3, 4].map(|i| a.u[i] + (b.u[i] - a.u[i]) * t), v: a.v + (b.v - a.v) * t }
        };
        // The five vertices across, by their angle round the branch from
        // the side turned to the eye.
        const ROUND: [f32; 5] = [-std::f32::consts::FRAC_PI_2, -std::f32::consts::FRAC_PI_4, 0.0, std::f32::consts::FRAC_PI_4, std::f32::consts::FRAC_PI_2];
        // (A tile of bark goes half the way round, mirrored the other half.)
        let fold = |x: f32| {
            let f = x.rem_euclid(2.0);
            if f > 1.0 { 2.0 - f } else { f }
        };
        for band in &self.bands {
            let n = band.pts.len();
            if n < 2 {
                continue;
            }
            let at: Vec<V3> = band.pts.iter().map(|p| turn(p.0)).collect();
            let mut side = vec![[0.0f32; 2]; n];
            for i in 0..n - 1 {
                let (dx, dy) = (at[i + 1][0] - at[i][0], at[i + 1][1] - at[i][1]);
                let l = dx.hypot(dy);
                if l > 1e-7 {
                    for j in [i, i + 1] {
                        side[j][0] -= dy / l;
                        side[j][1] += dx / l;
                    }
                }
            }
            let rows: Vec<Row> = (0..n)
                .map(|i| {
                    let (here, r, v, c, light) = band.pts[i];
                    let l = side[i][0].hypot(side[i][1]);
                    let s = if l > 1e-6 { [side[i][0] / l, side[i][1] / l, 0.0] } else { [1.0, 0.0, 0.0] };
                    // How far round the branch the side turned to the eye
                    // is, from a line fixed on the tree, and which way
                    // round the band's +s side is from it.
                    let (j0, j1) = if i + 1 < n { (i, i + 1) } else { (i - 1, i) };
                    let along = norm(sub(band.pts[j1].0, band.pts[j0].0));
                    let line = norm(sub([0.31, 0.0, 0.95], mul(along, dot([0.31, 0.0, 0.95], along))));
                    let (t, q) = (norm(sub(at[j1], at[j0])), sub(turn(add(here, line)), turn(here)));
                    let quarter = cross(t, q);
                    let eye = sub([0.0, 0.0, 1.0], mul(t, t[2]));
                    let facing = dot(eye, quarter).atan2(dot(eye, q));
                    let way = if (dot(s, quarter).atan2(dot(s, q)) - facing).sin() >= 0.0 { 1.0 } else { -1.0 };
                    let u = ROUND.map(|a| fold((facing + way * a) / std::f32::consts::PI));
                    // (Thinner than a pixel: a pixel, fainter.)
                    let w = r.max(pixel * 0.5);
                    let alpha = (r / (pixel * 0.5)).min(1.0);
                    let lit = |n: V3, edge: f32| {
                        let k = ((0.3 + 0.42 * light) + 0.62 * dot(norm(n), sun).max(0.0) * (0.3 + 0.7 * light)) * edge;
                        let f = |x: u8| (x as f32 * k * alpha).round().clamp(0.0, 255.0) as u8;
                        Color32::from_rgba_premultiplied(f(c[0]), f(c[1]), f(c[2]), (alpha * 255.0) as u8)
                    };
                    let p = at[i];
                    Row { p: ROUND.map(|a| add(p, mul(s, w * a.sin()))), c: ROUND.map(|a| lit([s[0] * 0.85 * a.sin(), s[1] * 0.85 * a.sin(), a.cos().max(0.53)], 1.0 - 0.18 * a.sin() * a.sin())), u, v }
                })
                .collect();
            let thin = band.bark.is_none() || band.pts.iter().all(|p| p.1 * scale < 2.0);
            let mut piece = |a: &Row, b: &Row, depth: f32, mesh: &mut Mesh| {
                let (v0, v1) = (a.v, b.v);
                let uv = |row: &Row, col: usize, v: f32| match band.bark {
                    Some(r) if !thin => pos2(r.min.x + r.width() * row.u[col], r.min.y + r.height() * v),
                    _ => white,
                };
                let first = mesh.vertices.len() as u32;
                let cols: &[usize] = if thin { &[0, 4] } else { &[0, 1, 2, 3, 4] };
                for (row, v) in [(a, v0), (b, v1)] {
                    for &col in cols {
                        mesh.vertices.push(Vertex { pos: to_screen(row.p[col]), uv: uv(row, col, v), color: if thin { row.c[2] } else { row.c[col] } });
                    }
                }
                let w = cols.len() as u32;
                for k in 0..w - 1 {
                    seen.push((depth, [first + k, first + k + 1, first + w + k + 1, first + w + k]));
                }
            };
            for i in 0..n - 1 {
                if at[i][2] > near_z || at[i + 1][2] > near_z {
                    continue;
                }
                let depth = (at[i][2] + at[i + 1][2]) * 0.5 + (band.pts[i].1 + band.pts[i + 1].1) * 0.5;
                let (a, b) = (&rows[i], &rows[i + 1]);
                let fa = a.v.floor();
                let (va, vb) = (a.v - fa, b.v - fa);
                if thin || vb <= 1.0 {
                    piece(&Row { v: va, ..*a }, &Row { v: vb.min(1.0), ..*b }, depth, mesh);
                } else {
                    // Its bark's tile ends on the way: two pieces.
                    let t = ((1.0 - va) / (vb - va)).clamp(0.0, 1.0);
                    let m = lerp(a, b, t);
                    piece(&Row { v: va, ..*a }, &Row { v: 1.0, ..m }, depth, mesh);
                    piece(&Row { v: 0.0, ..m }, &Row { v: (vb - 1.0).min(1.0), ..*b }, depth, mesh);
                }
            }
        }
    }
}

/// How a block is drawn.
#[derive(Clone, Copy)]
enum Look {
    Air,
    /// A box over the cell's `lo` to `hi` (0 to 1 each way), of its tiles
    /// (top, side, bottom) and colour; `cut` with see-through holes;
    /// `whole` whether it hides what is beside it.
    Box { lo: V3, hi: V3, tiles: [usize; 3], tint: [u8; 3], cut: bool, whole: bool, axis: u8 },
    /// Lying flat on the cell's floor (fallen leaves, petals).
    Flat { tile: usize, tint: [u8; 3] },
    /// The faces of its model (by their index in the list of models).
    Model(usize),
}

/// A face of a block's model: its corners in the block (a triangle's last
/// twice), its tile and where its corners are on it, its colour.
struct Face {
    corners: [V3; 4],
    tile: usize,
    st: [[f32; 2]; 4],
    color: Color32,
}

thread_local! {
    /// The game's and the mods' models, read from the archives of the
    /// catalogue they were read for (by its files).
    static LIBRARY: std::cell::RefCell<Option<(Vec<std::path::PathBuf>, std::rc::Rc<massif_render::models::Library>)>> = const { std::cell::RefCell::new(None) };
}

/// The models of the blocks of `cat`, read once.
fn library(cat: &massif_assets::Catalogue) -> std::rc::Rc<massif_render::models::Library> {
    let files: Vec<std::path::PathBuf> = std::iter::once(cat.source.clone()).chain(cat.mods.iter().map(|m| m.path.clone())).collect();
    LIBRARY.with(|l| {
        let mut l = l.borrow_mut();
        match &*l {
            Some((f, lib)) if *f == files => lib.clone(),
            _ => {
                let lib = std::rc::Rc::new(massif_render::models::Library::of(cat));
                *l = Some((files, lib.clone()));
                lib
            }
        }
    })
}

/// The atlas of textures: tiles of `TILE` pixels, the first plain white.
struct Atlas {
    tiles: Vec<Vec<u8>>,
    keys: Vec<(String, massif_assets::Tint)>,
}

const TILE: usize = 32;

impl Atlas {
    fn new() -> Atlas {
        Atlas { tiles: vec![vec![255; TILE * TILE * 4]], keys: vec![(String::new(), massif_assets::Tint::None)] }
    }

    /// The tile of texture `key` tinted, made if new (from the catalogue,
    /// else the models' archives); the white one when there is no such
    /// texture.
    fn tile(&mut self, cat: &massif_assets::Catalogue, lib: Option<&massif_render::models::Library>, key: Option<&str>, tint: massif_assets::Tint) -> usize {
        let Some(key) = key else { return 0 };
        if let Some(i) = self.keys.iter().position(|(k, t)| k == key && *t == tint) {
            return i;
        }
        // A texture coloured already (a mod's autumn leaves, which the mod
        // colours itself) is not tinted again: the grass's or the foliage's
        // green over orange would make it black.
        let tinted = |t: &massif_assets::Texture| if coloured(t) { t.clone() } else { t.tinted(tint) };
        let t = match cat.texture(key) {
            Some(t) => tinted(t),
            None => match lib.and_then(|l| l.texture(key)) {
                Some(t) => tinted(&t),
                None => return 0,
            },
        };
        // (An animated texture's first frame.)
        let (w, h) = (t.width as usize, (t.height as usize).min(t.width as usize));
        if w == 0 || h == 0 {
            return 0;
        }
        let mut px = vec![0u8; TILE * TILE * 4];
        for y in 0..TILE {
            for x in 0..TILE {
                let (sx, sy) = (x * w / TILE, y * h / TILE);
                let i = (sy * w + sx) * 4;
                px[(y * TILE + x) * 4..][..4].copy_from_slice(&t.rgba[i..i + 4]);
            }
        }
        self.tiles.push(px);
        self.keys.push((key.to_owned(), tint));
        self.tiles.len() - 1
    }

    /// Its image, and where tile `k`'s corners are in it (inset half a
    /// pixel, so that the next tile never bleeds in).
    fn image(&self) -> (egui::ColorImage, usize) {
        let cols = (self.tiles.len() as f32).sqrt().ceil().max(1.0) as usize;
        let rows = self.tiles.len().div_ceil(cols);
        let (w, h) = (cols * TILE, rows * TILE);
        let mut rgba = vec![0u8; w * h * 4];
        for (k, t) in self.tiles.iter().enumerate() {
            let (ox, oy) = (k % cols * TILE, k / cols * TILE);
            for y in 0..TILE {
                rgba[((oy + y) * w + ox) * 4..][..TILE * 4].copy_from_slice(&t[y * TILE * 4..][..TILE * 4]);
            }
        }
        (egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba), cols)
    }
}

/// Whether a texture has colours of its own, rather than the greys the
/// game tints (by the biome's grass or foliage): the mean saturation of its
/// visible pixels over a quarter.
fn coloured(t: &massif_assets::Texture) -> bool {
    let (mut sum, mut n) = (0.0f32, 0u32);
    for p in t.rgba.as_chunks::<4>().0 {
        if p[3] > 16 {
            let (hi, lo) = (p[0].max(p[1]).max(p[2]) as f32, p[0].min(p[1]).min(p[2]) as f32);
            sum += if hi > 0.0 { (hi - lo) / hi } else { 0.0 };
            n += 1;
        }
    }
    n > 0 && sum / n as f32 > 0.25
}

/// Where `st` (0 to 1 across tile `k`) is in the atlas.
fn tile_at(k: usize, cols: usize, rows: usize, st: [f32; 2]) -> Pos2 {
    let (w, h) = ((cols * TILE) as f32, (rows * TILE) as f32);
    let (x0, y0) = ((k % cols * TILE) as f32, (k / cols * TILE) as f32);
    let inset = 0.02;
    pos2((x0 + inset + st[0].clamp(0.0, 1.0) * (TILE as f32 - 2.0 * inset)) / w, (y0 + inset + st[1].clamp(0.0, 1.0) * (TILE as f32 - 2.0 * inset)) / h)
}

fn tile_uv(k: usize, cols: usize, rows: usize, lo: [f32; 2], hi: [f32; 2]) -> [Pos2; 4] {
    let (w, h) = ((cols * TILE) as f32, (rows * TILE) as f32);
    let (x0, y0) = ((k % cols * TILE) as f32, (k / cols * TILE) as f32);
    let inset = 0.02;
    let u = |f: f32| (x0 + inset + f * (TILE as f32 - 2.0 * inset)) / w;
    let v = |f: f32| (y0 + inset + f * (TILE as f32 - 2.0 * inset)) / h;
    [pos2(u(lo[0]), v(lo[1])), pos2(u(lo[0]), v(hi[1])), pos2(u(hi[0]), v(hi[1])), pos2(u(hi[0]), v(lo[1]))]
}

/// The ground a tree of `leaves` stands on: podzol under a conifer's
/// needles, grass under the rest.
pub fn ground_for(leaves: &str) -> &'static str {
    if ["needles", "spruce", "pine", "fir"].iter().any(|w| leaves.contains(w)) { "minecraft:podzol" } else { "minecraft:grass_block" }
}

/// A tree's blocks, each of its model and textures (`cat`; a whole cube
/// as a box, without the faces between two), or a box of its colour where
/// there are none. What lies under the foot is in the ground: only the top
/// of its highest layer shows, as patches of the ground.
pub fn blocks(ctx: &egui::Context, def: &ObjectDef, cat: Option<&massif_assets::Catalogue>) -> Model {
    let (mut m, image) = build(def, cat);
    let options = egui::TextureOptions { magnification: egui::TextureFilter::Nearest, minification: egui::TextureFilter::Linear, ..Default::default() };
    m.texture = Some(ctx.load_texture("grown tree blocks", image, options));
    m
}

/// A tree's blocks as [`blocks`] makes them, and the atlas of their
/// textures.
fn build(def: &ObjectDef, cat: Option<&massif_assets::Catalogue>) -> (Model, egui::ColorImage) {
    let [w, h, l] = def.size.map(|s| s as usize);
    let foot = def.anchor[1] as usize;
    let mut atlas = Atlas::new();
    let lib = cat.map(library);
    let mut models: Vec<Vec<Face>> = Vec::new();
    let looks: Vec<Look> = def
        .palette
        .iter()
        .enumerate()
        .map(|(k, state)| {
            let id = state.split('[').next().unwrap_or(state);
            if k == 0 || id.ends_with(":air") {
                return Look::Air;
            }
            // (The shells a trunk of Dynamic Trees wider than a block has
            // around it: what is seen is the trunk.)
            if id == "dynamictrees:trunk_shell" {
                return Look::Air;
            }
            let leafy = id.ends_with("leaves") || id.ends_with("needles") || id.contains("leaf_branch") || id.contains("needles_");
            let block = cat.and_then(|c| c.block(id));
            let colour = def.color(k as u16);
            let (tiles, tint) = match (cat, block) {
                (Some(c), Some(b)) => {
                    let top = atlas.tile(c, lib.as_deref(), b.top.as_deref(), b.top_tint);
                    let side = atlas.tile(c, lib.as_deref(), b.side.as_deref().or(b.top.as_deref()), b.side_tint);
                    let bottom = atlas.tile(c, lib.as_deref(), b.bottom.as_deref().or(b.top.as_deref()), b.top_tint);
                    let plain = top == 0 && side == 0;
                    ([top, side, bottom], if plain { colour } else { [255, 255, 255] })
                }
                _ => ([0, 0, 0], colour),
            };
            // A block not a whole cube, or leaves a mod draws as a bush:
            // the faces of its model.
            if let (Some(c), Some(b), Some(lib)) = (cat, block, lib.as_deref())
                && (!b.full_cube || leafy)
            {
                let props: Vec<(&str, &str)> = state.split_once('[').map(|(_, p)| p.trim_end_matches(']').split(',').filter_map(|kv| kv.split_once('=')).collect()).unwrap_or_default();
                let quads = lib.quads(id, &props);
                let cube = quads.len() == 6 && quads.iter().all(|q| q.corners().iter().flatten().all(|&v| v == 0.0 || v == 1.0));
                if !quads.is_empty() && !cube {
                    let tinted = if b.top_tint != massif_assets::Tint::None { b.top_tint } else { b.side_tint };
                    let faces = quads
                        .iter()
                        .map(|q| {
                            let at = |a: f32, b: f32| [0, 1, 2].map(|k| q.origin[k] + q.u[k] * a + q.v[k] * b);
                            let st = |a: f32, b: f32| [0, 1].map(|k| q.st[0][k] + (q.st[1][k] - q.st[0][k]) * a + (q.st[2][k] - q.st[0][k]) * b);
                            let (corners, st) = if q.triangle { ([at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0), at(0.0, 1.0)], [st(0.0, 0.0), st(1.0, 0.0), st(0.0, 1.0), st(0.0, 1.0)]) } else { ([at(0.0, 0.0), at(1.0, 0.0), at(1.0, 1.0), at(0.0, 1.0)], [st(0.0, 0.0), st(1.0, 0.0), st(1.0, 1.0), st(0.0, 1.0)]) };
                            // The game's light on a face, by which way it faces.
                            let n = norm(cross(q.u, q.v));
                            let k = 0.6 * n[0] * n[0] + 0.8 * n[2] * n[2] + if n[1] > 0.0 { 1.0 } else { 0.5 } * n[1] * n[1];
                            Face { corners, tile: atlas.tile(c, Some(lib), Some(&q.texture), if q.tinted { tinted } else { massif_assets::Tint::None }), st, color: shade([255, 255, 255], k) }
                        })
                        .collect();
                    models.push(faces);
                    return Look::Model(models.len() - 1);
                }
            }
            if id.ends_with("leaf_litter") || id.ends_with("pink_petals") {
                return Look::Flat { tile: tiles[0], tint };
            }
            if id == "minecraft:snow" {
                let layers = state.split("layers=").nth(1).and_then(|s| s.split([',', ']']).next()).and_then(|n| n.parse::<f32>().ok()).unwrap_or(1.0);
                return Look::Box { lo: [0.0; 3], hi: [1.0, layers / 8.0, 1.0], tiles, tint, cut: false, whole: false, axis: 1 };
            }
            if id.ends_with(":vine") {
                // A thin sheet against the side it holds to.
                let side = |s: &str| state.contains(&format!("{s}=true"));
                let (lo, hi) = if side("east") {
                    ([0.94, 0.0, 0.0], [1.0, 1.0, 1.0])
                } else if side("west") {
                    ([0.0; 3], [0.06, 1.0, 1.0])
                } else if side("south") {
                    ([0.0, 0.0, 0.94], [1.0, 1.0, 1.0])
                } else {
                    ([0.0; 3], [1.0, 1.0, 0.06])
                };
                return Look::Box { lo, hi, tiles: [tiles[1]; 3], tint, cut: true, whole: false, axis: 1 };
            }
            let full = leafy || block.map_or(id.ends_with("_log") || id.ends_with("_wood"), |b| b.full_cube);
            // (A log lying along x or z shows its rings at its ends.)
            let axis = if state.contains("axis=x") { 0 } else if state.contains("axis=z") { 2 } else { 1 };
            // Without its model, a fence or a wall as its post and the arms
            // it joins its neighbours by, as the game shapes it.
            let (fence, wall) = (id.ends_with("_fence"), id.ends_with("_wall"));
            if !full && (fence || wall) {
                let joined = |side: &str| state.split(['[', ',', ']']).any(|kv| kv.split_once('=').is_some_and(|(k, v)| k == side && v != "false" && v != "none"));
                let (post, arm, high) = if fence { (0.125, 0.0625, 0.9375) } else { (0.25, 0.1875, 0.875) };
                let mut parts = vec![([0.5 - post, 0.0, 0.5 - post], [0.5 + post, 1.0, 0.5 + post])];
                for (side, lo, hi) in [("north", [0.5 - arm, 0.0, 0.0], [0.5 + arm, high, 0.5]), ("south", [0.5 - arm, 0.0, 0.5], [0.5 + arm, high, 1.0]), ("west", [0.0, 0.0, 0.5 - arm], [0.5, high, 0.5 + arm]), ("east", [0.5, 0.0, 0.5 - arm], [1.0, high, 0.5 + arm])] {
                    if joined(side) {
                        parts.push((if fence { [lo[0], 0.375, lo[2]] } else { lo }, hi));
                    }
                }
                let color = |k: f32| shade(tint, k);
                let faces = parts
                    .into_iter()
                    .flat_map(|(lo, hi)| {
                        let ([x0, y0, z0], [x1, y1, z1]) = (lo, hi);
                        [
                            ([[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]], tiles[0], 1.0, [x0, z0, x1, z1]),
                            ([[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]], tiles[2], 0.5, [x0, z0, x1, z1]),
                            ([[x1, y1, z1], [x1, y0, z1], [x1, y0, z0], [x1, y1, z0]], tiles[1], 0.6, [z0, 1.0 - y1, z1, 1.0 - y0]),
                            ([[x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]], tiles[1], 0.6, [z0, 1.0 - y1, z1, 1.0 - y0]),
                            ([[x0, y1, z1], [x0, y0, z1], [x1, y0, z1], [x1, y1, z1]], tiles[1], 0.8, [x0, 1.0 - y1, x1, 1.0 - y0]),
                            ([[x1, y1, z0], [x1, y0, z0], [x0, y0, z0], [x0, y1, z0]], tiles[1], 0.8, [x0, 1.0 - y1, x1, 1.0 - y0]),
                        ]
                    })
                    .map(|(corners, tile, k, [u0, v0, u1, v1])| Face { corners, tile, st: [[u0, v0], [u0, v1], [u1, v1], [u1, v0]], color: color(k) })
                    .collect();
                models.push(faces);
                return Look::Model(models.len() - 1);
            }
            if full {
                Look::Box { lo: [0.0; 3], hi: [1.0; 3], tiles, tint, cut: leafy, whole: !leafy, axis }
            } else {
                Look::Box { lo: [0.25; 3], hi: [0.75; 3], tiles, tint, cut: false, whole: false, axis }
            }
        })
        .collect();
    let (image, cols) = atlas.image();
    let rows = atlas.tiles.len().div_ceil(cols);
    let mut m = Model { blocky: true, ..Default::default() };
    let look = |x: i64, y: i64, z: i64| -> Look {
        if x < 0 || y < 0 || z < 0 || x >= w as i64 || y >= h as i64 || z >= l as i64 {
            return Look::Air;
        }
        looks.get(def.at(x as usize, y as usize, z as usize) as usize).copied().unwrap_or(Look::Air)
    };
    let hides = |x: i64, y: i64, z: i64, leafy: bool| match look(x, y, z) {
        Look::Box { whole, cut, .. } => whole || (leafy && cut),
        _ => false,
    };
    let (ax, az) = (def.anchor[0] as f32, def.anchor[2] as f32);
    // The branches of Dynamic Trees: each as thick as it is, reaching to
    // those it joins and to the soil.
    let radii: Vec<Option<f32>> = def.palette.iter().map(|s| massif_core::treegen::dynamic::branch_radius(s).map(|r| r as f32 / 16.0)).collect();
    let branch = |x: i64, y: i64, z: i64| {
        if x < 0 || y < 0 || z < 0 || x >= w as i64 || y >= h as i64 || z >= l as i64 {
            return None;
        }
        let k = def.at(x as usize, y as usize, z as usize) as usize;
        if massif_core::treegen::dynamic::is_rooty(&def.palette[k]) { Some(0.5) } else { radii.get(k).copied().flatten() }
    };
    for y in foot.saturating_sub(1)..h {
        let under = y < foot;
        for z in 0..l {
            for x in 0..w {
                let (xi, yi, zi) = (x as i64, y as i64, z as i64);
                let o = [x as f32 - ax, y as f32 - foot as f32, z as f32 - az];
                if let (Some(r), Look::Box { tiles, tint, .. }) = (radii.get(def.at(x, y, z) as usize).copied().flatten(), look(xi, yi, zi)) {
                    let mut parts = vec![([0.5 - r; 3], [0.5 + r; 3])];
                    if r > 0.5 {
                        parts = vec![([0.5 - r, 0.0, 0.5 - r], [0.5 + r, 1.0, 0.5 + r])];
                    }
                    for axis in 0..3 {
                        for side in [-1i64, 1] {
                            let mut to = [xi, yi, zi];
                            to[axis] += side;
                            let Some(other) = branch(to[0], to[1], to[2]) else { continue };
                            let a = r.min(other).min(0.5);
                            let (mut lo, mut hi) = ([0.5 - a; 3], [0.5 + a; 3]);
                            (lo[axis], hi[axis]) = if side < 0 { (0.0, 0.5 - a) } else { (0.5 + a, 1.0) };
                            if r < 0.5 {
                                parts.push((lo, hi));
                            }
                        }
                    }
                    for ([x0, y0, z0], [x1, y1, z1]) in parts {
                        let at = |f: f32| f.clamp(0.0, 1.0);
                        let faces = [
                            ([[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]], tiles[0], 1.0, [x0, z0, x1, z1]),
                            ([[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]], tiles[2], 0.5, [x0, z0, x1, z1]),
                            ([[x1, y1, z1], [x1, y0, z1], [x1, y0, z0], [x1, y1, z0]], tiles[1], 0.6, [z0, 1.0 - y1, z1, 1.0 - y0]),
                            ([[x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]], tiles[1], 0.6, [z0, 1.0 - y1, z1, 1.0 - y0]),
                            ([[x0, y1, z1], [x0, y0, z1], [x1, y0, z1], [x1, y1, z1]], tiles[1], 0.8, [x0, 1.0 - y1, x1, 1.0 - y0]),
                            ([[x1, y1, z0], [x1, y0, z0], [x0, y0, z0], [x0, y1, z0]], tiles[1], 0.8, [x0, 1.0 - y1, x1, 1.0 - y0]),
                        ];
                        for (corners, tile, k, [u0, v0, u1, v1]) in faces {
                            m.quad(corners.map(|c| add(o, c)), tile_uv(tile, cols, rows, [at(u0), at(v0)], [at(u1), at(v1)]), shade(tint, k), false);
                        }
                    }
                    continue;
                }
                match look(xi, yi, zi) {
                    Look::Air => {}
                    Look::Model(_) if under => {}
                    Look::Model(k) => {
                        for f in &models[k] {
                            m.quad(f.corners.map(|c| add(o, c)), f.st.map(|st| tile_at(f.tile, cols, rows, st)), f.color, true);
                        }
                    }
                    Look::Flat { tile, tint } => {
                        let p = |dx: f32, dz: f32| add(o, [dx, 0.03, dz]);
                        m.quad([p(0.0, 0.0), p(0.0, 1.0), p(1.0, 1.0), p(1.0, 0.0)], tile_uv(tile, cols, rows, [0.0, 0.0], [1.0, 1.0]), shade(tint, lit([0.0, 1.0, 0.0])), false);
                    }
                    Look::Box { lo, hi, tiles, tint, cut, whole, axis } => {
                        let full = whole || cut;
                        let (a, b) = (add(o, lo), add(o, hi));
                        // (+y, -y, +x, -x, +z, -z.)
                        let faces: [[i64; 3]; 6] = [[0, 1, 0], [0, -1, 0], [1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1]];
                        for (f, d) in faces.iter().enumerate() {
                            if under && f != 0 {
                                continue;
                            }
                            if full && hides(xi + d[0], yi + d[1], zi + d[2], cut) {
                                continue;
                            }
                            // The game's light on a block's faces.
                            let k = [1.0, 0.5, 0.6, 0.6, 0.8, 0.8][f] * if under { 0.85 } else { 1.0 };
                            let c = shade(tint, k);
                            let (x0, y0, z0, x1, y1, z1) = (a[0], a[1], a[2], b[0], b[1], b[2]);
                            let corners = match f {
                                0 => [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]],
                                1 => [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
                                2 => [[x1, y1, z1], [x1, y0, z1], [x1, y0, z0], [x1, y1, z0]],
                                3 => [[x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]],
                                4 => [[x0, y1, z1], [x0, y0, z1], [x1, y0, z1], [x1, y1, z1]],
                                _ => [[x1, y1, z0], [x1, y0, z0], [x0, y0, z0], [x0, y1, z0]],
                            };
                            // Its ends (top and bottom standing) of the ends' texture.
                            let end = f / 2 == [1, 0, 2][axis as usize];
                            let tile = match f {
                                _ if end && f % 2 == 0 => tiles[0],
                                _ if end => tiles[2],
                                _ => tiles[1],
                            };
                            // (The bark's grain along the log.)
                            let along = !end && match axis {
                                0 => f != 2 && f != 3,
                                2 => f == 2 || f == 3,
                                _ => false,
                            };
                            // (The part of the texture the box covers.)
                            let (u0, u1, v0, v1) = match f {
                                0 | 1 => (lo[0], hi[0], lo[2], hi[2]),
                                2 | 3 => (lo[2], hi[2], 1.0 - hi[1], 1.0 - lo[1]),
                                _ => (lo[0], hi[0], 1.0 - hi[1], 1.0 - lo[1]),
                            };
                            let uv = tile_uv(tile, cols, rows, [u0, v0], [u1, v1]);
                            let uv = if along { [uv[1], uv[2], uv[3], uv[0]] } else { uv };
                            m.quad(corners, uv, c, cut);
                        }
                    }
                }
            }
        }
    }
    let reach = (w.max(l) as f32) * 0.5;
    m.frame(reach + 1.5);
    (m, image)
}

/// A tree's blocks drawn on the processor for a tree sheet: each of its
/// model and textures as [`blocks`] makes them, seen three-quarters from the
/// south-west and a little above, without perspective, `ppb` pixels a block,
/// in the game's light on their faces and the shadows the sun casts through
/// the leaves. Gives the picture and the row of the ground under its foot.
pub fn picture(def: &ObjectDef, cat: Option<&massif_assets::Catalogue>, ppb: f32) -> (image::RgbaImage, f32) {
    let (m, atlas) = build(def, cat);
    let (yaw, pitch) = (35f32.to_radians(), 22f32.to_radians());
    // Toward the eye; across and up the picture.
    let eye = [-yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos()];
    let right = norm(cross([0.0, 1.0, 0.0], eye));
    let up = cross(eye, right);
    // The sun's own axes, a little finer than the picture's.
    let s_right = norm(cross([0.0, 1.0, 0.0], SUN));
    let s_up = cross(SUN, s_right);
    let s_ppb = ppb * 1.5;
    let n = m.pos.len();
    if n == 0 {
        return (image::RgbaImage::new(1, 1), 0.0);
    }
    let screen: Vec<[f32; 3]> = m.pos.iter().map(|p| [dot(*p, right) * ppb, -dot(*p, up) * ppb, dot(*p, eye)]).collect();
    let sun: Vec<[f32; 3]> = m.pos.iter().map(|p| [dot(*p, s_right) * s_ppb, -dot(*p, s_up) * s_ppb, dot(*p, SUN)]).collect();
    let bounds = |v: &[[f32; 3]]| v.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
    let (sb, bb) = (bounds(&sun), bounds(&screen));
    let (aw, ah) = (atlas.size[0], atlas.size[1]);
    let texel = |uv: Pos2| {
        let (x, y) = (((uv.x * aw as f32) as usize).min(aw - 1), ((uv.y * ah as f32) as usize).min(ah - 1));
        atlas.pixels[y * aw + x]
    };
    // Triangles: corners, and whether seen from behind too.
    let tris: Vec<([usize; 3], bool)> = m.quads.iter().flat_map(|(q, both)| [([q[0] as usize, q[1] as usize, q[2] as usize], *both), ([q[0] as usize, q[2] as usize, q[3] as usize], *both)]).collect();
    // Rasterises every triangle into a `w` × `h` grid, nearest first,
    // giving each pixel covered and not cut out its triangle and weights.
    #[allow(clippy::too_many_arguments)]
    fn raster(v: &[[f32; 3]], tris: &[([usize; 3], bool)], cull: bool, w: usize, h: usize, o: [f32; 2], keep: &dyn Fn(usize, [f32; 3]) -> bool, mut put: impl FnMut(usize, usize, f32, usize, [f32; 3])) {
        let mut depth = vec![f32::MIN; w * h];
        for (t, (c, both)) in tris.iter().enumerate() {
            let [a, b, d] = c.map(|i| [v[i][0] - o[0], v[i][1] - o[1], v[i][2]]);
            let area = (b[0] - a[0]) * (d[1] - a[1]) - (b[1] - a[1]) * (d[0] - a[0]);
            if area.abs() < 1e-6 || (cull && !both && area > 0.0) {
                continue;
            }
            let (x0, x1) = (a[0].min(b[0]).min(d[0]).floor().max(0.0) as usize, (a[0].max(b[0]).max(d[0]).ceil() as usize).min(w));
            let (y0, y1) = (a[1].min(b[1]).min(d[1]).floor().max(0.0) as usize, (a[1].max(b[1]).max(d[1]).ceil() as usize).min(h));
            for y in y0..y1 {
                for x in x0..x1 {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let w0 = ((b[0] - px) * (d[1] - py) - (b[1] - py) * (d[0] - px)) / area;
                    let w1 = ((d[0] - px) * (a[1] - py) - (d[1] - py) * (a[0] - px)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                        continue;
                    }
                    let z = w0 * a[2] + w1 * b[2] + w2 * d[2];
                    let i = y * w + x;
                    if z <= depth[i] || !keep(t, [w0, w1, w2]) {
                        continue;
                    }
                    depth[i] = z;
                    put(x, y, z, t, [w0, w1, w2]);
                }
            }
        }
    }
    let uv_at = |t: usize, wt: [f32; 3]| {
        let c = tris[t].0;
        pos2(wt[0] * m.uv[c[0]].x + wt[1] * m.uv[c[1]].x + wt[2] * m.uv[c[2]].x, wt[0] * m.uv[c[0]].y + wt[1] * m.uv[c[1]].y + wt[2] * m.uv[c[2]].y)
    };
    let solid = |t: usize, wt: [f32; 3]| texel(uv_at(t, wt)).a() >= 128;
    // The sun's depths.
    let (sw, sh) = ((sb[2] - sb[0]).ceil() as usize + 2, (sb[3] - sb[1]).ceil() as usize + 2);
    let mut lit_depth = vec![f32::MIN; sw * sh];
    raster(&sun, &tris, false, sw, sh, [sb[0] - 1.0, sb[1] - 1.0], &solid, |x, y, z, _, _| lit_depth[y * sw + x] = z);
    // The picture.
    let (w, h) = ((bb[2] - bb[0]).ceil() as usize + 2, (bb[3] - bb[1]).ceil() as usize + 2);
    let o = [bb[0] - 1.0, bb[1] - 1.0];
    let mut img = image::RgbaImage::new(w as u32, h as u32);
    raster(&screen, &tris, true, w, h, o, &solid, |x, y, _, t, wt| {
        let c = tris[t].0;
        let p = [0, 1, 2].map(|k| wt[0] * m.pos[c[0]][k] + wt[1] * m.pos[c[1]][k] + wt[2] * m.pos[c[2]][k]);
        let tex = texel(uv_at(t, wt));
        let vc = m.color[c[0]];
        // In the sun or in a shadow: what lies nearer the sun along its ray.
        let (sx, sy, sz) = (dot(p, s_right) * s_ppb - sb[0] + 1.0, -dot(p, s_up) * s_ppb - sb[1] + 1.0, dot(p, SUN));
        let mut shade = 0.0;
        for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            let (ix, iy) = ((sx + dx) as usize, (sy + dy) as usize);
            let near = ix < sw && iy < sh && lit_depth[iy * sw + ix] > sz + 0.08;
            shade += if near { 0.0 } else { 0.2 };
        }
        let k = 0.72 + 0.28 * shade;
        let c = [tex.r(), tex.g(), tex.b()].map(|v| v as f32);
        let l = [vc.r(), vc.g(), vc.b()].map(|v| v as f32 / 255.0);
        let px = [0, 1, 2].map(|i| (c[i] * l[i] * k).min(255.0) as u8);
        img.put_pixel(x as u32, y as u32, image::Rgba([px[0], px[1], px[2], 255]));
    });
    // (The middle of the foot's block, on the ground.)
    (img, -dot([0.5, 0.0, 0.5], up) * ppb - o[1])
}

/// The texture of the trees as they grow, loaded once.
fn atlas(ctx: &egui::Context) -> egui::TextureHandle {
    let id = egui::Id::unique("massif tree atlas");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return t;
    }
    let t = ctx.load_texture("tree atlas", tree_atlas::image().clone(), egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// A species' bark and leaves, the leaves as green as in the sun.
fn hues(leaf: Leaf) -> ([u8; 3], [u8; 3]) {
    match leaf {
        Leaf::Oak => ([122, 110, 96], [92, 122, 48]),
        Leaf::Beech => ([178, 174, 162], [104, 146, 54]),
        Leaf::Birch => ([232, 228, 218], [110, 148, 58]),
        Leaf::Pine => ([118, 102, 90], [74, 104, 60]),
        Leaf::Spruce => ([120, 98, 84], [54, 86, 62]),
    }
}

fn mix(a: [u8; 3], b: [f32; 3], t: f32) -> [u8; 3] {
    [0, 1, 2].map(|i| (a[i] as f32 + (b[i] - a[i] as f32) * t.clamp(0.0, 1.0)).round() as u8)
}

/// The tree as it grows before it is laid in blocks (see the module's
/// notes), its leaves `foliage` yellower (below 0) or darker (above), and
/// `snow` on them.
pub fn plant(ctx: &egui::Context, pl: &Plant, foliage: f32, snow: f32) -> Model {
    let mut m = Model { texture: Some(atlas(ctx)), ..Model::default() };
    let foot = pl.limbs.first().and_then(|l| l.first()).map_or([0.0; 3], |j| j.at);
    // (The plant's z is up; its foot at the origin.)
    let at = |p: [f32; 3]| -> V3 { [p[0] - foot[0], p[2], p[1] - foot[1]] };
    let way = |d: [f32; 3]| -> V3 { [d[0], d[2], d[1]] };
    let (bark, green) = hues(pl.leaf);
    let f = foliage.clamp(-1.0, 1.0);
    let green = mix(green, if f < 0.0 { [168.0, 150.0, 58.0] } else { [44.0, 84.0, 40.0] }, f.abs() * 0.6);
    for (i, limb) in pl.limbs.iter().enumerate() {
        let textured = limb.first().is_some_and(|j| j.r > 0.1);
        let mut v = hash(i as u32, 11);
        let mut prev: Option<V3> = None;
        let pts = limb
            .iter()
            .map(|j| {
                let p = at(j.at);
                if let Some(q) = prev {
                    let d = sub(p, q);
                    // (A tile of bark as long as half the way round.)
                    v += dot(d, d).sqrt() / (std::f32::consts::PI * j.r.max(0.04));
                }
                prev = Some(p);
                let t = p[1] / pl.height.max(1.0);
                // A pine's bark orange up high; any foot darker by the ground;
                // a twig greyer.
                let mut c = if pl.leaf == Leaf::Pine && t > 0.4 { mix(bark, [192.0, 116.0, 66.0], (t - 0.4) * 4.0) } else { bark };
                if p[1] < 0.8 {
                    c = mix(c, [60.0, 54.0, 46.0], 0.35 * (1.0 - p[1].max(0.0) / 0.8));
                }
                if !textured {
                    c = mix(c, [84.0, 78.0, 72.0], 0.4);
                }
                if snow > 0.0 && j.r > 0.05 {
                    c = mix(c, [235.0, 238.0, 244.0], snow * 0.35);
                }
                (p, j.r, v, c, j.light)
            })
            .collect();
        m.bands.push(Band { pts, bark: textured.then(|| tree_atlas::bark(pl.leaf)) });
    }
    for c in &pl.cards {
        let (a, along, face) = (at(c.at), way(c.along), way(c.face));
        let half = mul(cross(along, face), c.size * 0.5);
        let top = mul(along, c.size);
        let corners = [sub(a, half), add(a, half), add(add(a, half), top), add(sub(a, half), top)];
        // Lit by its share of the sky, and by the sun on whichever side
        // of it the sun is; yellower in the sun, bluer in the shade.
        let sunny = dot(face, SUN).abs() * c.light;
        let k = ((0.2 + 0.62 * c.light) + 0.5 * sunny) * (1.0 + 0.1 * c.tone);
        let warm = (sunny - 0.25).max(0.0) * 0.35;
        let base = [(green[0] as f32 * (1.0 + warm * 0.7)).min(255.0), (green[1] as f32 * (1.0 + warm * 0.25)).min(255.0), green[2] as f32 * (1.0 - warm * 0.6)];
        let base = [base[0] as u8, base[1] as u8, base[2] as u8];
        let col = shade(snowy(base, face, snow), k);
        let i = [0, 1, 2, 3].map(|j| m.vertex(corners[j], Pos2::ZERO, col));
        for (small, list) in [(false, 0), (true, 1)] {
            let r = tree_atlas::spray(if pl.weeping { Leaf::Birch } else { pl.leaf }, c.variant, small);
            let uv = [pos2(r.min.x, r.max.y), pos2(r.max.x, r.max.y), pos2(r.max.x, r.min.y), pos2(r.min.x, r.min.y)];
            for j in 0..4 {
                if list == 0 {
                    m.uv[i[j] as usize] = uv[j];
                } else {
                    m.uv_small.push(uv[j]);
                }
            }
        }
        m.quads.push((i, true));
    }
    m.card = pl.cards.iter().map(|c| c.size).sum::<f32>() / pl.cards.len().max(1) as f32;
    let reach = m.pos.iter().chain(m.bands.iter().flat_map(|b| b.pts.iter().map(|p| &p.0))).map(|p| p[0].hypot(p[2])).fold(1.0f32, f32::max);
    m.frame(reach * 1.15 + 1.0);
    m.shadow = Some(shadow(ctx, &m, pl));
    m.scene = Some(crate::tree_gpu::Scene::of(pl, bark, green, snow, m.ground * 1.6));
    m
}

/// The shadow `m` casts on the ground under the sun, over the ground's
/// square: each card's and each branch's, soft the higher up, and the
/// ground darker at the trunk's foot.
fn shadow(ctx: &egui::Context, m: &Model, pl: &Plant) -> egui::TextureHandle {
    const N: usize = 160;
    let g = m.ground;
    let texel = 2.0 * g / N as f32;
    let mut acc = vec![0.0f32; N * N];
    let mut splat = |p: V3, size: f32, weight: f32| {
        let q = sub(p, mul(SUN, p[1].max(0.0) / SUN[1]));
        let sigma = (size * 0.45 + p[1] * 0.025).max(texel * 0.7) / texel;
        let (cx, cy) = ((q[0] + g) / texel, (q[2] + g) / texel);
        let reach = (sigma * 2.5).ceil() as i32;
        let w = weight / (sigma * sigma * std::f32::consts::TAU) / (texel * texel);
        for y in (cy as i32 - reach).max(0)..(cy as i32 + reach + 1).min(N as i32) {
            for x in (cx as i32 - reach).max(0)..(cx as i32 + reach + 1).min(N as i32) {
                let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                acc[y as usize * N + x as usize] += w * (-(dx * dx + dy * dy) / (2.0 * sigma * sigma)).exp();
            }
        }
    };
    for (q, _) in &m.quads {
        let c = mul(q.iter().fold([0.0; 3], |s, &i| add(s, m.pos[i as usize])), 0.25);
        splat(c, m.card, m.card * m.card * 0.5);
    }
    for b in &m.bands {
        for w in b.pts.windows(2) {
            let (p, r) = (w[0].0, w[0].1);
            if r > 0.03 {
                let len = dot(sub(w[1].0, p), sub(w[1].0, p)).sqrt();
                splat(p, r, 2.0 * r * len);
            }
        }
    }
    let r0 = pl.limbs.first().and_then(|l| l.first()).map_or(0.5, |j| j.r);
    let mut img = egui::ColorImage::new([N, N], vec![Color32::TRANSPARENT; N * N]);
    for y in 0..N {
        for x in 0..N {
            let (wx, wz) = ((x as f32 + 0.5) * texel - g, (y as f32 + 0.5) * texel - g);
            let d = wx.hypot(wz);
            let edge = ((g - d) / (g * 0.2)).clamp(0.0, 1.0);
            let foot = 0.35 * (-(d / (r0 * 2.2)).powi(2)).exp();
            let a = (0.62 * (1.0 - (-0.5 * acc[y * N + x]).exp()) + foot).min(0.8) * edge;
            img.pixels[y * N + x] = Color32::from_black_alpha((a * 255.0) as u8);
        }
    }
    ctx.load_texture("tree shadow", img, egui::TextureOptions::LINEAR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_shows_its_faces_turned_to_the_eye() {
        let def = ObjectDef::new("t", [1, 2, 1], vec!["minecraft:air".into(), "minecraft:oak_log[axis=y]".into()], vec![1, 1]);
        let m = blocks(&egui::Context::default(), &def, None);
        // Two logs on one another: ten faces, not the two between them.
        assert_eq!(m.quads.len(), 10);
        // Seen from the south, level: the two south faces.
        let mesh = m.mesh(&|p| p, &|p| pos2(p[0], -p[1]), f32::MAX, 20.0);
        assert_eq!(mesh.indices.len(), 2 * 6, "the faces turned away are left out");
    }

    /// How long a frame of a grand tree takes (MASSIF_PERF=1, release).
    #[test]
    fn a_frame_of_a_grand_tree_is_quick() {
        if std::env::var_os("MASSIF_PERF").is_none() {
            return;
        }
        use massif_core::treegen::{Engine, TreePreset, TreeScale};
        let p = massif_core::treegen::TreeParams { engine: Engine::Growth, ..TreePreset::Oak.params_at(TreeScale::Grand) };
        let rect = Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(900.0, 900.0));
        let ctx = egui::Context::default();
        let t = std::time::Instant::now();
        let models = [blocks(&ctx, &massif_core::treegen::grow(&p, "t"), None), plant(&ctx, &massif_core::treegen::plant(&p), 0.0, 0.0)];
        eprintln!("built in {:?}", t.elapsed());
        for (name, m) in ["blocks", "plant"].iter().zip(&models) {
            let mut best = std::time::Duration::MAX;
            for k in 0..20 {
                let view = View { yaw: k as f32 * 0.3, ..View::default() };
                let t = std::time::Instant::now();
                let (sy, cy) = view.yaw.sin_cos();
                let (sp, cp) = view.pitch.sin_cos();
                let turn = |p: V3| -> V3 {
                    let (xr, zr) = (p[0] * cy + p[2] * sy, -p[0] * sy + p[2] * cy);
                    [xr, p[1] * cp - zr * sp, zr * cp + p[1] * sp]
                };
                let mesh = m.mesh(&turn, &|v| pos2(rect.center().x + v[0] * 20.0, rect.center().y - v[1] * 20.0), f32::MAX, 20.0);
                best = best.min(t.elapsed());
                assert!(!mesh.indices.is_empty());
            }
            eprintln!("{name}: {} quads and {} bands, a frame in {best:?} at best", m.quads.len(), m.bands.len());
        }
    }

    /// Pictures of trees as they grow (MASSIF_TREE_RENDERS=<dir>, and
    /// MASSIF_TREE_SPECIES=oak,beech,…): a grand and a game-sized tree of
    /// the Growth engine each, seen as the window first shows it, turned
    /// low against the sun, and close.
    #[test]
    fn renders_of_trees_as_they_grow() {
        let Some(dir) = std::env::var_os("MASSIF_TREE_RENDERS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        use massif_core::treegen::{Engine, TreeParams, TreePreset, TreeScale};
        let species = std::env::var("MASSIF_TREE_SPECIES").unwrap_or_else(|_| "oak".into());
        let seed: u64 = std::env::var("MASSIF_TREE_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
        for name in species.split(',') {
            let preset = match name {
                "beech" => TreePreset::Beech,
                "pine" => TreePreset::Pine,
                "spruce" => TreePreset::Spruce,
                "birch" => TreePreset::Birch,
                "willow" => TreePreset::Willow,
                _ => TreePreset::Oak,
            };
            for scale in [TreeScale::Grand, TreeScale::Game] {
                let p = TreeParams { engine: Engine::Growth, seed, ..preset.params_at(scale) };
                let t = std::time::Instant::now();
                let pl = massif_core::treegen::plant(&p);
                eprintln!("{name} {scale:?}: {} limbs, {} cards in {:?}", pl.limbs.len(), pl.cards.len(), t.elapsed());
                let model = std::cell::OnceCell::new();
                let views = [View::default(), View { yaw: 2.6, pitch: 0.18, ..View::default() }, View { zoom: 2.6, pitch: 0.3, ..View::default() }];
                let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1500.0, 560.0)).with_pixels_per_point(2.0).wgpu().build_ui(move |ui| {
                    let m = model.get_or_init(|| {
                        let mut m = plant(ui.ctx(), &pl, 0.0, 0.0);
                        m.lay_floor(ui.ctx(), None, "minecraft:grass_block");
                        m
                    });
                    let full = ui.max_rect();
                    ui.painter().rect_filled(full, 0.0, crate::theme::Palette::of(ui).canvas);
                    for (k, v) in views.iter().enumerate() {
                        let r = Rect::from_min_size(pos2(full.min.x + k as f32 * 500.0, full.min.y), egui::vec2(500.0, full.height()));
                        m.paint(&ui.painter().with_clip_rect(r), r.shrink(8.0), *v, true);
                    }
                });
                h.run();
                h.render().expect("rendered").save(dir.join(format!("{name}-{scale:?}-{seed}.png").to_lowercase())).unwrap();
            }
        }
    }

    /// Pictures of trees as they grow drawn on the graphics card
    /// (MASSIF_TREE_RENDERS=<dir>, MASSIF_TREE_SPECIES=oak,pine,willow,…,
    /// MASSIF_SNAPSHOT_PPP): a grand and a game-sized tree each, seen as
    /// the window first shows it, turned low against the sun, and close;
    /// and as `paint` draws it, to compare.
    #[test]
    fn renders_of_trees_on_the_graphics_card() {
        let Some(dir) = std::env::var_os("MASSIF_TREE_RENDERS").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        use massif_core::treegen::{Engine, TreeParams, TreePreset, TreeScale};
        let ppp: f32 = std::env::var("MASSIF_SNAPSHOT_PPP").ok().and_then(|s| s.parse().ok()).unwrap_or(2.0);
        let species = std::env::var("MASSIF_TREE_SPECIES").unwrap_or_else(|_| "oak,pine,willow".into());
        struct Shots {
            pl: Plant,
            models: Vec<Model>,
            gpu: bool,
            sway: bool,
        }
        impl eframe::App for Shots {
            fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
                crate::tree_gpu::keep(ui.ctx(), frame);
                // (One each: a model keeps one picture of it.)
                while self.models.len() < 4 {
                    let mut m = plant(ui.ctx(), &self.pl, 0.0, 0.0);
                    m.lay_floor(ui.ctx(), None, "minecraft:grass_block");
                    self.models.push(m);
                }
                let full = ui.max_rect();
                ui.painter().rect_filled(full, 0.0, crate::theme::Palette::of(ui).canvas);
                // As the window first shows it, low against the sun, close
                // on the crown, close on the foot.
                let views = [View::default(), View { yaw: 2.6, pitch: 0.18, ..View::default() }, View { zoom: 2.6, pitch: 0.3, ..View::default() }, View { zoom: 3.2, pitch: 0.2, yaw: 1.2, pan: [0.0, -0.75] }];
                for (k, (v, m)) in views.iter().zip(&self.models).enumerate() {
                    let r = Rect::from_min_size(pos2(full.min.x + k as f32 * 500.0, full.min.y), egui::vec2(500.0, full.height())).shrink(4.0);
                    if !self.gpu || !m.paint_gpu(ui, r, *v, 8.0, self.sway) {
                        m.paint(&ui.painter().with_clip_rect(r), r.shrink(6.0), *v, true);
                    }
                }
            }
        }
        for name in species.split(',') {
            let preset = match name {
                "beech" => TreePreset::Beech,
                "pine" => TreePreset::Pine,
                "spruce" => TreePreset::Spruce,
                "birch" => TreePreset::Birch,
                "willow" => TreePreset::Willow,
                _ => TreePreset::Oak,
            };
            for scale in [TreeScale::Grand, TreeScale::Game] {
                let p = TreeParams { engine: Engine::Growth, ..preset.params_at(scale) };
                for gpu in [false, true] {
                    let pl = massif_core::treegen::plant(&p);
                    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(2000.0, 560.0)).with_pixels_per_point(ppp).with_accessibility_check(false).wgpu().build_eframe(move |cc| {
                        crate::theme::install(&cc.egui_ctx);
                        Shots { pl, models: Vec::new(), gpu, sway: false }
                    });
                    h.run_steps(3);
                    let t = std::time::Instant::now();
                    h.run_steps(1);
                    eprintln!("{name} {scale:?} gpu={gpu}: a frame in {:?}", t.elapsed());
                    h.render().expect("rendered").save(dir.join(format!("{name}-{scale:?}-{}.png", if gpu { "gpu" } else { "cpu" }).to_lowercase())).unwrap();
                    // (MASSIF_PERF: twenty frames still, then swaying, the four
                    // views drawn again at each, the graphics card's work
                    // waited for; motion not reduced, as the harness has it.)
                    if gpu && std::env::var_os("MASSIF_PERF").is_some() {
                        h.ctx.all_styles_mut(|s| s.animation_time = 1.0 / 12.0);
                        let mut frames = |sway: bool| {
                            h.state_mut().sway = sway;
                            h.run_steps(2);
                            h.render().expect("rendered");
                            let t = std::time::Instant::now();
                            h.run_steps(20);
                            h.render().expect("rendered");
                            t.elapsed() / 20
                        };
                        let (still, swaying) = (frames(false), frames(true));
                        eprintln!("{name} {scale:?}: four views a frame in {still:?} still, {swaying:?} swaying");
                    }
                }
            }
        }
    }

    /// Pictures of the window's trees in blocks (MASSIF_TREE_RENDERS=<dir>,
    /// with Minecraft, and MASSIF_CONQUEST_JAR for the mod's): an oak and
    /// a Scots pine of Conquest Reforged as the boards compare with
    /// hand-built ones, an oak of the game's blocks and the oak as it
    /// grows, each as the window first shows it, from below, and close.
    #[test]
    fn renders_of_grown_trees_in_blocks() {
        let Some(dir) = std::env::var_os("MASSIF_TREE_RENDERS").map(std::path::PathBuf::from) else { return };
        let Some((vanilla, modded)) = crate::gradient_ui::shots::catalogues() else {
            eprintln!("needs Minecraft: skipping");
            return;
        };
        std::fs::create_dir_all(&dir).unwrap();
        use massif_core::treegen::{Engine, TreeParams, TreePreset, TreeScale};
        let set = crate::grow_trees::conquest_set();
        let conquest = |preset: TreePreset, wood: &str, leaves: &str, height: f32, seed: u64| TreeParams { engine: Engine::Growth, block_set: Some(Box::new(set.clone())), height, seed, wood: wood.into(), leaves: leaves.into(), ..preset.params_at(TreeScale::Grand) };
        let vanilla = std::sync::Arc::new(vanilla);
        let modded = modded.map(std::sync::Arc::new);
        let mut trees: Vec<(&str, TreeParams, Option<std::sync::Arc<massif_assets::Catalogue>>, bool)> = vec![("minecraft-oak", TreePreset::Oak.params_at(TreeScale::Game), Some(vanilla.clone()), false), ("minecraft-oak-growth", TreeParams { engine: Engine::Growth, ..TreePreset::Oak.params_at(TreeScale::Grand) }, Some(vanilla.clone()), false), ("procedural-oak", TreeParams { engine: Engine::Growth, ..TreePreset::Oak.params_at(TreeScale::Grand) }, None, true)];
        // (The oak and pine of the boards, in the game's blocks.)
        for (name, preset) in [("vanilla-oak", TreePreset::Oak), ("vanilla-pine", TreePreset::Pine)] {
            trees.push((name, TreeParams { engine: Engine::Growth, height: 17.0, seed: 1, ..preset.params_at(TreeScale::Grand) }, Some(vanilla.clone()), false));
        }
        if let Some(m) = &modded {
            trees.push(("conquest-oak", conquest(TreePreset::Oak, "oak", "oak", 17.0, 1), Some(m.clone()), false));
            trees.push(("conquest-pine", conquest(TreePreset::Pine, "orange_pine", "conquest:pine_needles", 17.0, 1), Some(m.clone()), false));
        }
        for (name, p, cat, grows) in trees {
            let (p2, cat2) = (p.clone(), cat.clone());
            let views = [View::default(), View { pitch: -0.45, yaw: 2.2, ..View::default() }, View { zoom: 3.0, pitch: 0.15, pan: [0.0, -0.2], ..View::default() }];
            let model = std::cell::OnceCell::new();
            let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1500.0, 560.0)).with_pixels_per_point(2.0).wgpu().build_ui(move |ui| {
                let m = model.get_or_init(|| grown(ui.ctx(), &p, cat.as_deref(), grows));
                let full = ui.max_rect();
                ui.painter().rect_filled(full, 0.0, crate::theme::Palette::of(ui).canvas);
                for (k, v) in views.iter().enumerate() {
                    let r = Rect::from_min_size(pos2(full.min.x + k as f32 * 500.0, full.min.y), egui::vec2(500.0, full.height()));
                    m.paint(&ui.painter().with_clip_rect(r), r.shrink(8.0), *v, true);
                }
            });
            h.run();
            h.render().expect("rendered").save(dir.join(format!("{name}.png"))).unwrap();
            // And from in front, a little below its middle, and from below,
            // as the boards' renders of the World 3D view see it, in each
            // theme.
            // (The 3D view's yaw turns the other way.)
            for (view, yaw, pitch) in [("front", 0.0, -0.06), ("below", -2.2, -0.28), ("default", 0.6, 0.3)] {
                for (theme, dark, high) in [("dark", true, false), ("light", false, false), ("high", true, true)] {
                    let model = std::cell::OnceCell::new();
                    let (p, cat) = (p2.clone(), cat2.clone());
                    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(400.0, 500.0)).with_pixels_per_point(2.0).wgpu().build_ui(move |ui| {
                        let m = model.get_or_init(|| {
                            crate::theme::install(ui.ctx());
                            crate::theme::set_access(ui.ctx(), high, false);
                            ui.ctx().set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
                            grown(ui.ctx(), &p, cat.as_deref(), grows)
                        });
                        let r = ui.max_rect();
                        ui.painter().rect_filled(r, 0.0, crate::theme::Palette::of(ui).canvas);
                        m.paint(ui.painter(), r.shrink(8.0), View { yaw, pitch, ..View::default() }, true);
                    });
                    h.run();
                    h.render().expect("rendered").save(dir.join(format!("{name}-{view}-{theme}.png"))).unwrap();
                }
            }
        }
    }

    /// The tree of `p` as the dialog shows it, on its ground: grown, or in
    /// blocks of `cat`.
    fn grown(ctx: &egui::Context, p: &massif_core::treegen::TreeParams, cat: Option<&massif_assets::Catalogue>, grows: bool) -> Model {
        let mut m = if grows { plant(ctx, &massif_core::treegen::plant(p), 0.0, 0.0) } else { blocks(ctx, &massif_core::treegen::grow(p, "t"), cat) };
        m.lay_floor(ctx, cat, ground_for(&p.leaves));
        m
    }

    #[test]
    fn a_plant_is_bands_and_cards() {
        let p = massif_core::treegen::TreePreset::Oak.params();
        let m = plant(&egui::Context::default(), &massif_core::treegen::plant(&p), 0.0, 0.0);
        assert!(m.quads.len() > 100 && m.bands.len() > 50 && m.uv_small.len() == m.uv.len() && m.shadow.is_some());
        assert!(m.radius > 2.0 && m.centre[1] > 1.0 && m.half_height > 2.0, "framed on what stands up: {:?} {} {}", m.centre, m.radius, m.half_height);
        // Seen whole, its bands and cards all in one mesh.
        let mesh = m.mesh(&|p| p, &|p| pos2(p[0], -p[1]), f32::MAX, 20.0);
        assert!(mesh.indices.len() > m.quads.len() * 6);
    }
}
