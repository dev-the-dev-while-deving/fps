//! What Afterglow draws with apex-render: the map, the players (Quaternius characters in team colours), the
//! first-person gun, and the camera.

pub mod map;
mod maps;
pub mod model;
pub mod physics;

use apex_render::{atmosphere, street, Atmosphere, Camera, Conditions, DrawItem, MeshId, Renderer, Scene, StyleDials, Weather};
use glam::{Mat4, Quat, Vec3};
pub use map::Map;
pub mod gait;
pub use model::{Adjust, Layer, Model};

pub const OPERATIVE_GLB: &[u8] = include_bytes!("../../../assets/models/operative.glb");
/// The five guns, in the game's weapon order (see `afterglow_game::combat::WEAPONS`), with how long each is
/// drawn, m, and whether to turn it end for end after [`barrel_forward`]'s guess (checked in the side views that
/// `cargo run -p afterglow-look --example gunprofile` draws).
/// The recon drone (the kit's flying enemy).
pub const DRONE_GLB: &[u8] = include_bytes!("../../../assets/models/Enemy_Flying.glb");

pub const GUNS: [(&[u8], f32, bool); 8] = [
    (include_bytes!("../../../assets/models/AR_1.glb"), 0.75, true),
    (include_bytes!("../../../assets/models/SMG_1.glb"), 0.6, true),
    (include_bytes!("../../../assets/models/Grenade_1.glb"), 0.72, false),
    (include_bytes!("../../../assets/models/Sniper_1.glb"), 1.0, false),
    (include_bytes!("../../../assets/models/Pistol_1.glb"), 0.32, false),
    (include_bytes!("../../../assets/models/AR_4.glb"), 0.8, true),
    (include_bytes!("../../../assets/models/Sniper_2.glb"), 0.9, false),
    (include_bytes!("../../../assets/models/Pistol_3.glb"), 0.36, false),
];
/// Cyberpunk Game Kit props by name, for [`map::Prop::kind`].
pub const PROPS: [(&str, &[u8]); 5] = [
    ("AC", include_bytes!("../../../assets/models/AC.glb")),
    ("AC_Stacked", include_bytes!("../../../assets/models/AC_Stacked.glb")),
    ("Lootbox", include_bytes!("../../../assets/models/Lootbox.glb")),
    ("Fence", include_bytes!("../../../assets/models/Fence.glb")),
    ("Pipe_1", include_bytes!("../../../assets/models/Pipe_1.glb")),
];

/// The match clock: just after sunrise.
pub const DAWN_HOUR: f32 = 6.4;

/// Team colours: cyan and magenta, the two neons of the look.
pub const TEAM_COLOURS: [[f32; 3]; 2] = [[0.2, 0.85, 1.0], [1.0, 0.25, 0.65]];

/// The operative's orange trim becomes the team's colour.
fn team_recolour(team: usize) -> impl Fn(&str, [f32; 3]) -> [f32; 3] {
    move |name, c| {
        let t = TEAM_COLOURS[team];
        match name {
            "Accent" | "Blade" | "Blade_Edge" => t,
            "Accent_Dark" => [t[0] * 0.45, t[1] * 0.45, t[2] * 0.45],
            _ => c,
        }
    }
}

/// The operative in a team's colours: the sword left out (players carry guns), the team trim lit.
pub fn operative(team: usize) -> Result<Model, String> {
    Model::from_glb_with(OPERATIVE_GLB, &team_recolour(team), &["Sword"], &[])
}

/// A player character: Quaternius Ultimate Modular Men and Women (CC0), wearing the operative's animations.
pub struct Character {
    pub name: &'static str,
    pub glb: &'static [u8],
    /// Materials that take the team colour and glow (visors, trim), and ones that take a dark shade of it.
    pub accent: &'static [&'static str],
    pub shade: &'static [&'static str],
    /// The stylised look's big shapes: armour and jackets in a bold team colour, and panels in clean off-white.
    pub primary: &'static [&'static str],
    pub light: &'static [&'static str],
}

pub const CHARACTERS: [Character; 4] = [
    Character { name: "Swat", glb: include_bytes!("../../../assets/models/Swat.glb"), accent: &["Visor"], shade: &["Swat_Black"], primary: &["Swat"], light: &[] },
    Character { name: "Soldier", glb: include_bytes!("../../../assets/models/Soldier.glb"), accent: &[], shade: &["Black"], primary: &["Swat"], light: &["Grey"] },
    Character {
        name: "Spacesuit",
        glb: include_bytes!("../../../assets/models/Spacesuit.glb"),
        accent: &["SciFi_Light_Accent"],
        shade: &["SciFi_MainDark", "Grey"],
        primary: &["SciFi_Main"],
        light: &["SciFi_Light"],
    },
    Character { name: "SciFi", glb: include_bytes!("../../../assets/models/SciFi.glb"), accent: &["LightBlue"], shade: &["Black"], primary: &["Blue"], light: &["Metal"] },
];

/// A character in a team's colours, animated with the operative's clips.
pub fn character(c: &Character, team: usize, anim: &Model) -> Result<Model, String> {
    let t = TEAM_COLOURS[team.min(1)];
    // Stylised, in the manner of hero shooters: a few clean blocks of bold colour that read at a distance (the
    // team's on the armour, off-white panels, charcoal under-suit), lit trim in the team colour.
    let recolour = |name: &str, col: [f32; 3]| {
        if c.accent.contains(&name) {
            t
        } else if c.primary.contains(&name) {
            [t[0] * 0.72 + 0.04, t[1] * 0.72 + 0.04, t[2] * 0.72 + 0.04]
        } else if c.light.contains(&name) {
            [0.78, 0.77, 0.74]
        } else if c.shade.contains(&name) {
            [0.07 + t[0] * 0.05, 0.07 + t[1] * 0.05, 0.08 + t[2] * 0.05]
        } else {
            // The kit's colours are dark for this light: lift them a little.
            [col[0] * 1.6 + 0.02, col[1] * 1.6 + 0.02, col[2] * 1.6 + 0.02]
        }
    };
    let mut m = Model::from_glb_with(c.glb, &recolour, &[], c.accent)?;
    m.borrow_clips(anim);
    m.borrow_clips_named(moves(), &|n| ual_bone(n));
    m.borrow_clips_named(moves2(), &|n| ual_bone(n));
    Ok(m)
}

/// Locomotion clips from Quaternius's Universal Animation Library (CC0), cut down to the node tree and the
/// clips the game plays (see LICENSES.md).
pub const MOVES_GLB: &[u8] = include_bytes!("../../../assets/models/UAL1_moves.glb");

fn moves() -> &'static Model {
    static M: std::sync::OnceLock<Model> = std::sync::OnceLock::new();
    M.get_or_init(|| Model::from_glb(MOVES_GLB).expect("UAL1_moves.glb loads"))
}

/// Slides, climbs and knockbacks from the second Universal Animation Library (CC0), cut down the same way.
pub const MOVES2_GLB: &[u8] = include_bytes!("../../../assets/models/UAL2_moves.glb");

fn moves2() -> &'static Model {
    static M: std::sync::OnceLock<Model> = std::sync::OnceLock::new();
    M.get_or_init(|| Model::from_glb(MOVES2_GLB).expect("UAL2_moves.glb loads"))
}

/// The Universal Animation Library's bone for each of the modular characters' bones.
fn ual_bone(name: &str) -> Option<&'static str> {
    Some(match name {
        "Hips" => "pelvis",
        "Abdomen" => "spine_01",
        "Torso" => "spine_02",
        "Chest" => "spine_03",
        "Neck" => "neck_01",
        "Head" => "Head",
        "Shoulder.L" => "clavicle_l",
        "UpperArm.L" => "upperarm_l",
        "LowerArm.L" => "lowerarm_l",
        "Hand.L" => "hand_l",
        "Shoulder.R" => "clavicle_r",
        "UpperArm.R" => "upperarm_r",
        "LowerArm.R" => "lowerarm_r",
        "Hand.R" => "hand_r",
        "UpperLeg.L" => "thigh_l",
        "LowerLeg.L" => "calf_l",
        "Foot.L" => "foot_l",
        "UpperLeg.R" => "thigh_r",
        "LowerLeg.R" => "calf_r",
        "Foot.R" => "foot_r",
        _ => return None,
    })
}

/// An animated model uploaded to the renderer: the model and one mesh per piece.
pub struct Rig {
    pub model: Model,
    pub meshes: Vec<MeshId>,
    /// The bone a held gun hangs on: its x axis runs along the barrel and its y axis is up.
    weapon: Option<usize>,
    /// The left arm (upper arm, forearm, hand), brought to the gun's front grip, and the right (gun) arm, which
    /// brings a long gun in to the shoulder.
    off_arm: Option<[usize; 3]>,
    gun_arm: Option<[usize; 3]>,
    /// For a ragdoll: each part's start and end node (see [`physics::PARTS`]), and the part each node moves with.
    parts: Option<[(usize, usize); 11]>,
    part_of: Vec<usize>,
    /// The bone the upper body leans from, and the hips (the legs turn with them).
    spine: Option<usize>,
    hips: Option<usize>,
    /// Pieces that move with a forearm (drawn alone as first-person arms), and where the eyes are at rest.
    arm_piece: Vec<bool>,
    eye: Vec3,
}

impl Rig {
    pub fn upload(r: &mut Renderer, device: &apex_render::wgpu::Device, model: Model) -> Self {
        let meshes = model.pieces.iter().map(|p| r.add_mesh(device, &p.mesh)).collect();
        let weapon = model.node("Weapon");
        let spine = ["Torso", "Chest", "Spine", "Spine1"].iter().find_map(|n| model.node(n));
        let off_arm = match (model.node("UpperArm.L"), model.node("LowerArm.L"), model.node("Hand.L")) {
            (Some(a), Some(b), Some(c)) => Some([a, b, c]),
            _ => None,
        };
        let gun_arm = match (model.node("UpperArm.R"), model.node("LowerArm.R"), model.node("Hand.R")) {
            (Some(a), Some(b), Some(c)) => Some([a, b, c]),
            _ => None,
        };
        // A head without an end bone ends at itself (its capsule is then stretched up from the neck).
        let found: Option<Vec<(usize, usize)>> =
            physics::PARTS.iter().map(|p| model.node(p.1).zip(model.node(p.2).or_else(|| (p.2 == "Head_end").then(|| model.node("Head")).flatten()))).collect();
        let parts = found.map(|v| std::array::from_fn(|i| v[i]));
        let part_of = (0..model.node_count())
            .map(|i| {
                let name = model.node_name(i);
                if name.starts_with("Foot.L") || name.starts_with("PT.L") {
                    return 8;
                }
                if name.starts_with("Foot.R") || name.starts_with("PT.R") {
                    return 10;
                }
                let mut n = Some(i);
                while let Some(k) = n {
                    if let Some(p) = physics::PARTS.iter().position(|p| p.1 == model.node_name(k)) {
                        return p;
                    }
                    n = model.parent(k);
                }
                0
            })
            .collect();
        let hips = ["Hips", "pelvis"].iter().find_map(|n| model.node(n));
        // Forearms and hands: the upper arms (and their shoulder armour) would crowd the bottom of the view.
        let shoulders: Vec<usize> = off_arm.iter().chain(gun_arm.iter()).map(|a| a[1]).collect();
        let arm_piece = model
            .pieces
            .iter()
            .map(|p| {
                let mut n = p.bone.map(|b| b.0);
                while let Some(k) = n {
                    if shoulders.contains(&k) {
                        return true;
                    }
                    n = model.parent(k);
                }
                false
            })
            .collect();
        let eye = model
            .node("Head")
            .map(|h| model.pose_with(None, 0.0, &[h]).1[0].w_axis.truncate() + Vec3::new(0.1, 0.0, 0.08))
            .unwrap_or(Vec3::new(0.1, 0.0, 1.62));
        Self { model, meshes, weapon, off_arm, gun_arm, parts, part_of, spine, hips, arm_piece, eye }
    }

    /// Draw items for this model's arms alone, seen from its own eyes at `eye` looking along `look`, holding a gun
    /// whose grip hand frame is `hand` (as [`model::held_frame`] gives it) with the other hand at `off` (both in
    /// the world): the player's own arms on their gun.
    pub fn arm_items(&self, eye: Vec3, look: Quat, hand: Mat4, off: Vec3, out: &mut Vec<DrawItem>) {
        let (Some(gun_arm), Some(off_arm), Some(weapon)) = (self.gun_arm, self.off_arm, self.weapon) else {
            return;
        };
        // A first-person view brings the shoulders forward and in a little and draws the arms a touch small, as
        // games do, so the hands reach a gun held where it looks right on screen.
        let at_eye = self.eye + Vec3::new(-FP_SHOULDERS.0, FP_SHOULDERS.1, FP_SHOULDERS.2);
        let place = Mat4::from_rotation_translation(look, eye) * Mat4::from_scale(Vec3::splat(FP_SCALE)) * Mat4::from_translation(-at_eye);
        let back = place.inverse();
        let turn = look.inverse();
        // From the rest pose, square to the view.
        let layers = [Layer::new(None, 0.0, 0.0)];
        // The gun hand turned so its gun bone sits as the drawn gun does; the other hand its mirror image, a hand
        // on a fore grip.
        let held = turn * hand.to_scale_rotation_translation().1;
        let gun_turn = held * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let rest = self.model.turns(&[Layer::new(None, 0.0, 0.0)]);
        let mirror = |q: Quat| Quat::from_xyzw(-q.x, q.y, -q.z, q.w);
        let (hr, hl) = (rest[gun_arm[2]], rest[off_arm[2]]);
        let fix = mirror(hr).inverse() * hl;
        let gun_reach = model::Reach {
            arm: gun_arm,
            target: back.transform_point3(hand.w_axis.truncate()),
            pole: Vec3::new(-0.3, -1.0, -1.0),
            orient: Some((weapon, gun_turn)),
        };
        let off_turn = mirror(gun_turn * self.weapon_in_hand(&layers, gun_arm[2], weapon).inverse()) * fix;
        let off_reach =
            model::Reach { arm: off_arm, target: back.transform_point3(off), pole: Vec3::new(-0.3, 1.0, -1.0), orient: Some((off_arm[2], off_turn)) };
        let (pieces, frames) = self.model.pose_reaching_with(&layers, &[gun_reach, off_reach], &[weapon, gun_arm[2], off_arm[2], off_arm[0], gun_arm[0]]);
        for (((m, mesh), piece), arm) in pieces.into_iter().zip(&self.meshes).zip(&self.model.pieces).zip(&self.arm_piece) {
            if *arm {
                let color = if piece.glow { [1.0, 1.0, 1.0, 0.45] } else { SUIT_FINISH };
                out.push(DrawItem { mesh: *mesh, model: place * m, color });
            }
        }
    }

    /// How a gun bone is turned relative to the hand that holds it.
    fn weapon_in_hand(&self, layers: &[Layer], hand: usize, weapon: usize) -> Quat {
        let t = self.model.turns(layers);
        t[hand].inverse() * t[weapon]
    }

    /// The layers with a clip that plays once (dying) stopped on its last frame instead of looping.
    fn held_layers(&self, layers: &[Layer], hold: bool) -> Vec<Layer> {
        layers
            .iter()
            .map(|l| match (hold, l.clip.and_then(|c| self.model.clips.get(c))) {
                (true, Some(c)) => Layer { time: l.time.min(c.duration - 1e-3), ..*l },
                _ => *l,
            })
            .collect()
    }

    /// Where this model's ragdoll parts are, placed at `at` facing `yaw` in the blend `layers`.
    pub fn ragdoll_start(&self, at: Vec3, yaw: f32, layers: &[Layer], hold: bool) -> Option<[physics::PartStart; 11]> {
        let parts = self.parts?;
        let layers = self.held_layers(layers, hold);
        let place = Mat4::from_rotation_translation(Quat::from_rotation_z(yaw), at);
        let nodes: Vec<usize> = parts.iter().flat_map(|&(a, b)| [a, b]).collect();
        let (_, frames) = self.model.pose_blend(&layers, &nodes);
        Some(std::array::from_fn(|i| {
            let (fa, fb) = (place * frames[2 * i], place * frames[2 * i + 1]);
            let a = fa.w_axis.truncate();
            let mut b = fb.w_axis.truncate();
            // The forearms end at the hand bone: reach a little past it for the palm. A head with no end bone
            // goes a head's height up.
            if physics::PARTS[i].2.starts_with("Hand.") {
                b = a + (b - a) * 1.25;
            }
            if b.distance(a) < 0.05 {
                b = a + Vec3::Z * 0.24;
            }
            physics::PartStart { frame: fa, a, b }
        }))
    }

    /// Draw items for this model lying as a ragdoll: posed as it was when it fell (`clip` at `time`), each part
    /// then moved by `moves` (see [`physics::Physics::ragdoll_moves`]). Returns where its gun went.
    pub fn ragdoll_items(&self, at: Vec3, yaw: f32, layers: &[Layer], hold: bool, moves: &[Mat4; 11], out: &mut Vec<DrawItem>) -> Option<Mat4> {
        let layers = self.held_layers(layers, hold);
        let place = Mat4::from_rotation_translation(Quat::from_rotation_z(yaw), at);
        let nodes: Vec<usize> = self.weapon.into_iter().collect();
        let (pieces, held) = self.model.pose_blend(&layers, &nodes);
        for ((m, mesh), piece) in pieces.into_iter().zip(&self.meshes).zip(&self.model.pieces) {
            let part = piece.bone.map_or(0, |(b, _)| self.part_of.get(b).copied().unwrap_or(0));
            let color = if piece.glow { [1.0, 1.0, 1.0, 0.45] } else { SUIT_FINISH };
            out.push(DrawItem { mesh: *mesh, model: moves[part] * place * m, color });
        }
        let part = self.weapon.map_or(6, |w| self.part_of.get(w).copied().unwrap_or(6));
        held.first().map(|&m| moves[part] * place * model::held_frame(m))
    }

    /// Draw items for this model placed at `at` facing `yaw`, playing `clip` at `time`. Returns where a held
    /// gun goes (barrel along +x, up +z), if the model has a hand for one. With `grip` (a point in that frame, and
    /// for a long gun how far ahead of the shoulder the gun hand goes) the other hand holds the gun there too.
    #[allow(clippy::too_many_arguments)]
    pub fn items(
        &self,
        at: Vec3,
        yaw: f32,
        clip: Option<usize>,
        time: f32,
        hold: bool,
        grip: Option<(Vec3, Option<f32>)>,
        out: &mut Vec<DrawItem>,
    ) -> Option<Mat4> {
        self.items_posed(at, yaw, &[Layer::new(clip, time, 1.0)], hold, grip, Adjust::default(), out)
    }

    /// [`Rig::items`] for a blend of clips, with the body turned and tipped by `adjust`.
    #[allow(clippy::too_many_arguments)]
    pub fn items_posed(
        &self,
        at: Vec3,
        yaw: f32,
        layers: &[Layer],
        hold: bool,
        grip: Option<(Vec3, Option<f32>)>,
        adjust: Adjust,
        out: &mut Vec<DrawItem>,
    ) -> Option<Mat4> {
        let layers = self.held_layers(layers, hold);
        // The kit's characters face +x once turned into game axes, the same way the game's yaw 0 faces.
        let place = Mat4::from_rotation_translation(Quat::from_rotation_z(yaw), at);
        let (pieces, held) = match (self.weapon, self.off_arm, grip) {
            (Some(w), Some(arm), Some((grip, ahead))) if !hold => {
                let shoulder = self.gun_arm.zip(ahead);
                let (pieces, held) = self.model.pose_two_hands(&layers, w, arm, grip, shoulder, self.spine.map(|sp| (sp, self.hips, adjust)));
                (pieces, Some(held))
            }
            _ => {
                let nodes: Vec<usize> = self.weapon.into_iter().collect();
                let (pieces, held) = self.model.pose_blend(&layers, &nodes);
                // The bone carries the armature's scale: keep only where it is and which way it points.
                (pieces, held.first().map(|&m| model::held_frame(m)))
            }
        };
        for ((m, mesh), piece) in pieces.into_iter().zip(&self.meshes).zip(&self.model.pieces) {
            let color = if piece.glow { [1.0, 1.0, 1.0, 0.45] } else { SUIT_FINISH };
            out.push(DrawItem { mesh: *mesh, model: place * m, color });
        }
        held.map(|m| place * m)
    }
}

/// The gun pack comes in toy-like white and orange: turn its neutrals into gunmetal (white bodies become a
/// mid steel, darker parts near-black polymer) and keep its saturated colours as small accents, a touch deeper.
fn refinish(mesh: &mut apex_render::mesh::MeshData) {
    for v in &mut mesh.vertices {
        let [r, g, b] = v.color;
        let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
        let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        if hi - lo > 0.25 {
            v.color = [r * 0.85, g * 0.8, b * 0.8];
        } else {
            let k = 0.07 + 0.36 * lum * lum;
            v.color = [k * 0.95, k, k * 1.08];
        }
    }
}

/// Guns are drawn as glossy enamel (the renderer's clear-coat material) so they catch the sun and the neon.
/// How far first-person shoulders sit ahead of, left of and above where the body's own would be, metres.
const FP_SHOULDERS: (f32, f32, f32) = (0.42, 0.06, -0.02);
/// How big first-person arms are drawn.
const FP_SCALE: f32 = 1.0;

/// How far a full lean rolls the upper body, radians.
pub const LEAN_ROLL: f32 = 0.42;

const GUN_FINISH: [f32; 4] = [1.0, 1.0, 1.0, 4.0];
/// Characters too: their suits and armour read as coated rather than chalky.
const SUIT_FINISH: [f32; 4] = [1.0, 1.0, 1.0, 4.0];

/// Another player as the renderer needs them.
#[derive(Clone, Copy, Debug, Default)]
pub struct Figure {
    pub team: usize,
    /// Feet.
    pub at: Vec3,
    pub yaw: f32,
    /// Which of [`CHARACTERS`] they are.
    pub body: usize,
    /// Animation by name (see the operative's clips), and how far into it.
    pub clip: &'static str,
    pub time: f32,
    /// Play the clip once and stay on its last frame (dying), rather than looping.
    pub hold: bool,
    /// The gun in their hands (an index into [`GUNS`]).
    pub weapon: usize,
    /// How far over they lean, -1 (left) to 1 (right).
    pub lean: f32,
    /// Other clips blended in (name, time, weight); `clip` takes what weight is left of 1.
    pub blend: [(&'static str, f32, f32); 8],
    /// The legs turned towards where they run (radians left of the aim), the aim's pitch, and a hit's flinch.
    pub hips_yaw: f32,
    pub pitch: f32,
    pub flinch: f32,
}

impl Figure {
    /// The figure's clips as layers of `model`.
    pub fn layers(&self, model: &Model) -> Vec<Layer> {
        let rest: f32 = self.blend.iter().map(|b| b.2.max(0.0)).sum();
        let mut v = vec![Layer::new(model.clip(self.clip), self.time, (1.0 - rest).max(0.0))];
        v.extend(self.blend.iter().filter(|b| b.2 > 1e-3).map(|b| Layer::new(model.clip(b.0), b.1, b.2)));
        v
    }

    /// The turns laid over its clips.
    pub fn adjust(&self) -> Adjust {
        Adjust { hips_yaw: self.hips_yaw, pitch: self.pitch, roll: -self.lean * LEAN_ROLL, flinch: self.flinch }
    }
}

/// A short-lived effect of the fighting, `age` seconds old.
#[derive(Clone, Copy, Debug)]
pub enum Effect {
    /// A bullet's streak from the gun to where it struck.
    Tracer { from: Vec3, to: Vec3, team: usize, age: f32 },
    /// Sparks where a shot hit a wall or the ground, or a body (`blood`).
    Impact { at: Vec3, blood: bool, age: f32 },
    /// A flash at a third-person gun's muzzle.
    Flash { at: Vec3, age: f32 },
    /// A sun-strike landing: a burst of light and fire.
    Blast { at: Vec3, age: f32 },
    /// A spent case thrown from the held gun: where it left, its velocity, and its spin.
    Shell { from: Vec3, vel: Vec3, age: f32 },
    /// A bullet mark left on a wall or the ground.
    Mark { at: Vec3, age: f32 },
}

/// How long effects last, s.
pub const TRACER_LIFE: f32 = 0.06;
pub const IMPACT_LIFE: f32 = 0.18;
pub const FLASH_LIFE: f32 = 0.05;
pub const BLAST_LIFE: f32 = 0.9;
pub const SHELL_LIFE: f32 = 0.6;
pub const MARK_LIFE: f32 = 10.0;
/// A sun-strike's reach, m (drawn as a ring where it will land).
pub const STRIKE_RING: f32 = 8.0;

/// The first-person view this frame.
#[derive(Clone, Debug, Default)]
pub struct View {
    pub eye: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    /// Seconds since the start, for clouds, neon and the gun's sway.
    pub time: f32,
    /// How far the player has walked, m, for the head and gun bob, and how fast they move now (0 to 1 of a sprint).
    pub stride: f32,
    pub pace: f32,
    pub figures: Vec<Figure>,
    pub effects: Vec<Effect>,
    /// The held gun: how hard it is kicking back from the last shot (0 to 1), whether its muzzle flashes this
    /// frame, and how far through a reload it is (0 when not reloading).
    pub kick: f32,
    pub flash: bool,
    pub reload: f32,
    /// Hide the held gun (dead, or looking down a scope).
    pub no_gun: bool,
    /// The held gun (an index into [`GUNS`]), and how far the view is zoomed in (1 = not at all).
    pub weapon: usize,
    pub zoom: f32,
    /// Recon drones in the sky, and sun-strikes on their way down (where, and seconds until they land).
    pub drones: Vec<Vec3>,
    pub strikes: Vec<(Vec3, f32)>,
    /// Camera feel: roll (strafe and wall-run lean, radians), field of view scale (above 1 is wider, 0 means
    /// 1), how far into aiming down the sights (0 to 1), how far the gun trails the view (yaw, pitch radians),
    /// and how hard it dips from a landing (0 to 1).
    pub roll: f32,
    pub fov: f32,
    /// Fighters lying as ragdolls: how they stood when they fell, and how each part has moved since.
    pub ragdolls: Vec<(Figure, [Mat4; 11])>,
    /// The held gun's sight: 0 iron sights, 1 red dot, 2 holographic, 3 and 4 scopes.
    pub optic: u8,
    /// Loose things from the physics: each one's matrix (scaled to its size) and colour, drawn as a box.
    pub loose: Vec<(Mat4, [f32; 4])>,
    pub aim: f32,
    pub lag: (f32, f32),
    pub land: f32,
    /// Breach: the two sites (middles on the ground, and their radius), and the charge when it lies or is planted
    /// somewhere (where, planted or not, and seconds of fuse left).
    pub sites: Vec<Vec3>,
    pub site_radius: f32,
    pub charge: Option<(Vec3, bool, f32)>,
    /// Breach kits: smoke clouds (middle, seconds left), light walls (box, side 0 ours / 1 theirs, seconds left),
    /// recon darts (where, side), and things in flight.
    pub clouds: Vec<(Vec3, f32)>,
    pub walls: Vec<(afterglow_game::Aabb, usize, f32)>,
    pub darts: Vec<(Vec3, usize)>,
    pub throws: Vec<Vec3>,
    /// The viewer's own body (a [`CHARACTERS`] index) and team, for their arms on the gun.
    pub arms: Option<(usize, usize)>,
}

/// Everything loaded for drawing a match.
pub struct Look {
    pub map: Map,
    /// Each character in each team's colours.
    pub characters: Vec<[Rig; 2]>,
    /// Each gun's mesh and its placement in its own frame: barrel along +x, middle at the origin.
    guns: Vec<(MeshId, Mat4)>,
    /// How high each gun's top is above its middle, in its own frame (where a sight sits).
    gun_tops: Vec<f32>,
    /// Each kit prop's mesh and bounds, by name.
    props: Vec<(&'static str, MeshId, Vec3, Vec3)>,
    static_items: Vec<DrawItem>,
    boxes: MeshId,
    /// The recon drone, and the matrix that sizes and centres it.
    drone: (MeshId, Mat4),
}

impl Look {
    /// Where figure `f`'s ragdoll parts are as it stands now.
    pub fn ragdoll_start(&self, f: &Figure) -> Option<[physics::PartStart; 11]> {
        let rig = &self.characters[f.body % self.characters.len()][f.team.min(1)];
        rig.ragdoll_start(f.at, f.yaw, &f.layers(&rig.model), f.hold)
    }

    /// Load everything and build the map called `map` (one of [`map::MAPS`]).
    pub fn new(r: &mut Renderer, device: &apex_render::wgpu::Device, map: &str) -> Result<Look, String> {
        let boxes = r.box_mesh();
        let anim = operative(0)?;
        let mut characters = Vec::new();
        for c in &CHARACTERS {
            characters.push([Rig::upload(r, device, character(c, 0, &anim)?), Rig::upload(r, device, character(c, 1, &anim)?)]);
        }
        let mut guns = Vec::new();
        let mut gun_tops = Vec::new();
        for (bytes, len, turn) in GUNS {
            let m = Model::from_glb(bytes)?;
            let fix = gun_frame(&m, len, turn);
            let mut mesh = m.merged();
            refinish(&mut mesh);
            let top = mesh.vertices.iter().map(|v| fix.transform_point3(Vec3::from(v.pos)).z).fold(0.0f32, f32::max);
            gun_tops.push(top);
            guns.push((r.add_mesh(device, &mesh), fix));
        }
        let mut props = Vec::new();
        for (name, bytes) in PROPS {
            let model = Model::from_glb(bytes)?;
            props.push((name, r.add_mesh(device, &model.merged()), model.min, model.max));
        }
        let d = Model::from_glb(DRONE_GLB)?;
        let size = (d.max - d.min).max_element().max(1e-3);
        let drone = (r.add_mesh(device, &d.merged()), Mat4::from_scale(Vec3::splat(1.6 / size)) * Mat4::from_translation(-(d.min + d.max) * 0.5));
        let mut look = Look { map: map::build("", boxes), characters, guns, gun_tops, props, static_items: vec![], boxes, drone };
        look.set_map(map);
        Ok(look)
    }

    /// Switch to another map (one of [`map::MAPS`]; an unknown name gives the first).
    pub fn set_map(&mut self, name: &str) {
        let mut map = map::build(name, self.boxes);
        let mut static_items = std::mem::take(&mut map.items);
        for &(name, mesh, lo, hi) in &self.props {
            for p in map.props.iter().filter(|p| p.kind == name) {
                let m = Mat4::from_scale_rotation_translation(Vec3::splat(p.scale), Quat::from_rotation_z(p.yaw), p.at);
                static_items.push(DrawItem { mesh, model: m, color: [1.0; 4] });
                // Props are solid: their rotated bounds.
                let unit = m * Mat4::from_scale_rotation_translation(hi - lo, Quat::IDENTITY, (lo + hi) * 0.5);
                map.world.boxes.push(map::aabb_of(&unit));
            }
        }
        self.map = map;
        self.static_items = static_items;
    }

    /// The game's look: dawn over the city. apex-garage's Sunset preset (a warm-to-indigo palette) with the
    /// clock just after sunrise, so a low golden sun rakes down the street while the neon and the last
    /// streetlights still burn.
    pub fn style() -> (StyleDials, Atmosphere) {
        Self::style_at(DAWN_HOUR)
    }

    /// The look at another hour, for checking how the light changes.
    pub fn style_at(hour: f32) -> (StyleDials, Atmosphere) {
        let (mut s, a) = atmosphere::apply(&StyleDials::preset("sunset").unwrap_or_default(), &Conditions::new(Some(hour), Weather::Clear));
        s.fov_deg = 74.0;
        if (5.0..8.0).contains(&hour) {
            // Dawn: let the low sun look down the avenue (it runs along x) rather than across it, a little higher
            // than the true clock would put it, and lift the shade, so the street is lit gold instead of lying
            // in the buildings' shadow.
            s.sun_azimuth_deg = 22.0;
            s.sun_elevation_deg = s.sun_elevation_deg.max(12.0);
            s.ambient = s.ambient.max(0.58);
        }
        // A first-person camera turns fast: light trails and streaks are for cars.
        s.trails = 0.0;
        (s, a)
    }

    /// The high-fidelity look: the same dawn, drawn at full resolution in full colour with smooth light, so the
    /// screen-space reflections, occlusion, bloom and tone map carry the picture instead of a palette.
    pub fn style_hd() -> StyleDials {
        let (mut s, _) = Self::style();
        s.pixel_size = 1;
        s.palette.clear();
        s.light_steps = 0;
        s.dither = 0.0;
        s.outline_strength = 0.28;
        s.saturation = 1.08;
        s.contrast = 1.06;
        s.grain = 0.04;
        s.vignette = 0.3;
        s
    }

    pub fn scene(&self, v: &View, atmo: Atmosphere) -> Scene {
        let mut items = self.static_items.clone();
        for f in &v.figures {
            let rig = &self.characters[f.body % self.characters.len()][f.team.min(1)];
            let w = f.weapon.min(self.guns.len() - 1);
            if let Some(hand) = rig.items_posed(f.at, f.yaw, &f.layers(&rig.model), f.hold, Some(off_hand(w)), f.adjust(), &mut items) {
                let gun = hand * HAND_TO_GUN;
                let (mesh, fix) = self.guns[w];
                items.push(DrawItem { mesh, model: gun * fix, color: GUN_FINISH });
            }
        }

        for (f, moves) in &v.ragdolls {
            let rig = &self.characters[f.body % self.characters.len()][f.team.min(1)];
            let w = f.weapon.min(self.guns.len() - 1);
            if let Some(held) = rig.ragdoll_items(f.at, f.yaw, &f.layers(&rig.model), f.hold, moves, &mut items) {
                let (mesh, fix) = self.guns[w];
                items.push(DrawItem { mesh, model: held * HAND_TO_GUN * fix, color: GUN_FINISH });
            }
        }
        for &(model, color) in &v.loose {
            items.push(DrawItem { mesh: self.boxes, model, color });
        }

        // Head bob.
        let bob = (v.stride * std::f32::consts::PI / 1.1).sin() * 0.035 * v.pace;
        let sway = (v.stride * std::f32::consts::PI / 2.2).sin() * 0.03 * v.pace;
        let eye = v.eye + Vec3::Z * bob;
        let look = Quat::from_rotation_z(v.yaw) * Quat::from_rotation_y(-v.pitch);
        let dir = look * Vec3::X;
        let fov = if v.fov > 0.0 { v.fov } else { 1.0 };
        let camera = Camera { eye, target: eye + dir, near: 0.04, far: 700.0, fov_scale: fov / v.zoom.max(1.0), roll: v.roll };

        // The rifle: right of and below the eye, swaying with the stride and breathing when still, kicking back
        // when it fires and dipping out of view to reload.
        // Aiming down the sights brings it in to the middle and steadies it; turning leaves it trailing a
        // little behind; a landing pushes it down.
        let aim = v.aim.clamp(0.0, 1.0);
        let loose = 1.0 - 0.8 * aim;
        let breathe = (v.time * 1.6).sin() * 0.004 * loose;
        let dip = (v.reload * std::f32::consts::PI).sin();
        let (lag_yaw, lag_pitch) = (v.lag.0.clamp(-0.2, 0.2), v.lag.1.clamp(-0.2, 0.2));
        // Aimed, the sight (or the top of the gun, for iron sights) lines up with the middle of the view.
        let wi = v.weapon.min(self.guns.len() - 1);
        let sight = self.gun_tops[wi] + if v.optic == 0 { 0.0 } else { SIGHT_HIGH };
        let aimed_height = -0.8 * sight - 0.004;
        let side = -0.15 + 0.15 * aim + sway * loose + lag_yaw * 0.25;
        let height = -0.17 + (aimed_height + 0.17) * aim + breathe - bob * 0.5 * loose - 0.12 * dip + lag_pitch * 0.2 - 0.05 * v.land;
        let grip = Mat4::from_rotation_translation(look, eye)
            * Mat4::from_translation(Vec3::new(0.52 - 0.14 * aim - 0.07 * v.kick, side, height))
            * Mat4::from_rotation_z(0.05 * (1.0 - aim) + lag_yaw * 0.7)
            * Mat4::from_rotation_y(-0.1 * v.kick - 0.5 * dip - lag_pitch * 0.6 + 0.08 * v.land)
            * Mat4::from_rotation_x(0.6 * dip - lag_yaw * 0.5)
            * Mat4::from_scale(Vec3::splat(0.8));
        if !v.no_gun {
            let (mesh, fix) = self.guns[wi];
            items.push(DrawItem { mesh, model: grip * fix, color: GUN_FINISH });
            if let Some((body, team)) = v.arms {
                // The hands: the grip hand where a third-person figure's would be on this gun, the other on its
                // front grip (or cupping the pistol hand). Aimed down the sights they drop out of view, so nothing pokes up
                // beside the sight.
                let rig = &self.characters[body % self.characters.len()][team.min(1)];
                let hand = grip * HAND_TO_GUN.inverse();
                let len = GUNS[wi].1;
                let near = if len < 0.45 { off_hand(wi).0 } else { HAND_TO_GUN.transform_point3(Vec3::new(len * 0.13, 0.0, -0.035)) };
                let off = hand.transform_point3(near);
                if aim < 0.5 {
                    rig.arm_items(eye, look, hand, off, &mut items);
                }
            }
            if v.optic == 1 || v.optic == 2 {
                sight_items(self.boxes, grip, self.gun_tops[wi], GUNS[wi].1, v.optic, &mut items);
            }
            if v.flash {
                let reach = GUNS[v.weapon.min(GUNS.len() - 1)].1 * 0.56;
                let muzzle = grip * Vec3::new(reach, 0.0, 0.03).extend(1.0);
                flash(self.boxes, muzzle.truncate(), 0.09, v.time, &mut items);
            }
        }
        for e in &v.effects {
            match *e {
                Effect::Tracer { from, to, team, age } => {
                    let d = to - from;
                    let len = d.length();
                    if len < 0.5 {
                        continue;
                    }
                    // A short bright streak that travels from gun to target over its life.
                    let k = (age / TRACER_LIFE).clamp(0.0, 1.0);
                    let streak = len.min(6.0);
                    let mid = from + d * (streak * 0.5 + (len - streak) * k) / len;
                    let rot = Quat::from_rotation_arc(Vec3::X, d / len);
                    let c = TEAM_COLOURS[team.min(1)];
                    let glow = [0.6 + c[0] * 0.4, 0.6 + c[1] * 0.4, 0.6 + c[2] * 0.4, 0.0];
                    items.push(DrawItem {
                        mesh: self.boxes,
                        model: Mat4::from_scale_rotation_translation(Vec3::new(streak, 0.045, 0.045), rot, mid),
                        color: glow,
                    });
                }
                Effect::Impact { at, blood, age } => {
                    let k = (age / IMPACT_LIFE).clamp(0.0, 1.0);
                    let size = 0.12 * (1.0 - k) + 0.02;
                    let color = if blood { [1.0, 0.15, 0.3, 0.0] } else { [1.0, 0.75, 0.4, 0.0] };
                    for n in 0..3 {
                        let a = n as f32 * 2.1 + at.x * 7.0;
                        let off = Vec3::new(a.cos(), a.sin(), 0.8) * (0.25 * k);
                        items.push(DrawItem {
                            mesh: self.boxes,
                            model: Mat4::from_scale_rotation_translation(Vec3::splat(size), Quat::from_rotation_z(a), at + off),
                            color,
                        });
                    }
                }
                Effect::Shell { from, vel, age } => {
                    if age < SHELL_LIFE {
                        let at = from + vel * age - Vec3::Z * (0.5 * 9.8 * age * age);
                        let spin = Quat::from_rotation_z(age * 30.0) * Quat::from_rotation_x(age * 22.0);
                        items.push(DrawItem {
                            mesh: self.boxes,
                            model: Mat4::from_scale_rotation_translation(Vec3::new(0.028, 0.011, 0.011), spin, at),
                            color: [0.95, 0.7, 0.3, 1.0],
                        });
                    }
                }
                Effect::Mark { at, age } => {
                    if age < MARK_LIFE {
                        let fade = 1.0 - (age / MARK_LIFE).powi(4);
                        let size = 0.07 * fade + 0.01;
                        items.push(DrawItem {
                            mesh: self.boxes,
                            model: Mat4::from_scale_rotation_translation(Vec3::splat(size), Quat::from_rotation_z(at.x * 5.0 + at.y * 3.0), at),
                            color: [0.04, 0.035, 0.04, 1.0],
                        });
                    }
                }
                Effect::Flash { at, age } => {
                    if age < FLASH_LIFE {
                        flash(self.boxes, at, 0.16, v.time + at.x, &mut items);
                    }
                }
                Effect::Blast { at, age } => {
                    // A white-hot column that fades to embers, and fire bursting outwards along the ground.
                    let k = (age / BLAST_LIFE).clamp(0.0, 1.0);
                    let fade = 1.0 - k;
                    let column = 1.2 * fade + 0.1;
                    items.push(DrawItem {
                        mesh: self.boxes,
                        model: Mat4::from_scale_rotation_translation(Vec3::new(column, column, 40.0), Quat::IDENTITY, at + Vec3::Z * 20.0),
                        color: [1.0, 0.9 - 0.4 * k, 0.6 - 0.4 * k, 0.0],
                    });
                    for n in 0..14 {
                        let a = n as f32 * 0.449 + at.y;
                        let r = STRIKE_RING * (0.25 + 0.75 * k.sqrt()) * (0.6 + 0.4 * ((n * 7 % 5) as f32 / 4.0));
                        let size = 0.9 * fade + 0.15;
                        items.push(DrawItem {
                            mesh: self.boxes,
                            model: Mat4::from_scale_rotation_translation(
                                Vec3::splat(size),
                                Quat::from_rotation_z(a * 3.0),
                                at + Vec3::new(a.cos() * r, a.sin() * r, 0.4 + 1.2 * fade),
                            ),
                            color: [1.0, 0.55 + 0.3 * fade, 0.2, 0.0],
                        });
                    }
                }
            }
        }
        // Breach sites: a ring of light on the ground, letter posts at its edge, and a soft column overhead.
        for (k, &c) in v.sites.iter().enumerate() {
            let r = v.site_radius;
            let col = if k == 0 { [1.0, 0.62, 0.3, 0.0] } else { [0.25, 0.85, 1.0, 0.0] };
            let segs = 36;
            for n in 0..segs {
                let a = n as f32 / segs as f32 * std::f32::consts::TAU;
                let p = c + Vec3::new(a.cos() * r, a.sin() * r, 0.03);
                let dash = if n % 2 == 0 { 0.75 } else { 0.35 };
                items.push(DrawItem {
                    mesh: self.boxes,
                    model: Mat4::from_scale_rotation_translation(
                        Vec3::new(r * 0.17 * dash, 0.09, 0.025),
                        Quat::from_rotation_z(a + std::f32::consts::FRAC_PI_2),
                        p,
                    ),
                    color: [col[0] * 0.9, col[1] * 0.9, col[2] * 0.9, 0.0],
                });
            }
            // A post with a lit cap: one for A, two for B, so the sites read apart at a glance.
            for post in 0..=k {
                let p = c + Vec3::new(0.0, (post as f32 - k as f32 * 0.5) * 0.5, 0.0) + Vec3::new(r * 0.92, 0.0, 0.0);
                items.push(DrawItem {
                    mesh: self.boxes,
                    model: Mat4::from_scale_rotation_translation(Vec3::new(0.12, 0.12, 1.4), Quat::IDENTITY, p + Vec3::Z * 0.7),
                    color: [0.12, 0.12, 0.14, 1.0],
                });
                items.push(DrawItem {
                    mesh: self.boxes,
                    model: Mat4::from_scale_rotation_translation(Vec3::new(0.16, 0.16, 0.18), Quat::IDENTITY, p + Vec3::Z * 1.45),
                    color: col,
                });
            }
        }
        if let Some((at, planted, left)) = v.charge {
            // The charge: a squat dark case with a light strip that blinks, faster as the fuse runs down.
            let rate = if planted { 1.2 + 9.0 * (1.0 - (left / 40.0).clamp(0.0, 1.0)) } else { 0.8 };
            let on = (v.time * rate * std::f32::consts::TAU).sin() > 0.0;
            items.push(DrawItem {
                mesh: self.boxes,
                model: Mat4::from_scale_rotation_translation(Vec3::new(0.42, 0.3, 0.2), Quat::from_rotation_z(0.4), at + Vec3::Z * 0.1),
                color: [0.1, 0.1, 0.12, 4.0],
            });
            let glow = if on { [1.0, 0.25, 0.2, 0.0] } else { [0.3, 0.06, 0.05, 0.0] };
            items.push(DrawItem {
                mesh: self.boxes,
                model: Mat4::from_scale_rotation_translation(Vec3::new(0.3, 0.06, 0.03), Quat::from_rotation_z(0.4), at + Vec3::Z * 0.215),
                color: glow,
            });
            if planted && on {
                items.push(DrawItem {
                    mesh: self.boxes,
                    model: Mat4::from_scale_rotation_translation(Vec3::new(0.05, 0.05, 2.5), Quat::IDENTITY, at + Vec3::Z * 1.4),
                    color: [1.0, 0.3, 0.2, 0.0],
                });
            }
        }
        // Smoke: a dense cluster of slowly turning puffs that grows in, then thins out at the end.
        for (n, &(at, left)) in v.clouds.iter().enumerate() {
            let grow = ((afterglow_game::combat::SMOKE_TIME - left) / 0.6).clamp(0.0, 1.0);
            let fade = (left / 1.2).clamp(0.0, 1.0);
            let r = afterglow_game::combat::SMOKE_RADIUS * (0.35 + 0.65 * grow);
            for k in 0..120u32 {
                let h = |m: u32| ((k.wrapping_mul(2654435761).wrapping_add(m.wrapping_mul(40503)).wrapping_add(n as u32 * 977)) % 10007) as f32 / 10007.0;
                let (u, w, q) = (h(1), h(2), h(3));
                let theta = u * std::f32::consts::TAU;
                let z = w * 2.0 - 1.0;
                let ring = (1.0 - z * z).sqrt();
                let dir = Vec3::new(ring * theta.cos(), ring * theta.sin(), z * 0.75);
                let p = at + dir * r * q.cbrt() * 0.86;
                let size = (0.9 + 0.9 * h(4)) * (0.5 + 0.5 * grow) * (0.4 + 0.6 * fade);
                let shade = 0.34 + 0.12 * h(5) + 0.08 * dir.z;
                let spin = Quat::from_rotation_z(v.time * 0.15 * (h(6) - 0.5) + u * 6.0) * Quat::from_rotation_x(w * 3.0);
                items.push(DrawItem {
                    mesh: self.boxes,
                    model: Mat4::from_scale_rotation_translation(Vec3::splat(size), spin, p.max(Vec3::new(f32::MIN, f32::MIN, size * 0.3))),
                    color: [shade * 1.02, shade * 0.9, shade * 1.15, 1.0],
                });
            }
        }
        // Light walls: a dark glassy slab edged and banded in its team's colour, flickering as it runs out.
        for &(b, side, left) in &v.walls {
            let size = b.max - b.min;
            let mid = (b.min + b.max) * 0.5;
            let col = if side == 0 { [0.3, 0.9, 1.0, 0.0] } else { [1.0, 0.3, 0.6, 0.0] };
            let on = left > 1.5 || (v.time * 18.0).sin() > -0.3;
            items.push(DrawItem {
                mesh: self.boxes,
                model: Mat4::from_scale_rotation_translation(size, Quat::IDENTITY, mid),
                color: [col[0] * 0.22, col[1] * 0.22, col[2] * 0.22, 4.0],
            });
            if on {
                let long = if size.x > size.y { Vec3::new(size.x + 0.04, 0.06, 0.06) } else { Vec3::new(0.06, size.y + 0.04, 0.06) };
                for t in [0.02f32, 0.35, 0.65, 0.98] {
                    let p = Vec3::new(mid.x, mid.y, b.min.z + size.z * t);
                    let face = if size.x > size.y { Vec3::new(0.0, size.y * 0.5 + 0.02, 0.0) } else { Vec3::new(size.x * 0.5 + 0.02, 0.0, 0.0) };
                    for f in [face, -face] {
                        items.push(DrawItem { mesh: self.boxes, model: Mat4::from_scale_rotation_translation(long, Quat::IDENTITY, p + f), color: col });
                    }
                }
                let ends = if size.x > size.y { Vec3::new(size.x * 0.5, 0.0, 0.0) } else { Vec3::new(0.0, size.y * 0.5, 0.0) };
                for e in [ends, -ends] {
                    items.push(DrawItem {
                        mesh: self.boxes,
                        model: Mat4::from_scale_rotation_translation(Vec3::new(0.1, 0.1, size.z), Quat::IDENTITY, mid + e),
                        color: col,
                    });
                }
            }
        }
        // Recon darts: a spike with a pulsing light, and a ring sweeping out over what it can see.
        for &(at, side) in &v.darts {
            let col = if side == 0 { [0.3, 0.9, 1.0, 0.0] } else { [1.0, 0.3, 0.6, 0.0] };
            items.push(DrawItem {
                mesh: self.boxes,
                model: Mat4::from_scale_rotation_translation(Vec3::new(0.08, 0.08, 0.35), Quat::IDENTITY, at),
                color: [0.1, 0.1, 0.12, 4.0],
            });
            let pulse = (v.time * 3.0).fract();
            items.push(DrawItem {
                mesh: self.boxes,
                model: Mat4::from_scale_rotation_translation(Vec3::splat(0.1 + 0.05 * (1.0 - pulse)), Quat::IDENTITY, at + Vec3::Z * 0.2),
                color: col,
            });
            let r = 1.0 + pulse * (afterglow_game::combat::DART_RADIUS - 1.0);
            for n in 0..32 {
                let a = n as f32 / 32.0 * std::f32::consts::TAU;
                let p = at + Vec3::new(a.cos() * r, a.sin() * r, 0.0);
                items.push(DrawItem {
                    mesh: self.boxes,
                    model: Mat4::from_scale_rotation_translation(Vec3::new(r * 0.12, 0.04, 0.04), Quat::from_rotation_z(a + std::f32::consts::FRAC_PI_2), p),
                    color: [col[0] * (1.0 - pulse), col[1] * (1.0 - pulse), col[2] * (1.0 - pulse), 0.0],
                });
            }
        }
        for &at in &v.throws {
            items.push(DrawItem {
                mesh: self.boxes,
                model: Mat4::from_scale_rotation_translation(Vec3::splat(0.12), Quat::from_rotation_z(v.time * 9.0), at),
                color: [1.0, 0.85, 0.6, 0.0],
            });
        }
        // Sun-strikes coming down: a beam from the sky that narrows onto a ring on the ground.
        for &(at, left) in &v.strikes {
            let pulse = 0.5 + 0.5 * (v.time * 14.0).sin();
            let width = 0.06 + 0.25 * (left / 2.5).clamp(0.0, 1.0);
            items.push(DrawItem {
                mesh: self.boxes,
                model: Mat4::from_scale_rotation_translation(Vec3::new(width, width, 60.0), Quat::IDENTITY, at + Vec3::Z * 30.0),
                color: [1.0, 0.7, 0.3, 0.0],
            });
            for n in 0..24 {
                let a = n as f32 / 24.0 * std::f32::consts::TAU;
                let p = at + Vec3::new(a.cos() * STRIKE_RING, a.sin() * STRIKE_RING, 0.08);
                items.push(DrawItem {
                    mesh: self.boxes,
                    model: Mat4::from_scale_rotation_translation(Vec3::new(1.9, 0.12, 0.06), Quat::from_rotation_z(a + std::f32::consts::FRAC_PI_2), p),
                    color: [1.0, 0.45 + 0.35 * pulse, 0.2, 0.0],
                });
            }
        }
        for &at in &v.drones {
            let (mesh, fix) = self.drone;
            let m = Mat4::from_rotation_translation(Quat::from_rotation_z(v.time * 0.6), at) * fix;
            items.push(DrawItem { mesh, model: m, color: [1.0; 4] });
            items.push(DrawItem {
                mesh: self.boxes,
                model: Mat4::from_scale_rotation_translation(Vec3::splat(0.25), Quat::IDENTITY, at - Vec3::Z * 0.5),
                color: [1.0, 0.3, 0.3, 0.0],
            });
        }

        street::lamp_items(&self.map.lamps, eye, 400.0, atmo.street, self.boxes, &mut items);
        Scene {
            camera,
            items,
            atmosphere: atmo,
            street_lights: street::nearest_lights(&self.map.lamps, eye + dir * 12.0, atmo.street.max(0.6)),
            time_s: v.time,
            sky_glow: 0.6,
            ..Default::default()
        }
    }
}

/// Grip in the hand: the gun's middle sits a little ahead of and above the palm.
const HAND_TO_GUN: Mat4 = Mat4::from_cols_array(&[0.9, 0.0, 0.0, 0.0, 0.0, 0.9, 0.0, 0.0, 0.0, 0.0, 0.9, 0.0, 0.1, 0.0, 0.04, 1.0]);

/// Where the other hand holds gun `w`, in the held gun's frame: on the front grip of a long gun, cupping the
/// grip hand on a pistol. And for a long gun, how far ahead of the shoulder the gun hand goes, so the stock sits in it.
fn off_hand(w: usize) -> (Vec3, Option<f32>) {
    let len = GUNS[w].1;
    if len < 0.45 {
        (HAND_TO_GUN.transform_point3(Vec3::new(-0.05, -0.03, -0.06)), None)
    } else {
        (HAND_TO_GUN.transform_point3(Vec3::new(len * 0.24, 0.0, -0.03)), Some((len * 0.42 - 0.1).clamp(0.12, 0.32)))
    }
}

/// How high a sight's middle sits above the top of the gun.
const SIGHT_HIGH: f32 = 0.032;

/// A red dot or holographic sight on top of a held gun (in the grip's frame, gun middle at the origin): a dark
/// housing open front and back, a tinted pane, and the glowing reticle at its middle.
fn sight_items(mesh: MeshId, grip: Mat4, top: f32, length: f32, kind: u8, out: &mut Vec<DrawItem>) {
    let x = -length * 0.08;
    let mid = Vec3::new(x, 0.0, top + SIGHT_HIGH);
    let dark = [0.09, 0.09, 0.11, 1.0];
    let (w, h, deep) = if kind == 1 { (0.034, 0.03, 0.05) } else { (0.05, 0.036, 0.07) };
    let t = 0.004;
    let mut part = |at: Vec3, size: Vec3, color: [f32; 4]| {
        out.push(DrawItem { mesh, model: grip * Mat4::from_scale_rotation_translation(size, Quat::IDENTITY, at), color });
    };
    // Base, the two sides and the hood.
    part(Vec3::new(x, 0.0, top + 0.006), Vec3::new(deep * 0.9, w * 0.7, 0.012), dark);
    part(mid + Vec3::new(0.0, w * 0.5, 0.0), Vec3::new(deep, t, h), dark);
    part(mid - Vec3::new(0.0, w * 0.5, 0.0), Vec3::new(deep, t, h), dark);
    part(mid + Vec3::new(0.0, 0.0, h * 0.5), Vec3::new(deep, w + t, t), dark);
    // The reticle, glowing, at the far pane: a dot, or a ring around a dot.
    let pane = mid + Vec3::new(deep * 0.45, 0.0, 0.0);
    if kind == 1 {
        part(pane, Vec3::new(0.0008, 0.0016, 0.0016), [1.0, 0.18, 0.22, 0.0]);
    } else {
        part(pane, Vec3::new(0.0008, 0.0012, 0.0012), [0.3, 0.9, 1.0, 0.0]);
        for k in 0..10 {
            let a = k as f32 / 10.0 * std::f32::consts::TAU;
            part(pane + Vec3::new(0.0, a.cos() * 0.007, a.sin() * 0.007), Vec3::new(0.0008, 0.0022, 0.0022), [0.3, 0.9, 1.0, 0.0]);
        }
    }
}

/// A muzzle flash: two crossed bright blades, turned a little each shot.
fn flash(mesh: MeshId, at: Vec3, size: f32, spin: f32, out: &mut Vec<DrawItem>) {
    let color = [1.0, 0.85, 0.5, 0.0];
    for k in 0..2 {
        let rot = Quat::from_rotation_z(spin * 13.0 + k as f32 * 1.57) * Quat::from_rotation_x(spin * 7.0);
        out.push(DrawItem { mesh, model: Mat4::from_scale_rotation_translation(Vec3::new(size, size * 0.3, size * 0.3), rot, at), color });
    }
}

/// Where a gun model goes in its holder's frame: barrel along +x, `length` m long, centred on the origin.
pub fn gun_frame(m: &Model, length: f32, turn: bool) -> Mat4 {
    Mat4::from_rotation_z(if turn { std::f32::consts::PI } else { 0.0 }) * barrel_forward(m, length)
}

/// A matrix that turns a gun model so its barrel points along +x, scaled to `length` m long, with its middle at
/// the origin. The gun pack models lie along one horizontal axis; the barrel is the end without the stock's
/// bulk, which in this pack is the end further from the grip (the lowest point).
fn barrel_forward(m: &Model, length: f32) -> Mat4 {
    let size = m.max - m.min;
    let centre = (m.min + m.max) * 0.5;
    let along_x = size.x >= size.y;
    let len = size.x.max(size.y).max(1e-3);
    // Find which end the grip (lowest vertices) is nearer: the barrel is the other way.
    let mesh = m.merged();
    let mut low = Vec3::ZERO;
    let mut n = 0.0;
    for v in &mesh.vertices {
        let p = Vec3::from(v.pos);
        if p.z < m.min.z + size.z * 0.25 {
            low += p;
            n += 1.0;
        }
    }
    let low = if n > 0.0 { low / n } else { centre };
    let toward_grip = if along_x { low.x - centre.x } else { low.y - centre.y };
    // Rotation that puts the barrel (away from the grip) on +x.
    let yaw = match (along_x, toward_grip < 0.0) {
        (true, true) => 0.0,
        (true, false) => std::f32::consts::PI,
        (false, true) => -std::f32::consts::FRAC_PI_2,
        (false, false) => std::f32::consts::FRAC_PI_2,
    };
    Mat4::from_scale(Vec3::splat(length / len)) * Mat4::from_rotation_z(yaw) * Mat4::from_translation(-centre)
}
