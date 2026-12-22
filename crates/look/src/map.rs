//! Neon Avenue: a stretch of apex-garage's night city turned into an arena, with cover made from boxes and
//! Cyberpunk Game Kit props, mirrored so both teams get the same map.

use afterglow_game::combat::Arena;
use afterglow_game::{Aabb, World};
use apex_render::{city, DrawItem, MeshId, StreetLamp};
use glam::{Mat4, Quat, Vec3};

/// Length of the playable street along x, m. Teams spawn at either end.
pub const LENGTH: f32 = 120.0;
/// Half the road's width, m (the pavements and shopfronts lie beyond it).
pub const ROAD_HALF: f32 = 7.0;
/// How far from the middle of the road players can go: the road, the pavements and the shop doors.
pub const HALF_WIDTH: f32 = ROAD_HALF + 5.0;

/// Props placed on the map, by kind, with where they are: (kind, position of the base, yaw, scale).
pub struct Prop {
    pub kind: &'static str,
    pub at: Vec3,
    pub yaw: f32,
    pub scale: f32,
}

pub struct Map {
    /// Everything drawn that never moves.
    pub items: Vec<DrawItem>,
    pub lamps: Vec<StreetLamp>,
    pub props: Vec<Prop>,
    pub world: World,
    /// Spawn points of the two teams: position and facing.
    pub spawns: [Vec<(Vec3, f32)>; 2],
    /// Where bots roam and free-for-all spawns are picked.
    pub arena: Arena,
    /// Breach sites A and B, where the map sets them; otherwise the match places them.
    pub sites: Option<[Vec3; 2]>,
}

/// The maps: (id used by rooms and links, name shown).
pub const MAPS: [(&str, &str); 6] = [
    ("terminal", "Sun Terminal"),
    ("neon", "Neon Avenue"),
    ("freight", "Freight Yard"),
    ("plaza", "Plaza"),
    ("underpass", "Underpass"),
    ("rooftops", "Rooftops"),
];

/// Build the map with id `name` (see [`MAPS`]); an unknown id gives Neon Avenue. `boxes` is the renderer's
/// unit box mesh.
pub fn build(name: &str, boxes: MeshId) -> Map {
    match name {
        "freight" => crate::maps::freight_yard(boxes),
        "plaza" => crate::maps::plaza(boxes),
        "underpass" => crate::maps::underpass(boxes),
        "rooftops" => crate::maps::rooftops(boxes),
        "terminal" => crate::maps::sun_terminal(boxes),
        _ => neon_avenue(boxes),
    }
}

fn bx(m: MeshId, at: Vec3, size: Vec3, yaw: f32, color: [f32; 4]) -> DrawItem {
    DrawItem { mesh: m, model: Mat4::from_scale_rotation_translation(size, Quat::from_rotation_z(yaw), at), color }
}

fn lit(c: [f32; 3]) -> [f32; 4] {
    [c[0], c[1], c[2], 1.0]
}

fn glow(c: [f32; 3]) -> [f32; 4] {
    [c[0], c[1], c[2], 0.0]
}

/// The world-space box around a unit box drawn with `model`.
pub fn aabb_of(model: &Mat4) -> Aabb {
    let mut lo = Vec3::splat(f32::MAX);
    let mut hi = Vec3::splat(f32::MIN);
    for i in 0..8 {
        let c = Vec3::new(
            if i & 1 == 0 { -0.5 } else { 0.5 },
            if i & 2 == 0 { -0.5 } else { 0.5 },
            if i & 4 == 0 { -0.5 } else { 0.5 },
        );
        let w = model.transform_point3(c);
        lo = lo.min(w);
        hi = hi.max(w);
    }
    Aabb::new(lo, hi)
}

/// Whether a city box should stop players: big enough to bump into and low enough to reach. Window panes,
/// signs, wires and lettering are drawn but not solid.
fn solid(b: &Aabb) -> bool {
    let s = b.max - b.min;
    s.x.min(s.y) >= 0.15 && s.z >= 0.08 && b.min.z < 2.0
}

/// Build Neon Avenue. `boxes` is the renderer's unit box mesh.
pub fn neon_avenue(boxes: MeshId) -> Map {
    // A long avenue, so the street runs on past both ends of the arena into the city.
    let pts: Vec<[f64; 5]> = (0..200).map(|i| [-140.0 + i as f64 * 2.0, 0.0, 0.0, 1.0, 0.0]).collect();
    let c = city::build(&pts, 2.0, ROAD_HALF as f64, 7, boxes);
    let mut items = c.items;
    let mut solids: Vec<Aabb> = items
        .iter()
        .filter(|d| d.mesh == boxes)
        .map(|d| aabb_of(&d.model))
        .filter(solid)
        .collect();

    // Road surface and markings.
    items.push(bx(boxes, Vec3::new(LENGTH / 2.0, 0.0, -0.05), Vec3::new(600.0, ROAD_HALF * 2.0, 0.1), 0.0, lit([0.15, 0.15, 0.17])));
    for i in 0..70 {
        let x = -140.0 + i as f32 * 6.0;
        items.push(bx(boxes, Vec3::new(x, 0.0, 0.005), Vec3::new(3.0, 0.15, 0.02), 0.0, lit([0.75, 0.7, 0.55])));
    }

    let add = |items: &mut Vec<DrawItem>, solids: &mut Vec<Aabb>, d: DrawItem| {
        solids.push(aabb_of(&d.model));
        items.push(d);
    };

    // The arena's ends: a barricade of jersey barriers and a lit gate across the street.
    let concrete = lit([0.55, 0.53, 0.5]);
    let stripe = lit([0.85, 0.55, 0.12]);
    for end in [-3.0, LENGTH + 3.0] {
        let mut y = -HALF_WIDTH;
        while y < HALF_WIDTH {
            add(&mut items, &mut solids, bx(boxes, Vec3::new(end, y + 1.1, 0.6), Vec3::new(0.7, 2.2, 1.2), 0.0, concrete));
            items.push(bx(boxes, Vec3::new(end, y + 1.1, 0.85), Vec3::new(0.72, 2.22, 0.14), 0.0, stripe));
            y += 2.3;
        }
        // A tall invisible wall so nobody jumps the barricade.
        solids.push(Aabb::new(Vec3::new(end - 0.4, -40.0, 0.0), Vec3::new(end + 0.4, 40.0, 30.0)));
        // Gate lights.
        for side in [-1.0f32, 1.0] {
            items.push(bx(boxes, Vec3::new(end, side * (HALF_WIDTH - 0.3), 2.4), Vec3::new(0.3, 0.3, 4.8), 0.0, lit([0.2, 0.2, 0.24])));
        }
        items.push(bx(boxes, Vec3::new(end, 0.0, 4.9), Vec3::new(0.25, HALF_WIDTH * 2.0, 0.2), 0.0, lit([0.2, 0.2, 0.24])));
        let team = if end < 0.0 { [0.25, 0.9, 1.0] } else { [1.0, 0.3, 0.7] };
        items.push(bx(boxes, Vec3::new(end, 0.0, 4.75), Vec3::new(0.27, HALF_WIDTH * 1.9, 0.08), 0.0, glow(team)));
    }
    // Keep players off the far pavement edge and inside shop doors.
    solids.push(Aabb::new(Vec3::new(-10.0, HALF_WIDTH, 0.0), Vec3::new(LENGTH + 10.0, HALF_WIDTH + 2.0, 30.0)));
    solids.push(Aabb::new(Vec3::new(-10.0, -HALF_WIDTH - 2.0, 0.0), Vec3::new(LENGTH + 10.0, -HALF_WIDTH, 30.0)));

    // Cover, mirrored about the middle of the street (x and y both flip).
    let mid = Vec3::new(LENGTH / 2.0, 0.0, 0.0);
    let mirror = |p: Vec3| Vec3::new(2.0 * mid.x - p.x, -p.y, p.z);
    let wood = lit([0.45, 0.32, 0.18]);
    let half: Vec<(Vec3, Vec3, f32, [f32; 4], bool)> = vec![
        // (centre, size, yaw, colour, jersey stripe)
        (Vec3::new(16.0, -3.5, 0.45), Vec3::new(0.6, 2.4, 0.9), 0.15, concrete, true),
        (Vec3::new(16.5, 2.0, 0.45), Vec3::new(0.6, 2.4, 0.9), -0.1, concrete, true),
        (Vec3::new(28.0, 5.0, 0.6), Vec3::new(1.2, 1.2, 1.2), 0.3, wood, false),
        (Vec3::new(29.0, 5.6, 1.5), Vec3::new(0.7, 0.7, 0.7), 0.8, wood, false),
        (Vec3::new(31.0, -5.5, 0.45), Vec3::new(0.6, 2.4, 0.9), 1.2, concrete, true),
        (Vec3::new(42.0, 0.5, 0.45), Vec3::new(2.4, 0.6, 0.9), 0.0, concrete, true),
        (Vec3::new(44.0, -9.5, 0.5), Vec3::new(1.0, 1.0, 1.0), 0.0, wood, false),
    ];
    for (p, s, yaw, col, striped) in half {
        for (q, y) in [(p, yaw), (mirror(p), yaw + std::f32::consts::PI)] {
            add(&mut items, &mut solids, bx(boxes, q, s, y, col));
            if striped {
                items.push(bx(boxes, q + Vec3::Z * 0.2, s + Vec3::new(0.02, 0.02, -s.z + 0.12), y, stripe));
            }
        }
    }

    // The overturned bus in the middle: the map's centrepiece, which splits the street in two lanes.
    let bus = lit([0.78, 0.6, 0.15]);
    let soot = lit([0.12, 0.1, 0.1]);
    let bus_at = mid + Vec3::new(0.0, -1.0, 1.3);
    add(&mut items, &mut solids, bx(boxes, bus_at, Vec3::new(11.0, 2.6, 2.6), 0.35, bus));
    items.push(bx(boxes, bus_at + Vec3::Z * 1.35, Vec3::new(11.0, 2.4, 0.1), 0.35, soot));
    let along = Vec3::new(0.35f32.cos(), 0.35f32.sin(), 0.0);
    let side = Vec3::new(-along.y, along.x, 0.0);
    for i in 0..5 {
        let p = bus_at + along * (-4.0 + 2.0 * i as f32) + side * 1.31 + Vec3::Z * 0.3;
        items.push(bx(boxes, p, Vec3::new(1.4, 0.04, 0.9), 0.35, lit([0.18, 0.2, 0.26])));
    }
    for (o, z, s) in [(-2.0f32, 2.9f32, 0.6f32), (-1.0, 3.2, 0.4), (2.5, 2.9, 0.5)] {
        items.push(bx(boxes, bus_at + along * o + Vec3::Z * (z - 1.3), Vec3::splat(s), 0.7, glow([1.0, 0.45, 0.1])));
    }
    let mut lamps = c.lamps;
    let fire = bus_at + Vec3::Z * 1.8;
    lamps.push(StreetLamp { foot: fire, head: fire, color: [1.0, 0.45, 0.12], reach: 12.0 });

    // Kit props as extra cover, also mirrored.
    let mut props = Vec::new();
    for (kind, at, yaw, scale) in [
        ("AC", Vec3::new(22.0, -9.0, 0.0), 0.0f32, 1.0f32),
        ("AC_Stacked", Vec3::new(36.0, 9.5, 0.0), 1.57, 1.0),
        ("Lootbox", Vec3::new(9.0, 4.0, 0.0), 0.4, 1.0),
        ("Fence", Vec3::new(50.0, 4.5, 0.0), 0.0, 1.0),
        ("Fence", Vec3::new(50.0, 6.5, 0.0), 0.0, 1.0),
    ] {
        props.push(Prop { kind, at, yaw, scale });
        props.push(Prop { kind, at: mirror(at), yaw: yaw + std::f32::consts::PI, scale });
    }

    let spawn = |x: f32, yaw: f32| -> Vec<(Vec3, f32)> {
        [-4.0f32, -1.5, 1.5, 4.0, 0.0].iter().map(|&y| (Vec3::new(x, y, 0.0), yaw)).collect()
    };
    Map {
        items,
        lamps,
        props,
        world: World { boxes: solids },
        spawns: [spawn(3.0, 0.0), spawn(LENGTH - 3.0, std::f32::consts::PI)],
        arena: Arena {
            min: Vec3::new(4.0, -HALF_WIDTH + 1.0, 0.0),
            max: Vec3::new(LENGTH - 4.0, HALF_WIDTH - 1.0, 0.0),
        },
        sites: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use afterglow_game::combat::{Match, Mode};

    /// On every map, bots left to fight find each other and score, and nobody ends up outside the walls or inside
    /// a box.
    #[test]
    fn bots_fight_on_every_map() {
        for (id, _) in MAPS {
            let m = build(id, MeshId(0));
            for mode in [Mode::Team, Mode::FreeForAll] {
                let mut g = Match::new(m.world.clone(), m.spawns.clone(), m.arena, mode, &[], 7);
                let mut kills = 0;
                for t in 0..60 * 60 {
                    g.step(1.0 / 60.0);
                    for (k, f) in g.fighters.iter().enumerate() {
                        if f.body.pos.x > m.arena.max.x + 3.0 && t % 60 == 0 {
                            eprintln!("t {t} {id} {} out at {} vel {} route {:?} alive {}", f.name, f.body.pos, f.body.vel, g.bot_route(k), f.alive);
                        }
                    }
                    kills += g.events.iter().filter(|e| matches!(e, afterglow_game::combat::Event::Kill { .. })).count();
                }
                assert!(kills >= 3, "{id} {mode:?}: only {kills} kills in a minute");
                for f in &g.fighters {
                    let p = f.body.pos;
                    assert!(p.x > m.arena.min.x - 3.0 && p.x < m.arena.max.x + 3.0 && p.y.abs() < m.arena.max.y.abs() + 3.0, "{id}: {} at {p}", f.name);
                }
            }
        }
    }

    /// Breach on every map: rounds end, and bots get the charge planted now and then.
    #[test]
    fn bots_play_breach_on_every_map() {
        use afterglow_game::combat::Event;
        let mut total = 0;
        for (id, _) in MAPS {
            let m = build(id, MeshId(0));
            let mut g = Match::new(m.world.clone(), m.spawns.clone(), m.arena, Mode::Breach, &[], 5).with_sites(m.sites);
            let (mut planted, mut rounds, mut defused, mut blown) = (0, 0, 0, 0);
            let mut closest = f32::MAX;
            for _ in 0..60 * 60 * 10 {
                g.step(1.0 / 60.0);
                if let afterglow_game::combat::ChargeAt::Carried(c) = g.charge.at {
                    let d = g.sites.iter().map(|s| (*s - g.fighters[c].body.pos).truncate().length()).fold(f32::MAX, f32::min);
                    closest = closest.min(d);
                }
                for e in &g.events {
                    match e {
                        Event::Planted { .. } => planted += 1,
                        Event::RoundOver { .. } => rounds += 1,
                        Event::Defused { .. } => defused += 1,
                        Event::Detonated { .. } => blown += 1,
                        _ => {}
                    }
                }
            }
            eprintln!("{id}: sites {:?}, {rounds} rounds, {planted} planted, {defused} defused, {blown} blown, score {:?}, carrier came within {closest:.1} m", g.sites, g.score);
            assert!(rounds >= 5, "{id}: {rounds} rounds");
            total += planted;
        }
        assert!(total >= 3, "only {total} plants across the maps");
    }
}
