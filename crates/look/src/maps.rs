//! The other four arenas: Freight Yard, Plaza, Underpass and Rooftops. Each is built from boxes (cover, walls,
//! detail) and Cyberpunk Game Kit props, inside a city from apex-garage for the skyline, and each is mirrored
//! through its middle so both ends play the same.

use crate::map::{aabb_of, Map, Prop};
use afterglow_game::combat::Arena;
use afterglow_game::{Aabb, World};
use apex_render::{city, DrawItem, MeshId, StreetLamp};
use glam::{Mat4, Quat, Vec3};
use std::f32::consts::{FRAC_PI_2, PI};

const CONCRETE: [f32; 3] = [0.55, 0.53, 0.5];
const STRIPE: [f32; 3] = [0.85, 0.55, 0.12];
const STEEL: [f32; 3] = [0.22, 0.23, 0.27];
const CYAN: [f32; 3] = [0.25, 0.9, 1.0];
const MAGENTA: [f32; 3] = [1.0, 0.3, 0.7];
const AMBER: [f32; 3] = [1.0, 0.6, 0.2];

/// Builds one map: what is drawn, what is solid, and the mirror that makes both halves.
struct Builder {
    boxes: MeshId,
    items: Vec<DrawItem>,
    solids: Vec<Aabb>,
    lamps: Vec<StreetLamp>,
    props: Vec<Prop>,
    /// The middle of the map: the mirror turns a point half a turn about it.
    mid: Vec3,
}

impl Builder {
    fn new(boxes: MeshId, mid: Vec3) -> Self {
        Self { boxes, items: vec![], solids: vec![], lamps: vec![], props: vec![], mid }
    }

    fn mirror(&self, p: Vec3) -> Vec3 {
        Vec3::new(2.0 * self.mid.x - p.x, 2.0 * self.mid.y - p.y, p.z)
    }

    fn item(&self, at: Vec3, size: Vec3, yaw: f32, color: [f32; 4]) -> DrawItem {
        DrawItem { mesh: self.boxes, model: Mat4::from_scale_rotation_translation(size, Quat::from_rotation_z(yaw), at), color }
    }

    /// A lit box that players and bullets hit.
    fn solid(&mut self, at: Vec3, size: Vec3, yaw: f32, c: [f32; 3]) {
        let d = self.item(at, size, yaw, [c[0], c[1], c[2], 1.0]);
        self.solids.push(aabb_of(&d.model));
        self.items.push(d);
    }

    /// Drawn only.
    fn deco(&mut self, at: Vec3, size: Vec3, yaw: f32, c: [f32; 3]) {
        let d = self.item(at, size, yaw, [c[0], c[1], c[2], 1.0]);
        self.items.push(d);
    }

    /// A neon strip or sign (glows, not solid).
    fn glow(&mut self, at: Vec3, size: Vec3, yaw: f32, c: [f32; 3]) {
        let d = self.item(at, size, yaw, [c[0], c[1], c[2], 0.0]);
        self.items.push(d);
    }

    /// The same solid in both halves.
    fn solid2(&mut self, at: Vec3, size: Vec3, yaw: f32, c: [f32; 3]) {
        self.solid(at, size, yaw, c);
        self.solid(self.mirror(at), size, yaw + PI, c);
    }

    fn deco2(&mut self, at: Vec3, size: Vec3, yaw: f32, c: [f32; 3]) {
        self.deco(at, size, yaw, c);
        self.deco(self.mirror(at), size, yaw + PI, c);
    }

    fn glow2(&mut self, at: Vec3, size: Vec3, yaw: f32, c: [f32; 3]) {
        self.glow(at, size, yaw, c);
        self.glow(self.mirror(at), size, yaw + PI, c);
    }

    fn prop2(&mut self, kind: &'static str, at: Vec3, yaw: f32) {
        self.props.push(Prop { kind, at, yaw, scale: 1.0 });
        self.props.push(Prop { kind, at: self.mirror(at), yaw: yaw + PI, scale: 1.0 });
    }

    fn lamp(&mut self, at: Vec3, color: [f32; 3], reach: f32) {
        self.lamps.push(StreetLamp { foot: Vec3::new(at.x, at.y, 0.0), head: at, color, reach });
    }

    fn lamp2(&mut self, at: Vec3, color: [f32; 3], reach: f32) {
        self.lamp(at, color, reach);
        self.lamp(self.mirror(at), color, reach);
    }

    /// Jersey barrier with its stripe, in both halves.
    fn barrier2(&mut self, at: Vec3, yaw: f32) {
        let at = Vec3::new(at.x, at.y, 0.45);
        self.solid2(at, Vec3::new(2.4, 0.6, 0.9), yaw, CONCRETE);
        self.deco2(at + Vec3::Z * 0.2, Vec3::new(2.42, 0.62, 0.12), yaw, STRIPE);
    }

    /// Ground slab whose top is at z = 0.
    fn ground(&mut self, min: Vec3, max: Vec3, c: [f32; 3]) {
        let size = Vec3::new(max.x - min.x, max.y - min.y, 0.1);
        let at = Vec3::new((min.x + max.x) * 0.5, (min.y + max.y) * 0.5, -0.05);
        self.deco(at, size, 0.0, c);
    }

    /// Invisible walls round the arena, and a low visible wall along them.
    fn fence(&mut self, min: Vec3, max: Vec3, c: [f32; 3], height: f32) {
        let t = 0.4;
        for (a, b) in [
            (Vec3::new(min.x - t, min.y - t, 0.0), Vec3::new(max.x + t, min.y, 30.0)),
            (Vec3::new(min.x - t, max.y, 0.0), Vec3::new(max.x + t, max.y + t, 30.0)),
            (Vec3::new(min.x - t, min.y, 0.0), Vec3::new(min.x, max.y, 30.0)),
            (Vec3::new(max.x, min.y, 0.0), Vec3::new(max.x + t, max.y, 30.0)),
        ] {
            self.solids.push(Aabb::new(a, b));
            if height > 0.0 {
                let size = Vec3::new(b.x - a.x, b.y - a.y, height);
                self.deco((a + b) * 0.5 * Vec3::new(1.0, 1.0, 0.0) + Vec3::Z * height * 0.5, size, 0.0, c);
            }
        }
    }

    /// The skyline: an apex-garage city along a road through the map, `half` m from the middle to its kerbs,
    /// with its ground at `z`.
    fn city(&mut self, y: f32, z: f32, half: f64, seed: u64) {
        let pts: Vec<[f64; 5]> = (0..160).map(|i| [-120.0 + i as f64 * 2.0, y as f64, z as f64, 1.0, 0.0]).collect();
        let c = city::build(&pts, 2.0, half, seed, self.boxes);
        self.items.extend(c.items);
        self.lamps.extend(c.lamps);
    }

    fn finish(self, spawns: [Vec<(Vec3, f32)>; 2], arena: Arena) -> Map {
        Map { items: self.items, lamps: self.lamps, props: self.props, world: World { boxes: self.solids }, spawns, arena, sites: None }
    }
}

/// Five spawn points across `ys` at `x`, facing `yaw`.
fn line(x: f32, ys: [f32; 5], yaw: f32) -> Vec<(Vec3, f32)> {
    ys.iter().map(|&y| (Vec3::new(x, y, 0.0), yaw)).collect()
}

fn arena(min: Vec3, max: Vec3, inset: f32) -> Arena {
    Arena { min: min + Vec3::new(inset, inset, 0.0), max: max - Vec3::new(inset, inset, 0.0) }
}

/// A shipping container, 6 m by 2.4 m by 2.6 m, with ribs and a door end.
fn container(b: &mut Builder, at: Vec3, yaw: f32, c: [f32; 3], both: bool) {
    let size = Vec3::new(6.06, 2.44, 2.6);
    let centre = at + Vec3::Z * 1.3;
    let dark = [c[0] * 0.6, c[1] * 0.6, c[2] * 0.6];
    let along = Vec3::new(yaw.cos(), yaw.sin(), 0.0);
    let put = |b: &mut Builder, p: Vec3, yaw: f32| {
        b.solid(p, size, yaw, c);
        let along = Vec3::new(yaw.cos(), yaw.sin(), 0.0);
        for k in -2..=2 {
            b.deco(p + along * (k as f32 * 1.2), Vec3::new(0.08, 2.48, 2.5), yaw, dark);
        }
        b.deco(p + along * 3.04, Vec3::new(0.04, 2.3, 2.45), yaw, dark);
    };
    put(b, centre, yaw);
    if both {
        let m = b.mirror(centre);
        put(b, m, yaw + PI);
    }
    let _ = along;
}

/// Freight Yard: a container maze between warehouses, with a gantry crane over the middle.
pub fn freight_yard(boxes: MeshId) -> Map {
    let (min, max) = (Vec3::new(0.0, -24.0, 0.0), Vec3::new(72.0, 24.0, 0.0));
    let mut b = Builder::new(boxes, Vec3::new(36.0, 0.0, 0.0));
    b.city(0.0, 0.0, 30.0, 11);
    b.ground(Vec3::new(-60.0, -30.0, 0.0), Vec3::new(140.0, 30.0, 0.0), [0.2, 0.19, 0.2]);
    // Painted bay lines.
    for i in 0..12 {
        let x = 3.0 + i as f32 * 6.0;
        b.deco(Vec3::new(x, -20.0, 0.005), Vec3::new(0.15, 6.0, 0.02), 0.0, [0.75, 0.65, 0.3]);
        b.deco(Vec3::new(x, 20.0, 0.005), Vec3::new(0.15, 6.0, 0.02), 0.0, [0.75, 0.65, 0.3]);
    }
    b.fence(min, max, [0.3, 0.3, 0.33], 2.2);
    let rust = [0.62, 0.27, 0.16];
    let blue = [0.16, 0.32, 0.55];
    let green = [0.2, 0.45, 0.3];
    let yellow = [0.8, 0.6, 0.15];
    // (where, yaw, colour, stacked)
    let half = [
        (Vec3::new(12.0, -15.0, 0.0), 0.0, rust, true),
        (Vec3::new(10.0, 8.0, 0.0), FRAC_PI_2, blue, false),
        (Vec3::new(18.0, -3.0, 0.0), 0.0, green, false),
        (Vec3::new(22.0, 13.0, 0.0), 0.0, yellow, true),
        (Vec3::new(27.0, -11.0, 0.0), FRAC_PI_2, blue, false),
        (Vec3::new(30.0, 4.5, 0.0), 0.3, rust, false),
        (Vec3::new(6.0, 18.0, 0.0), 0.0, green, false),
    ];
    for (at, yaw, c, stacked) in half {
        container(&mut b, at, yaw, c, true);
        if stacked {
            container(&mut b, at + Vec3::new(0.3, 0.0, 2.6), yaw, [c[0] * 0.8, c[1] * 0.8, c[2] * 0.8], true);
        }
    }
    // Middle: one container across the centre and the crane above it.
    container(&mut b, Vec3::new(36.0, 0.0, 0.0), FRAC_PI_2, rust, false);
    for y in [-13.0f32, 13.0] {
        b.solid(Vec3::new(36.0, y, 6.0), Vec3::new(1.0, 1.0, 12.0), 0.0, yellow);
        b.glow(Vec3::new(36.0, y, 11.5), Vec3::new(1.05, 1.05, 0.15), 0.0, AMBER);
    }
    b.deco(Vec3::new(36.0, 0.0, 12.4), Vec3::new(1.6, 28.0, 1.2), 0.0, yellow);
    b.deco(Vec3::new(36.0, 3.0, 9.0), Vec3::new(0.08, 0.08, 6.0), 0.0, STEEL);
    container(&mut b, Vec3::new(36.0, 3.0, 4.6), 0.0, blue, false);
    // Crates and props.
    for (at, s) in [(Vec3::new(17.0, 7.0, 0.6), 1.2), (Vec3::new(17.8, 7.9, 0.5), 1.0), (Vec3::new(4.0, -8.0, 0.6), 1.2)] {
        b.solid2(at, Vec3::splat(s), 0.3, [0.45, 0.32, 0.18]);
    }
    b.barrier2(Vec3::new(24.0, -20.0, 0.0), 0.0);
    b.barrier2(Vec3::new(14.0, 1.0, 0.0), FRAC_PI_2);
    b.prop2("Lootbox", Vec3::new(31.0, -3.0, 0.0), 0.5);
    b.prop2("AC_Stacked", Vec3::new(3.0, -21.5, 0.0), 0.0);
    // Floodlights.
    for at in [Vec3::new(1.0, -23.0, 8.0), Vec3::new(1.0, 23.0, 8.0), Vec3::new(36.0, -23.0, 8.0)] {
        b.solid2(Vec3::new(at.x, at.y, 4.0), Vec3::new(0.3, 0.3, 8.0), 0.0, STEEL);
        b.glow2(at + Vec3::Z * 0.2, Vec3::new(1.0, 0.4, 0.3), 0.0, [1.0, 0.85, 0.6]);
        b.lamp2(at, [1.0, 0.8, 0.55], 26.0);
    }
    b.glow2(Vec3::new(0.2, 0.0, 3.2), Vec3::new(0.1, 8.0, 0.25), 0.0, CYAN);
    let spawns = [line(2.5, [-16.0, -8.0, 0.0, 8.0, 16.0], 0.0), line(69.5, [16.0, 8.0, 0.0, -8.0, -16.0], PI)];
    b.finish(spawns, arena(min, max, 1.5))
}

/// Plaza: a square with a fountain in the middle, kiosks, planters and trees, ringed by towers.
pub fn plaza(boxes: MeshId) -> Map {
    let (min, max) = (Vec3::new(0.0, -26.0, 0.0), Vec3::new(60.0, 26.0, 0.0));
    let mut b = Builder::new(boxes, Vec3::new(30.0, 0.0, 0.0));
    b.city(0.0, 0.0, 32.0, 23);
    b.ground(Vec3::new(-60.0, -32.0, 0.0), Vec3::new(140.0, 32.0, 0.0), [0.42, 0.4, 0.39]);
    // Paving pattern.
    for i in 0..10 {
        let x = 3.0 + i as f32 * 6.0;
        b.deco(Vec3::new(x, 0.0, 0.004), Vec3::new(0.2, 52.0, 0.01), 0.0, [0.5, 0.47, 0.44]);
    }
    for j in 0..9 {
        let y = -24.0 + j as f32 * 6.0;
        b.deco(Vec3::new(30.0, y, 0.004), Vec3::new(60.0, 0.2, 0.01), 0.0, [0.5, 0.47, 0.44]);
    }
    b.fence(min, max, [0.3, 0.29, 0.3], 0.9);
    // The fountain: a ring of low walls, a pool and a lit column.
    let c = b.mid;
    for k in 0..10 {
        let a = k as f32 * PI / 5.0;
        let p = c + Vec3::new(a.cos(), a.sin(), 0.0) * 5.2 + Vec3::Z * 0.4;
        b.solid(p, Vec3::new(0.6, 3.3, 0.8), a, CONCRETE);
    }
    b.glow(c + Vec3::Z * 0.25, Vec3::new(8.6, 8.6, 0.05), 0.0, [0.15, 0.45, 0.6]);
    b.solid(c + Vec3::Z * 1.6, Vec3::new(1.2, 1.2, 3.2), 0.0, CONCRETE);
    b.glow(c + Vec3::Z * 3.3, Vec3::new(1.3, 1.3, 0.2), 0.0, CYAN);
    b.lamp(c + Vec3::Z * 3.5, CYAN, 14.0);
    // Kiosks with neon signs.
    for (at, yaw, sign) in [(Vec3::new(15.0, -12.0, 0.0), 0.2, MAGENTA), (Vec3::new(14.0, 13.0, 0.0), -0.3, CYAN), (Vec3::new(24.0, -20.0, 0.0), 0.0, AMBER)] {
        b.solid2(at + Vec3::Z * 1.3, Vec3::new(3.2, 2.4, 2.6), yaw, [0.3, 0.3, 0.34]);
        b.deco2(at + Vec3::Z * 2.75, Vec3::new(3.6, 2.8, 0.2), yaw, [0.2, 0.2, 0.24]);
        b.glow2(at + Vec3::Z * 2.0, Vec3::new(3.25, 2.45, 0.35), yaw, sign);
        b.lamp2(at + Vec3::Z * 2.4, sign, 8.0);
    }
    // Planters with trees.
    for at in [Vec3::new(22.0, 2.0, 0.0), Vec3::new(9.0, -3.0, 0.0), Vec3::new(7.0, 19.0, 0.0), Vec3::new(20.0, 22.0, 0.0)] {
        b.solid2(at + Vec3::Z * 0.45, Vec3::new(2.2, 2.2, 0.9), 0.0, [0.4, 0.38, 0.36]);
        b.solid2(at + Vec3::Z * 2.2, Vec3::new(0.35, 0.35, 3.0), 0.0, [0.3, 0.2, 0.12]);
        b.deco2(at + Vec3::Z * 4.0, Vec3::new(2.6, 2.6, 1.6), 0.4, [0.25, 0.42, 0.22]);
        b.deco2(at + Vec3::Z * 4.9, Vec3::new(1.7, 1.7, 1.0), 0.9, [0.32, 0.5, 0.25]);
    }
    // Low stages to climb, benches.
    b.solid2(Vec3::new(30.0, 19.0, 0.2), Vec3::new(10.0, 5.0, 0.4), 0.0, [0.34, 0.33, 0.36]);
    b.glow2(Vec3::new(30.0, 16.45, 0.38), Vec3::new(10.0, 0.08, 0.06), 0.0, MAGENTA);
    b.solid2(Vec3::new(30.0, 21.0, 1.2), Vec3::new(6.0, 0.4, 1.6), 0.0, [0.24, 0.24, 0.28]);
    for at in [Vec3::new(12.0, 4.0, 0.25), Vec3::new(4.0, -14.0, 0.25)] {
        b.solid2(at, Vec3::new(2.2, 0.6, 0.5), FRAC_PI_2, [0.45, 0.32, 0.2]);
    }
    b.barrier2(Vec3::new(5.0, 8.0, 0.0), 0.0);
    b.prop2("AC", Vec3::new(2.5, 24.0, 0.0), 0.0);
    b.prop2("Lootbox", Vec3::new(18.0, -6.0, 0.0), 1.0);
    for at in [Vec3::new(1.0, -25.0, 6.0), Vec3::new(1.0, 25.0, 6.0), Vec3::new(30.0, -25.0, 6.0)] {
        b.solid2(Vec3::new(at.x, at.y, 3.0), Vec3::new(0.25, 0.25, 6.0), 0.0, STEEL);
        b.glow2(at, Vec3::new(0.6, 0.6, 0.25), 0.0, [1.0, 0.85, 0.6]);
        b.lamp2(at, [1.0, 0.8, 0.55], 20.0);
    }
    let spawns = [line(2.5, [-20.0, -10.0, 0.0, 10.0, 20.0], 0.0), line(57.5, [20.0, 10.0, 0.0, -10.0, -20.0], PI)];
    b.finish(spawns, arena(min, max, 1.5))
}

/// Underpass: three lanes under an elevated road, split by its pillars, with wrecked cars for cover.
pub fn underpass(boxes: MeshId) -> Map {
    let (min, max) = (Vec3::new(0.0, -16.0, 0.0), Vec3::new(96.0, 16.0, 0.0));
    let mut b = Builder::new(boxes, Vec3::new(48.0, 0.0, 0.0));
    b.city(0.0, 0.0, 18.0, 37);
    b.ground(Vec3::new(-60.0, -18.0, 0.0), Vec3::new(160.0, 18.0, 0.0), [0.16, 0.16, 0.18]);
    for i in 0..40 {
        let x = -20.0 + i as f32 * 4.0;
        for y in [-5.0f32, 5.0] {
            b.deco(Vec3::new(x, y + if y > 0.0 { 3.0 } else { -3.0 }, 0.005), Vec3::new(2.0, 0.14, 0.02), 0.0, [0.75, 0.7, 0.55]);
        }
    }
    b.fence(min, max, [0.3, 0.3, 0.33], 1.0);
    // The elevated road: a deck on two rows of pillars.
    b.solid(Vec3::new(48.0, 0.0, 7.0), Vec3::new(220.0, 12.0, 1.0), 0.0, [0.42, 0.41, 0.4]);
    b.deco(Vec3::new(48.0, 6.1, 7.9), Vec3::new(220.0, 0.3, 0.9), 0.0, CONCRETE);
    b.deco(Vec3::new(48.0, -6.1, 7.9), Vec3::new(220.0, 0.3, 0.9), 0.0, CONCRETE);
    let mut x = 6.0;
    while x < 96.0 {
        for y in [-4.5f32, 4.5] {
            b.solid(Vec3::new(x, y, 3.25), Vec3::new(1.3, 1.3, 6.5), 0.0, CONCRETE);
            let c = if (x as i32 / 12) % 2 == 0 { CYAN } else { MAGENTA };
            b.glow(Vec3::new(x, y, 3.0), Vec3::new(1.35, 1.35, 0.12), 0.0, c);
        }
        // Lights hung under the deck.
        b.glow(Vec3::new(x + 6.0, 0.0, 6.45), Vec3::new(3.0, 0.2, 0.08), 0.0, [1.0, 0.85, 0.6]);
        b.lamp(Vec3::new(x + 6.0, 0.0, 6.3), [1.0, 0.75, 0.5], 12.0);
        x += 12.0;
    }
    // Wrecked cars: body and cabin.
    let car = |b: &mut Builder, at: Vec3, yaw: f32, c: [f32; 3]| {
        b.solid2(at + Vec3::Z * 0.55, Vec3::new(4.3, 1.9, 0.9), yaw, c);
        b.solid2(at + Vec3::Z * 1.3, Vec3::new(2.3, 1.7, 0.65), yaw, [c[0] * 0.7, c[1] * 0.7, c[2] * 0.7]);
        b.deco2(at + Vec3::Z * 1.3, Vec3::new(2.32, 1.5, 0.45), yaw, [0.12, 0.14, 0.2]);
    };
    car(&mut b, Vec3::new(18.0, 1.2, 0.0), 0.3, [0.55, 0.12, 0.15]);
    car(&mut b, Vec3::new(30.0, -11.0, 0.0), -0.2, [0.2, 0.3, 0.5]);
    car(&mut b, Vec3::new(40.0, 10.5, 0.0), 0.9, [0.7, 0.68, 0.62]);
    car(&mut b, Vec3::new(12.0, -9.5, 0.0), 1.5, [0.3, 0.3, 0.32]);
    b.barrier2(Vec3::new(24.0, 9.0, 0.0), 0.2);
    b.barrier2(Vec3::new(36.0, -1.5, 0.0), FRAC_PI_2);
    b.barrier2(Vec3::new(46.0, -9.0, 0.0), 0.0);
    b.barrier2(Vec3::new(8.0, 12.0, 0.0), 0.0);
    for at in [Vec3::new(27.0, 3.0, 0.6), Vec3::new(43.0, 13.5, 0.6)] {
        b.solid2(at, Vec3::splat(1.2), 0.4, [0.45, 0.32, 0.18]);
    }
    b.prop2("Fence", Vec3::new(20.0, -14.5, 0.0), 0.0);
    b.prop2("AC", Vec3::new(2.0, 14.0, 0.0), 0.0);
    b.prop2("Pipe_1", Vec3::new(33.0, 14.8, 0.0), 0.0);
    let spawns = [line(2.5, [-12.0, -7.0, 0.0, 7.0, 12.0], 0.0), line(93.5, [12.0, 7.0, 0.0, -7.0, -12.0], PI)];
    b.finish(spawns, arena(min, max, 1.5))
}

/// Rooftops: two roofs high over the city, joined by two plank bridges and a glass skybridge.
pub fn rooftops(boxes: MeshId) -> Map {
    let (min, max) = (Vec3::new(0.0, -20.0, 0.0), Vec3::new(64.0, 20.0, 0.0));
    let mut b = Builder::new(boxes, Vec3::new(32.0, 0.0, 0.0));
    // The city far below.
    b.city(0.0, -34.0, 34.0, 51);
    b.ground(Vec3::new(-100.0, -60.0, -34.0), Vec3::new(180.0, 60.0, -34.0), [0.15, 0.15, 0.17]);
    b.items.iter_mut().last().map(|d| d.model = Mat4::from_scale_rotation_translation(Vec3::new(280.0, 120.0, 0.1), Quat::IDENTITY, Vec3::new(40.0, 0.0, -34.05)));
    b.fence(min, max, [0.0; 3], 0.0);
    let roof = [0.36, 0.34, 0.34];
    let wall = [0.28, 0.26, 0.3];
    for (x0, x1) in [(0.0f32, 27.0f32), (37.0, 64.0)] {
        let cx = (x0 + x1) * 0.5;
        b.deco(Vec3::new(cx, 0.0, -0.05), Vec3::new(x1 - x0, 40.0, 0.1), 0.0, roof);
        // The building under the roof, down to the street, with lit windows.
        b.deco(Vec3::new(cx, 0.0, -17.1), Vec3::new(x1 - x0 - 0.4, 39.6, 34.0), 0.0, wall);
        for k in 0..8 {
            let z = -3.0 - k as f32 * 4.0;
            for y in [-20.0f32, 20.0] {
                b.glow(Vec3::new(cx, y * 0.995, z), Vec3::new(x1 - x0 - 4.0, 0.1, 0.9), 0.0, if k % 3 == 0 { AMBER } else { [0.9, 0.75, 0.45] });
            }
        }
        // Parapets.
        for y in [-19.8f32, 19.8] {
            b.solid(Vec3::new(cx, y, 0.45), Vec3::new(x1 - x0, 0.4, 0.9), 0.0, CONCRETE);
        }
        let ex = if x0 == 0.0 { 0.2 } else { 63.8 };
        b.solid(Vec3::new(ex, 0.0, 0.45), Vec3::new(0.4, 40.0, 0.9), 0.0, CONCRETE);
    }
    // The gap: walls everywhere but the bridges, so nobody walks on air.
    let gap = (27.0f32, 37.0f32);
    for (y0, y1) in [(-20.0f32, -11.5f32), (-8.5, -1.5), (1.5, 8.5), (11.5, 20.0)] {
        b.solids.push(Aabb::new(Vec3::new(gap.0, y0, -1.0), Vec3::new(gap.1, y1, 30.0)));
        for x in [gap.0 + 0.2, gap.1 - 0.2] {
            b.solid(Vec3::new(x, (y0 + y1) * 0.5, 0.45), Vec3::new(0.4, y1 - y0, 0.9), 0.0, CONCRETE);
        }
    }
    for y in [-10.0f32, 10.0] {
        b.deco(Vec3::new(32.0, y, -0.06), Vec3::new(10.4, 2.8, 0.12), 0.0, [0.45, 0.32, 0.2]);
        for k in 0..10 {
            b.deco(Vec3::new(27.5 + k as f32 * 1.0, y, 0.005), Vec3::new(0.08, 2.8, 0.02), 0.0, [0.3, 0.2, 0.12]);
        }
    }
    b.deco(Vec3::new(32.0, 0.0, -0.06), Vec3::new(10.4, 3.0, 0.12), 0.0, STEEL);
    b.deco(Vec3::new(32.0, 0.0, 3.3), Vec3::new(10.4, 3.4, 0.15), 0.0, STEEL);
    for y in [-1.55f32, 1.55] {
        b.solid(Vec3::new(32.0, y, 1.65), Vec3::new(10.0, 0.1, 3.3), 0.0, [0.3, 0.45, 0.55]);
        b.glow(Vec3::new(32.0, y, 0.15), Vec3::new(10.0, 0.12, 0.08), 0.0, CYAN);
        b.glow(Vec3::new(32.0, y, 3.2), Vec3::new(10.0, 0.12, 0.08), 0.0, MAGENTA);
    }
    b.lamp(Vec3::new(32.0, 0.0, 3.0), CYAN, 10.0);
    // Roof furniture, mirrored: stair huts, a water tower, skylights, vents.
    b.solid2(Vec3::new(14.0, -8.0, 1.5), Vec3::new(4.0, 4.0, 3.0), 0.0, wall);
    b.glow2(Vec3::new(12.0, -8.0, 2.4), Vec3::new(0.1, 1.2, 0.4), 0.0, AMBER);
    for (dx, dy) in [(-1.2f32, -1.2f32), (1.2, -1.2), (-1.2, 1.2), (1.2, 1.2)] {
        b.solid2(Vec3::new(20.0 + dx, 10.0 + dy, 1.5), Vec3::new(0.25, 0.25, 3.0), 0.0, STEEL);
    }
    b.solid2(Vec3::new(20.0, 10.0, 4.4), Vec3::new(3.4, 3.4, 2.8), 0.0, [0.45, 0.3, 0.2]);
    b.solid2(Vec3::new(8.0, 6.0, 0.35), Vec3::new(5.0, 3.0, 0.7), 0.0, [0.3, 0.32, 0.36]);
    b.glow2(Vec3::new(8.0, 6.0, 0.71), Vec3::new(4.6, 2.6, 0.03), 0.0, [0.5, 0.7, 0.9]);
    b.solid2(Vec3::new(23.0, -2.0, 0.6), Vec3::new(1.2, 1.2, 1.2), 0.3, [0.45, 0.32, 0.18]);
    b.solid2(Vec3::new(5.0, -14.0, 0.6), Vec3::new(3.0, 1.2, 1.2), 0.0, STEEL);
    b.prop2("AC", Vec3::new(22.0, -14.0, 0.0), 0.0);
    b.prop2("AC_Stacked", Vec3::new(3.0, 15.0, 0.0), 0.0);
    b.prop2("Pipe_1", Vec3::new(10.0, 18.5, 0.0), 0.0);
    // Billboards on the far edges.
    for y in [-19.6f32, 19.6] {
        b.deco2(Vec3::new(10.0, y, 4.2), Vec3::new(8.0, 0.2, 3.4), 0.0, [0.15, 0.15, 0.2]);
        b.glow2(Vec3::new(10.0, y * 0.99, 4.2), Vec3::new(7.4, 0.1, 2.8), 0.0, if y > 0.0 { MAGENTA } else { CYAN });
        b.solid2(Vec3::new(10.0, y, 1.25), Vec3::new(0.3, 0.3, 2.5), 0.0, STEEL);
    }
    b.lamp2(Vec3::new(10.0, -18.0, 4.0), CYAN, 12.0);
    b.lamp2(Vec3::new(10.0, 18.0, 4.0), MAGENTA, 12.0);
    let spawns = [line(2.5, [-14.0, -7.0, 0.0, 7.0, 14.0], 0.0), line(61.5, [14.0, 7.0, 0.0, -7.0, -14.0], PI)];
    b.finish(spawns, arena(min, max, 1.5))
}

/// Sun Terminal, built for Breach: attackers come in from the west, defenders hold two sites in the east. Three
/// lanes (A long, mid, B tunnels) split by tall walls, with a choke into each site, links from mid into both, and
/// a rotation corridor behind the sites. Not mirrored: each side has its own job.
pub fn sun_terminal(boxes: MeshId) -> Map {
    let (min, max) = (Vec3::new(0.0, -30.0, 0.0), Vec3::new(92.0, 30.0, 0.0));
    let mut b = Builder::new(boxes, Vec3::new(46.0, 0.0, 0.0));
    b.city(0.0, 0.0, 36.0, 31);
    b.ground(Vec3::new(-60.0, -36.0, 0.0), Vec3::new(160.0, 36.0, 0.0), [0.24, 0.23, 0.24]);
    b.fence(min, max, [0.3, 0.3, 0.33], 3.0);
    let wall = [0.5, 0.48, 0.46];
    let trim = [0.2, 0.2, 0.23];
    let rust = [0.62, 0.27, 0.16];
    let blue = [0.16, 0.32, 0.55];
    let teal = [0.15, 0.42, 0.42];
    let crate_c = [0.45, 0.32, 0.18];
    let a_c = AMBER;
    let b_c = CYAN;
    // A tall wall from (x0, y0) to (x1, y1), axis-aligned, with a dark base, a cap and a neon strip.
    let tall = |b: &mut Builder, x0: f32, y0: f32, x1: f32, y1: f32, h: f32, strip: [f32; 3]| {
        let (lo, hi) = (Vec3::new(x0.min(x1), y0.min(y1), 0.0), Vec3::new(x0.max(x1), y0.max(y1), h));
        let size = (hi - lo).max(Vec3::new(0.6, 0.6, 0.0));
        let at = (lo + hi) * 0.5;
        b.solid(at, size, 0.0, wall);
        b.deco(Vec3::new(at.x, at.y, 0.25), size + Vec3::new(0.04, 0.04, 0.0) - Vec3::Z * (h - 0.5), 0.0, trim);
        b.deco(Vec3::new(at.x, at.y, h + 0.1), size + Vec3::new(0.1, 0.1, 0.0) - Vec3::Z * (h - 0.2), 0.0, trim);
        b.glow(Vec3::new(at.x, at.y, h - 0.6), size + Vec3::new(0.03, 0.03, 0.0) - Vec3::Z * (h - 0.08), 0.0, strip);
    };
    // Lane walls (y = ±10) from x 18 to 64, with links from mid into A (x 52-56) and B (x 47-51).
    tall(&mut b, 18.0, -10.3, 52.0, -9.7, 4.5, a_c);
    tall(&mut b, 56.0, -10.3, 64.0, -9.7, 4.5, a_c);
    tall(&mut b, 18.0, 9.7, 47.0, 10.3, 4.5, b_c);
    tall(&mut b, 51.0, 9.7, 64.0, 10.3, 4.5, b_c);
    // A main: a wall across the long lane with one gap (y -25 to -20).
    tall(&mut b, 40.0, -30.0, 41.0, -25.0, 4.5, a_c);
    tall(&mut b, 40.0, -20.0, 41.0, -10.3, 4.5, a_c);
    // B tunnels: a roofed passage with its gap at y 15 to 19.
    tall(&mut b, 36.0, 10.3, 37.0, 15.0, 4.5, b_c);
    tall(&mut b, 36.0, 19.0, 37.0, 30.0, 4.5, b_c);
    b.deco(Vec3::new(30.0, 20.0, 4.6), Vec3::new(13.0, 20.0, 0.3), 0.0, trim);
    for x in [25.0f32, 30.0, 35.0] {
        b.glow(Vec3::new(x, 20.0, 4.4), Vec3::new(0.3, 16.0, 0.08), 0.0, b_c);
    }
    // Mid ends in a short wall at x 64 with doors to both sites' backs; the sites open onto the rotation corridor.
    tall(&mut b, 64.0, -6.0, 64.6, 6.0, 4.5, MAGENTA);
    // Behind the sites: the defenders' corridor from A to B (x 78 to 82) and their spawn beyond.
    tall(&mut b, 78.0, -30.0, 78.6, -24.0, 4.5, a_c);
    tall(&mut b, 78.0, -16.0, 78.6, 16.0, 4.5, MAGENTA);
    tall(&mut b, 78.0, 24.0, 78.6, 30.0, 4.5, b_c);

    // Site A (centre 69, -19): a stacked container wall, a crate stack for the default plant, and a platform.
    container(&mut b, Vec3::new(66.0, -26.5, 0.0), 0.0, rust, false);
    container(&mut b, Vec3::new(66.3, -26.5, 2.6), 0.0, [0.5, 0.22, 0.13], false);
    container(&mut b, Vec3::new(74.0, -13.0, 0.0), FRAC_PI_2, blue, false);
    for (at, s) in [(Vec3::new(69.5, -17.5, 0.6), 1.2), (Vec3::new(70.4, -18.6, 0.5), 1.0), (Vec3::new(69.6, -17.6, 1.7), 1.0)] {
        b.solid(at, Vec3::splat(s), 0.2, crate_c);
    }
    b.solid(Vec3::new(60.0, -22.0, 0.5), Vec3::new(4.0, 3.0, 1.0), 0.0, [0.35, 0.34, 0.36]);
    b.deco(Vec3::new(60.0, -22.0, 1.01), Vec3::new(4.02, 3.02, 0.04), 0.0, STRIPE);
    // Site B (centre 69, 20): a low wall, two containers in an L, and a forklift-sized crate.
    container(&mut b, Vec3::new(72.0, 26.5, 0.0), 0.0, teal, false);
    container(&mut b, Vec3::new(64.5, 14.5, 0.0), FRAC_PI_2, rust, false);
    b.solid(Vec3::new(69.0, 17.0, 0.6), Vec3::new(5.0, 0.6, 1.2), 0.0, CONCRETE);
    b.deco(Vec3::new(69.0, 17.0, 1.0), Vec3::new(5.02, 0.62, 0.12), 0.0, STRIPE);
    b.solid(Vec3::new(73.0, 20.5, 0.75), Vec3::new(1.5, 1.5, 1.5), 0.4, crate_c);
    // Site markings on the ground.
    for (c, at) in [(a_c, Vec3::new(69.0, -19.0, 0.006)), (b_c, Vec3::new(69.0, 20.0, 0.006))] {
        b.glow(at + Vec3::new(0.0, -5.0, 0.0), Vec3::new(10.0, 0.12, 0.01), 0.0, c);
        b.glow(at + Vec3::new(0.0, 5.0, 0.0), Vec3::new(10.0, 0.12, 0.01), 0.0, c);
        b.glow(at + Vec3::new(-5.0, 0.0, 0.0), Vec3::new(0.12, 10.0, 0.01), 0.0, c);
        b.glow(at + Vec3::new(5.0, 0.0, 0.0), Vec3::new(0.12, 10.0, 0.01), 0.0, c);
    }

    // Mid: a low loading platform to climb, boxes to peek from, and a bus shelter.
    b.solid(Vec3::new(44.0, 0.0, 0.5), Vec3::new(6.0, 8.0, 1.0), 0.0, [0.35, 0.34, 0.36]);
    b.deco(Vec3::new(44.0, 0.0, 1.01), Vec3::new(6.02, 8.02, 0.04), 0.0, STRIPE);
    for (at, s) in [(Vec3::new(30.0, -5.0, 0.6), 1.2), (Vec3::new(31.0, 4.5, 0.6), 1.2), (Vec3::new(55.0, 2.5, 0.6), 1.2), (Vec3::new(57.0, -4.0, 0.5), 1.0)] {
        b.solid(at, Vec3::splat(s), 0.3, crate_c);
    }
    b.barrier2(Vec3::new(24.0, 0.0, 0.0), FRAC_PI_2);
    // A long: barriers and a container to fight around.
    container(&mut b, Vec3::new(28.0, -22.0, 0.0), 0.0, blue, false);
    b.solid(Vec3::new(48.0, -16.0, 0.45), Vec3::new(2.4, 0.6, 0.9), 0.3, CONCRETE);
    b.solid(Vec3::new(52.0, -26.0, 0.45), Vec3::new(2.4, 0.6, 0.9), -0.2, CONCRETE);
    // B tunnels: crates inside, and a container at the exit.
    b.solid(Vec3::new(28.0, 14.0, 0.6), Vec3::splat(1.2), 0.0, crate_c);
    b.solid(Vec3::new(32.0, 25.0, 0.6), Vec3::splat(1.2), 0.5, crate_c);
    container(&mut b, Vec3::new(50.0, 22.0, 0.0), 0.2, rust, false);
    // Attacker spawn: a lit gate and barriers; defender spawn: the terminal doors.
    b.glow(Vec3::new(0.25, 0.0, 3.0), Vec3::new(0.1, 12.0, 0.3), 0.0, CYAN);
    b.glow(Vec3::new(91.75, 0.0, 3.0), Vec3::new(0.1, 12.0, 0.3), 0.0, MAGENTA);
    for y in [-14.0f32, 14.0] {
        b.solid(Vec3::new(10.0, y, 0.45), Vec3::new(0.6, 2.4, 0.9), 0.0, CONCRETE);
        b.deco(Vec3::new(10.0, y, 0.65), Vec3::new(0.62, 2.42, 0.12), 0.0, STRIPE);
    }
    b.deco(Vec3::new(91.0, 0.0, 6.0), Vec3::new(2.0, 50.0, 12.0), 0.0, [0.3, 0.3, 0.34]);
    for y in [-18.0f32, -6.0, 6.0, 18.0] {
        b.glow(Vec3::new(89.9, y, 2.0), Vec3::new(0.1, 4.0, 3.6), 0.0, [1.0, 0.78, 0.5]);
    }
    b.prop2("AC_Stacked", Vec3::new(4.0, -27.0, 0.0), 0.0);
    b.prop2("Pipe_1", Vec3::new(14.0, 28.5, 0.0), 0.0);
    // Floodlights over each area.
    for (at, c) in [
        (Vec3::new(69.0, -19.0, 9.0), [1.0, 0.75, 0.45]),
        (Vec3::new(69.0, 20.0, 9.0), [0.6, 0.85, 1.0]),
        (Vec3::new(44.0, 0.0, 9.0), [1.0, 0.6, 0.8]),
        (Vec3::new(30.0, -20.0, 8.0), [1.0, 0.8, 0.55]),
        (Vec3::new(30.0, 20.0, 4.0), [0.5, 0.8, 1.0]),
        (Vec3::new(84.0, 0.0, 8.0), [1.0, 0.8, 0.6]),
        (Vec3::new(8.0, 0.0, 8.0), [1.0, 0.8, 0.6]),
    ] {
        b.lamp(at, c, 22.0);
        b.glow(at + Vec3::Z * 0.2, Vec3::new(1.0, 0.4, 0.3), 0.0, c);
    }
    let spawns = [line(3.5, [-16.0, -8.0, 0.0, 8.0, 16.0], 0.0), line(86.0, [16.0, 8.0, 0.0, -8.0, -16.0], PI)];
    let mut m = b.finish(spawns, arena(min, max, 1.5));
    m.sites = Some([Vec3::new(69.0, -19.0, 0.0), Vec3::new(69.0, 20.0, 0.0)]);
    m
}
