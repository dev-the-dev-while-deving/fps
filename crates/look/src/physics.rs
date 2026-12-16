//! Physics for everything that only has to look right: ragdolls, loose props, spent cases and chips of wall.
//! The players' own movement stays in the game crate (exact and the same on every browser); this world is each
//! browser's own, built with Rapier from the same map boxes.

use glam::{Mat4, Quat, Vec3};
use rapier3d::prelude::*;

type V = rapier3d::math::Vector;
type R = rapier3d::math::Rotation;

fn rv(v: Vec3) -> V {
    V::new(v.x, v.y, v.z)
}
fn gv(v: V) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}
fn rq(q: Quat) -> R {
    R::from_xyzw(q.x, q.y, q.z, q.w)
}
fn gq(q: R) -> Quat {
    Quat::from_xyzw(q.x, q.y, q.z, q.w)
}
fn pose_mat(p: &Pose) -> Mat4 {
    Mat4::from_rotation_translation(gq(p.rotation), gv(p.translation))
}

/// Collision groups: the map, small bits (cases and chips), props, ragdolls and the players pushing through.
const MAP: Group = Group::GROUP_1;
const BITS: Group = Group::GROUP_2;
const PROPS: Group = Group::GROUP_3;
const LIMBS: Group = Group::GROUP_4;
const MOVERS: Group = Group::GROUP_5;

fn groups(member: Group, with: Group) -> InteractionGroups {
    InteractionGroups::new(member, with, InteractionTestMode::And)
}

/// The parts of a ragdoll, in this order: what each is called, the bone it starts at and the bone it ends at,
/// its radius, and the part it hangs from.
pub const PARTS: [(&str, &str, &str, f32, Option<usize>); 11] = [
    ("pelvis", "Hips", "Torso", 0.13, None),
    ("chest", "Torso", "Neck", 0.15, Some(0)),
    ("head", "Head", "Head_end", 0.11, Some(1)),
    ("upper arm L", "UpperArm.L", "LowerArm.L", 0.06, Some(1)),
    ("lower arm L", "LowerArm.L", "Hand.L", 0.05, Some(3)),
    ("upper arm R", "UpperArm.R", "LowerArm.R", 0.06, Some(1)),
    ("lower arm R", "LowerArm.R", "Hand.R", 0.05, Some(5)),
    ("upper leg L", "UpperLeg.L", "LowerLeg.L", 0.08, Some(0)),
    ("lower leg L", "LowerLeg.L", "Foot.L", 0.065, Some(7)),
    ("upper leg R", "UpperLeg.R", "LowerLeg.R", 0.08, Some(0)),
    ("lower leg R", "LowerLeg.R", "Foot.R", 0.065, Some(9)),
];
pub const HEAD: usize = 2;
pub const CHEST: usize = 1;

/// Where a ragdoll part starts: its bone's frame, and the two ends of its capsule, in the world.
#[derive(Clone, Copy, Debug)]
pub struct PartStart {
    pub frame: Mat4,
    pub a: Vec3,
    pub b: Vec3,
}

struct Ragdoll {
    who: usize,
    parts: Vec<(RigidBodyHandle, Mat4)>,
}

#[derive(Clone, Copy, PartialEq)]
enum BitKind {
    Shell,
    Chip,
}

struct Bit {
    body: RigidBodyHandle,
    kind: BitKind,
    size: Vec3,
    age: f32,
}

struct Prop {
    body: RigidBodyHandle,
    size: Vec3,
    color: [f32; 4],
}

/// How long spent cases and chips stay, s, and the most of them at once.
const BIT_LIFE: f32 = 2.5;
const MOST_BITS: usize = 90;
const STEP: f32 = 1.0 / 60.0;

pub struct Physics {
    world: PhysicsWorld,
    ragdolls: Vec<Ragdoll>,
    bits: Vec<Bit>,
    props: Vec<Prop>,
    movers: Vec<RigidBodyHandle>,
    carry: f32,
    seed: u32,
}

impl Physics {
    /// A world of the map's boxes on the ground, with loose props set on some of the low ones.
    pub fn new(boxes: &[afterglow_game::Aabb]) -> Physics {
        let mut world = PhysicsWorld::new();
        world.gravity = V::new(0.0, 0.0, -9.81);
        world.integration_parameters.dt = STEP;
        let ground = ColliderBuilder::cuboid(2000.0, 2000.0, 1.0).translation(V::new(0.0, 0.0, -1.0))
            .friction(0.8)
            .collision_groups(groups(MAP, Group::ALL));
        world.insert_collider(ground, None);
        for b in boxes {
            let half = (b.max - b.min) * 0.5;
            if half.min_element() <= 0.0 {
                continue;
            }
            let c = ColliderBuilder::cuboid(half.x, half.y, half.z)
                .translation(rv((b.min + b.max) * 0.5))
                .friction(0.8)
                .collision_groups(groups(MAP, Group::ALL));
            world.insert_collider(c, None);
        }
        let mut p = Physics { world, ragdolls: vec![], bits: vec![], props: vec![], movers: vec![], carry: 0.0, seed: 0x9E37 };
        p.scatter_props(boxes);
        p
    }

    fn rand(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.seed >> 8) as f32 / (1u32 << 24) as f32
    }

    /// A crate and a couple of cans on top of each of up to ten low boxes (tables, kerbs, barriers).
    fn scatter_props(&mut self, boxes: &[afterglow_game::Aabb]) {
        let mut spots: Vec<_> = boxes
            .iter()
            .filter(|b| {
                let s = b.max - b.min;
                (0.4..1.4).contains(&b.max.z) && b.min.z < 0.05 && s.x > 0.7 && s.y > 0.7 && s.x * s.y < 40.0
            })
            .collect();
        spots.sort_by(|a, b| (a.min.x + a.min.y * 0.37).total_cmp(&(b.min.x + b.min.y * 0.37)));
        let step = (spots.len() / 10).max(1);
        const CANS: [[f32; 4]; 3] = [[0.2, 0.85, 1.0, 1.0], [1.0, 0.25, 0.65, 1.0], [1.0, 0.7, 0.3, 1.0]];
        for (n, b) in spots.into_iter().step_by(step).take(10).enumerate() {
            let top = b.max.z;
            let mid = (b.min + b.max) * 0.5;
            let s = 0.42 + 0.1 * self.rand();
            let yaw = self.rand() * 3.0;
            self.prop(Vec3::new(mid.x, mid.y, top + s * 0.5 + 0.01), Vec3::splat(s), [0.62, 0.42, 0.26, 1.0], 18.0, yaw);
            for k in 0..2 {
                let off = Vec3::new((self.rand() - 0.5) * 0.5, s * 0.5 + 0.15 + k as f32 * 0.12, 0.0);
                let at = Vec3::new(mid.x, mid.y, top + 0.1) + off;
                self.prop(at, Vec3::new(0.08, 0.08, 0.16), CANS[(n + k) % 3], 0.4, 0.0);
            }
        }
    }

    fn prop(&mut self, at: Vec3, size: Vec3, color: [f32; 4], mass: f32, yaw: f32) {
        let body = RigidBodyBuilder::dynamic()
            .pose(Pose::from_parts(rv(at), rq(Quat::from_rotation_z(yaw))))
            .linear_damping(0.2)
            .angular_damping(0.6)
            .sleeping(true);
        let h = size * 0.5;
        let c = ColliderBuilder::cuboid(h.x, h.y, h.z).mass(mass).friction(0.7).restitution(0.15).collision_groups(groups(PROPS, Group::ALL));
        let (body, _) = self.world.insert(body, c);
        self.props.push(Prop { body, size, color });
    }

    /// Run for `dt` seconds (in fixed steps), and clear away old cases and chips.
    pub fn step(&mut self, dt: f32) {
        self.carry = (self.carry + dt.clamp(0.0, 0.1)).min(STEP * 4.0);
        while self.carry >= STEP {
            self.carry -= STEP;
            self.world.step();
        }
        for b in &mut self.bits {
            b.age += dt;
        }
        let old: Vec<_> = self.bits.iter().filter(|b| b.age > BIT_LIFE).map(|b| b.body).collect();
        self.bits.retain(|b| b.age <= BIT_LIFE);
        for h in old {
            self.world.remove_body(h);
        }
    }

    fn bit(&mut self, kind: BitKind, at: Vec3, vel: Vec3, size: Vec3) {
        if self.bits.len() >= MOST_BITS {
            let b = self.bits.remove(0);
            self.world.remove_body(b.body);
        }
        let spin = Vec3::new(self.rand() - 0.5, self.rand() - 0.5, self.rand() - 0.5) * 30.0;
        let body = RigidBodyBuilder::dynamic().translation(rv(at)).linvel(rv(vel)).angvel(rv(spin)).angular_damping(0.8).can_sleep(true);
        let h = size * 0.5;
        let c = ColliderBuilder::cuboid(h.x, h.y, h.z)
            .density(if kind == BitKind::Shell { 8000.0 } else { 2400.0 })
            .restitution(if kind == BitKind::Shell { 0.45 } else { 0.2 })
            .friction(0.6)
            .collision_groups(groups(BITS, MAP | PROPS | LIMBS));
        let (body, _) = self.world.insert(body, c);
        self.bits.push(Bit { body, kind, size, age: 0.0 });
    }

    /// A spent case thrown out of a gun at `at`, `right` of the way it points.
    pub fn shell(&mut self, at: Vec3, right: Vec3, carry: Vec3, big: bool) {
        let up = 1.4 + self.rand() * 0.8;
        let out = 1.6 + self.rand() * 1.0;
        let back = right.cross(Vec3::Z) * (self.rand() * 0.6);
        let size = if big { Vec3::new(0.035, 0.014, 0.014) } else { Vec3::new(0.022, 0.009, 0.009) };
        self.bit(BitKind::Shell, at, carry + right * out + Vec3::Z * up + back, size);
    }

    /// Chips of wall knocked out where a shot from `from` struck at `at`, and a push for anything loose it hit
    /// on the way.
    pub fn shot(&mut self, from: Vec3, at: Vec3, chips: bool, push: f32) {
        let d = at - from;
        let len = d.length();
        if len < 1e-3 {
            return;
        }
        let dir = d / len;
        let ray = Ray::new(rv(from), rv(dir));
        let filter = QueryFilter::default().groups(groups(MOVERS, PROPS | LIMBS));
        let hit = self.world.query_pipeline_with_filter(filter).cast_ray(&ray, len + 0.4, true);
        if let Some((c, t)) = hit {
            if let Some(body) = self.world.colliders.get(c).and_then(|c| c.parent()) {
                if let Some(b) = self.world.bodies.get_mut(body) {
                    b.apply_impulse_at_point(rv(dir * push), rv(from + dir * t), true);
                }
            }
        }
        if chips {
            for _ in 0..3 {
                let r = Vec3::new(self.rand() - 0.5, self.rand() - 0.5, self.rand() * 0.8) * 3.0;
                let s = 0.025 + self.rand() * 0.03;
                self.bit(BitKind::Chip, at - dir * 0.08, -dir * 2.0 + r + Vec3::Z * 1.2, Vec3::splat(s));
            }
        }
    }

    /// A sun-strike's blast: everything loose nearby thrown up and away.
    pub fn blast(&mut self, at: Vec3, reach: f32) {
        for (_, b) in self.world.bodies.iter_mut() {
            if !b.is_dynamic() {
                continue;
            }
            let off = gv(b.translation()) - at;
            let d = off.length();
            if d < reach {
                let k = 1.0 - d / reach;
                let push = (off.normalize_or(Vec3::Z) + Vec3::Z * 1.2).normalize() * (12.0 * k) * b.mass();
                b.apply_impulse(rv(push), true);
            }
        }
    }

    /// Where the living players are (feet, height), so they shove props and bodies as they walk through.
    pub fn set_movers(&mut self, players: &[(Vec3, f32)]) {
        while self.movers.len() < players.len() {
            let body = RigidBodyBuilder::kinematic_position_based().translation(V::new(0.0, 0.0, -50.0));
            let c = ColliderBuilder::capsule_z(0.55, 0.32).collision_groups(groups(MOVERS, PROPS | LIMBS));
            let (h, _) = self.world.insert(body, c);
            self.movers.push(h);
        }
        for (i, &h) in self.movers.iter().enumerate() {
            let at = players.get(i).map_or(Vec3::new(0.0, 0.0, -50.0), |&(p, height)| p + Vec3::Z * (height * 0.5));
            if let Some(b) = self.world.bodies.get_mut(h) {
                b.set_next_kinematic_translation(rv(at));
            }
        }
    }

    /// Start fighter `who`'s ragdoll from where its parts are, moving at `vel`, with `push` (an impulse, N s)
    /// given to part `hit` at the point `at`.
    pub fn ragdoll(&mut self, who: usize, parts: &[PartStart; 11], vel: Vec3, hit: usize, at: Vec3, push: Vec3) {
        self.end_ragdoll(who);
        let mut handles = Vec::with_capacity(11);
        for (i, p) in parts.iter().enumerate() {
            let (_, rot, _) = p.frame.to_scale_rotation_translation();
            let mid = (p.a + p.b) * 0.5;
            let pose = Mat4::from_rotation_translation(rot, mid);
            let inv = pose.inverse();
            let (la, lb) = (inv.transform_point3(p.a), inv.transform_point3(p.b));
            let radius = PARTS[i].3;
            // Shorten the capsule by its radius at each end so neighbours meet rather than overlap.
            let axis = (lb - la).normalize_or(Vec3::Z);
            let len = (lb - la).length();
            let trim = radius.min(len * 0.3);
            let body = RigidBodyBuilder::dynamic()
                .pose(Pose::from_parts(rv(mid), rq(rot)))
                .linvel(rv(vel))
                .linear_damping(0.1)
                .angular_damping(1.5)
                .ccd_enabled(i == HEAD || i == CHEST);
            let c = ColliderBuilder::capsule_from_endpoints(rv(la + axis * trim), rv(lb - axis * trim), radius)
                .density(1000.0)
                .friction(0.9)
                .restitution(0.05)
                .collision_groups(groups(LIMBS, MAP | PROPS | LIMBS | MOVERS | BITS));
            let (h, _) = self.world.insert(body, c);
            handles.push((h, pose));
        }
        for (i, p) in parts.iter().enumerate() {
            if let Some(parent) = PARTS[i].4 {
                let (ph, ppose) = handles[parent];
                let (ch, cpose) = handles[i];
                let joint = SphericalJointBuilder::new()
                    .local_anchor1(rv(ppose.inverse().transform_point3(p.a)))
                    .local_anchor2(rv(cpose.inverse().transform_point3(p.a)))
                    .contacts_enabled(false);
                self.world.insert_impulse_joint(ph, ch, joint);
            }
        }
        if let Some(b) = self.world.bodies.get_mut(handles[hit.min(10)].0) {
            b.apply_impulse_at_point(rv(push), rv(at), true);
        }
        self.ragdolls.push(Ragdoll { who, parts: handles });
    }

    /// Whether fighter `who` lies as a ragdoll.
    pub fn has_ragdoll(&self, who: usize) -> bool {
        self.ragdolls.iter().any(|r| r.who == who)
    }

    /// Take away fighter `who`'s ragdoll (they are back up).
    pub fn end_ragdoll(&mut self, who: usize) {
        if let Some(i) = self.ragdolls.iter().position(|r| r.who == who) {
            let r = self.ragdolls.remove(i);
            for (h, _) in r.parts {
                self.world.remove_body(h);
            }
        }
    }

    /// Take away every ragdoll (a new round or match).
    pub fn clear_ragdolls(&mut self) {
        for r in std::mem::take(&mut self.ragdolls) {
            for (h, _) in r.parts {
                self.world.remove_body(h);
            }
        }
    }

    /// How far each of fighter `who`'s parts has moved since it fell: world matrices taking the part from where
    /// it started to where it is now.
    pub fn ragdoll_moves(&self, who: usize) -> Option<[Mat4; 11]> {
        let r = self.ragdolls.iter().find(|r| r.who == who)?;
        let mut out = [Mat4::IDENTITY; 11];
        for (o, (h, start)) in out.iter_mut().zip(&r.parts) {
            let now = self.world.bodies.get(*h).map_or(*start, |b| pose_mat(b.position()));
            *o = now * start.inverse();
        }
        Some(out)
    }

    /// Everything loose to draw, as boxes: each one's matrix (scaled to its size) and colour.
    pub fn boxes(&self) -> Vec<(Mat4, [f32; 4])> {
        let mut out = Vec::with_capacity(self.bits.len() + self.props.len());
        let mut draw = |h: RigidBodyHandle, size: Vec3, color: [f32; 4]| {
            if let Some(b) = self.world.bodies.get(h) {
                out.push((pose_mat(b.position()) * Mat4::from_scale(size), color));
            }
        };
        for p in &self.props {
            draw(p.body, p.size, p.color);
        }
        for b in &self.bits {
            let fade = (1.0 - (b.age - BIT_LIFE + 0.4).max(0.0) / 0.4).clamp(0.0, 1.0);
            let color = match b.kind {
                BitKind::Shell => [0.95, 0.72, 0.32, 1.0],
                BitKind::Chip => [0.55, 0.52, 0.5, 1.0],
            };
            draw(b.body, b.size * fade.max(0.05), color);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use afterglow_game::Aabb;

    #[test]
    fn a_case_falls_and_comes_to_rest_on_the_ground() {
        let mut p = Physics::new(&[]);
        p.shell(Vec3::new(0.0, 0.0, 1.5), Vec3::Y, Vec3::ZERO, false);
        for _ in 0..120 {
            p.step(1.0 / 60.0);
        }
        let (m, _) = p.boxes()[0];
        let z = m.w_axis.z;
        assert!((0.0..0.05).contains(&z), "case at z {z}");
    }

    #[test]
    fn props_sit_on_low_boxes_and_a_shot_knocks_one_off() {
        let table = Aabb::new(Vec3::new(4.0, -1.0, 0.0), Vec3::new(6.0, 1.0, 0.9));
        let mut p = Physics::new(&[table]);
        assert_eq!(p.props.len(), 3, "a crate and two cans");
        for _ in 0..60 {
            p.step(1.0 / 60.0);
        }
        let crate_at = |p: &Physics| gv(p.world.bodies.get(p.props[0].body).unwrap().translation());
        let before = crate_at(&p);
        assert!(before.z > 0.9, "the crate rests on the table, z {}", before.z);
        p.shot(Vec3::new(0.0, before.y, before.z), before + Vec3::X * 2.0, false, 40.0);
        for _ in 0..90 {
            p.step(1.0 / 60.0);
        }
        let after = crate_at(&p);
        assert!(after.x > before.x + 0.3, "the crate was shoved along the shot: {before} -> {after}");
    }

    #[test]
    fn a_ragdoll_falls_down_in_one_piece() {
        let mut p = Physics::new(&[]);
        // A standing figure, parts stacked roughly as a body is.
        let at = |z: f32, y: f32| Vec3::new(0.0, y, z);
        let ends = [
            (at(1.0, 0.0), at(1.2, 0.0)),
            (at(1.2, 0.0), at(1.5, 0.0)),
            (at(1.55, 0.0), at(1.8, 0.0)),
            (at(1.45, 0.2), at(1.2, 0.25)),
            (at(1.2, 0.25), at(0.95, 0.25)),
            (at(1.45, -0.2), at(1.2, -0.25)),
            (at(1.2, -0.25), at(0.95, -0.25)),
            (at(0.95, 0.1), at(0.5, 0.1)),
            (at(0.5, 0.1), at(0.05, 0.1)),
            (at(0.95, -0.1), at(0.5, -0.1)),
            (at(0.5, -0.1), at(0.05, -0.1)),
        ];
        let parts = ends.map(|(a, b)| PartStart { frame: Mat4::from_translation(a), a, b });
        p.ragdoll(3, &parts, Vec3::ZERO, CHEST, at(1.35, 0.0), Vec3::new(30.0, 0.0, 0.0));
        for _ in 0..180 {
            p.step(1.0 / 60.0);
        }
        let moves = p.ragdoll_moves(3).unwrap();
        let head = moves[HEAD].transform_point3((ends[HEAD].0 + ends[HEAD].1) * 0.5);
        let pelvis = moves[0].transform_point3((ends[0].0 + ends[0].1) * 0.5);
        assert!(head.z < 0.5, "the body lies down, head at {head}");
        assert!(head.distance(pelvis) < 0.9, "and stays joined, head {head} pelvis {pelvis}");
        p.end_ragdoll(3);
        assert!(!p.has_ragdoll(3));
    }
}
