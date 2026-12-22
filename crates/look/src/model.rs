//! glTF (`.glb`) models for apex-render: flat-colour low-poly props, guns and animated characters.
//!
//! apex-render draws meshes with per-vertex colours and no textures, which suits low-poly models whose look
//! comes from material colours. Each material's base colour becomes the vertex colour.
//!
//! Animated characters are drawn as rigid pieces, one per bone: every triangle goes with the bone that moves
//! it most, and each frame a piece is drawn with its bone's matrix. Nothing is uploaded per frame, every
//! character of a kind shares the same meshes, and at the game's pixel size it reads as fully animated.
//!
//! glTF is y-up with characters facing +z; apex-render is z-up and the game faces +x. [`GLTF_TO_WORLD`]
//! turns one into the other.

use apex_render::{MeshData, Vertex};
use glam::{Mat4, Quat, Vec3, Vec4};

/// glTF axes to game axes: x' = z, y' = x, z' = y (a rotation, so handedness is kept).
pub const GLTF_TO_WORLD: Mat4 =
    Mat4::from_cols(Vec4::new(0.0, 1.0, 0.0, 0.0), Vec4::new(0.0, 0.0, 1.0, 0.0), Vec4::new(1.0, 0.0, 0.0, 0.0), Vec4::new(0.0, 0.0, 0.0, 1.0));

/// Linear material colour to the display-space colour apex-render's vertex colours use.
fn to_display(c: [f32; 4]) -> [f32; 3] {
    let f = |v: f32| {
        let v = v.clamp(0.0, 1.0);
        if v <= 0.003_130_8 {
            12.92 * v
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        }
    };
    [f(c[0]), f(c[1]), f(c[2])]
}

#[derive(Clone, Copy, Debug)]
struct Trs {
    t: Vec3,
    r: Quat,
    s: Vec3,
}

impl Trs {
    fn mat(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.s, self.r, self.t)
    }
}

/// One animation channel: a node's translation, rotation or scale over time.
#[derive(Clone, Debug)]
enum Track {
    T(Vec<Vec3>),
    R(Vec<Quat>),
    S(Vec<Vec3>),
}

#[derive(Clone, Debug)]
struct Channel {
    node: usize,
    times: Vec<f32>,
    track: Track,
}

/// A named animation clip.
#[derive(Clone, Debug)]
pub struct Clip {
    pub name: String,
    pub duration: f32,
    channels: Vec<Channel>,
}

/// A part of a model that moves with one bone (or with the model, for a static part).
#[derive(Clone, Debug)]
pub struct Piece {
    pub mesh: MeshData,
    /// The bone's node, and the matrix that takes the piece from its bind pose into the bone's space.
    pub bone: Option<(usize, Mat4)>,
    /// Drawn as a light (team-coloured trim that shows up at night).
    pub glow: bool,
}

/// One clip's share of a blended pose: which clip, how far into it (seconds, looping) and how much it counts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    pub clip: Option<usize>,
    pub time: f32,
    pub weight: f32,
}

impl Layer {
    pub fn new(clip: Option<usize>, time: f32, weight: f32) -> Self {
        Self { clip, time, weight }
    }
}

/// An arm reaching for a point: the arm (upper arm, forearm, hand), the point and the way the elbow points
/// (game axes, the model's own frame), and optionally a node of the hand's (the hand, or a held gun's bone) to be
/// turned a given way (game axes).
#[derive(Clone, Copy, Debug)]
pub struct Reach {
    pub arm: [usize; 3],
    pub target: Vec3,
    pub pole: Vec3,
    pub orient: Option<(usize, Quat)>,
}

/// Turns laid over the clips, for a figure that aims while it moves.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Adjust {
    /// The hips (and legs) turned towards where the figure is going, radians to its left; the spine turns back
    /// as far, so the chest, arms and gun still face the aim.
    pub hips_yaw: f32,
    /// The upper body tipped to aim up (positive) or down, radians.
    pub pitch: f32,
    /// The upper body rolled over, radians to the figure's right (leaning round a corner).
    pub roll: f32,
    /// The upper body knocked back by a hit, 0 to 1.
    pub flinch: f32,
}

impl Adjust {
    fn is_some(&self) -> bool {
        self.hips_yaw.abs() + self.pitch.abs() + self.roll.abs() + self.flinch.abs() > 1e-4
    }
}

/// A loaded model.
#[derive(Clone, Debug)]
pub struct Model {
    pub pieces: Vec<Piece>,
    rest: Vec<Trs>,
    parents: Vec<Option<usize>>,
    names: Vec<String>,
    pub clips: Vec<Clip>,
    /// Bounds of the model in game axes, at rest.
    pub min: Vec3,
    pub max: Vec3,
}

impl Model {
    /// Load a `.glb` file. Skinned meshes become one piece per bone, everything else is baked into one piece.
    pub fn from_glb(bytes: &[u8]) -> Result<Model, String> {
        Self::from_glb_with(bytes, &|_, c| c, &[], &[])
    }

    pub fn from_glb_recoloured(bytes: &[u8], recolour: &dyn Fn(&str, [f32; 3]) -> [f32; 3]) -> Result<Model, String> {
        Self::from_glb_with(bytes, recolour, &[], &[])
    }

    /// Load a `.glb` file, choosing each material's colour with `recolour(material name, its colour)` (team
    /// colours, for example), leaving out the meshes named in `hide`, and putting the materials named in `glow`
    /// in pieces of their own that the game draws as lights.
    pub fn from_glb_with(bytes: &[u8], recolour: &dyn Fn(&str, [f32; 3]) -> [f32; 3], hide: &[&str], glow: &[&str]) -> Result<Model, String> {
        let gltf = gltf::Gltf::from_slice(bytes).map_err(|e| e.to_string())?;
        let blob = gltf.blob.as_deref();
        let doc = &gltf.document;
        let n = doc.nodes().len();
        let mut parents = vec![None; n];
        let mut rest = Vec::with_capacity(n);
        let names: Vec<String> = doc.nodes().map(|n| n.name().unwrap_or("").to_string()).collect();
        for node in doc.nodes() {
            for c in node.children() {
                parents[c.index()] = Some(node.index());
            }
            let (t, r, s) = node.transform().decomposed();
            rest.push(Trs { t: t.into(), r: Quat::from_array(r), s: s.into() });
        }
        let globals = globals(&rest, &parents);

        let mut static_mesh = MeshData::default();
        // Skinned pieces by bone node.
        let mut by_bone: std::collections::BTreeMap<(usize, bool), (Mat4, MeshData)> = Default::default();
        for node in doc.nodes() {
            let Some(mesh) = node.mesh() else { continue };
            if hide.contains(&mesh.name().unwrap_or("")) || hide.contains(&node.name().unwrap_or("")) {
                continue;
            }
            let skin = node.skin();
            let (joints, inverse): (Vec<usize>, Vec<Mat4>) = match &skin {
                Some(s) => {
                    let j: Vec<usize> = s.joints().map(|j| j.index()).collect();
                    let r = s.reader(|b| match b.source() {
                        gltf::buffer::Source::Bin => blob,
                        _ => None,
                    });
                    let inv: Vec<Mat4> = match r.read_inverse_bind_matrices() {
                        Some(m) => m.map(|m| Mat4::from_cols_array_2d(&m)).collect(),
                        None => vec![Mat4::IDENTITY; j.len()],
                    };
                    (j, inv)
                }
                None => (Vec::new(), Vec::new()),
            };
            for prim in mesh.primitives() {
                let mat = prim.material();
                let lights = glow.contains(&mat.name().unwrap_or(""));
                let color = recolour(mat.name().unwrap_or(""), to_display(mat.pbr_metallic_roughness().base_color_factor()));
                let r = prim.reader(|b| match b.source() {
                    gltf::buffer::Source::Bin => blob,
                    _ => None,
                });
                let Some(pos) = r.read_positions() else {
                    continue;
                };
                let pos: Vec<Vec3> = pos.map(Vec3::from).collect();
                let normals: Vec<Vec3> = match r.read_normals() {
                    Some(nm) => nm.map(Vec3::from).collect(),
                    None => vec![Vec3::Z; pos.len()],
                };
                let idx: Vec<u32> = match r.read_indices() {
                    Some(i) => i.into_u32().collect(),
                    None => (0..pos.len() as u32).collect(),
                };
                if skin.is_some() {
                    let js: Vec<[u16; 4]> = r.read_joints(0).map(|j| j.into_u16().collect()).unwrap_or_else(|| vec![[0; 4]; pos.len()]);
                    let ws: Vec<[f32; 4]> = r.read_weights(0).map(|w| w.into_f32().collect()).unwrap_or_else(|| vec![[1.0, 0.0, 0.0, 0.0]; pos.len()]);
                    for tri in idx.chunks_exact(3) {
                        // The bone with the most weight over the triangle's corners takes it.
                        let mut score: Vec<(u16, f32)> = Vec::with_capacity(12);
                        for &v in tri {
                            for k in 0..4 {
                                let (j, w) = (js[v as usize][k], ws[v as usize][k]);
                                if w <= 0.0 {
                                    continue;
                                }
                                match score.iter_mut().find(|(jj, _)| *jj == j) {
                                    Some(e) => e.1 += w,
                                    None => score.push((j, w)),
                                }
                            }
                        }
                        let j = score.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|e| e.0 as usize).unwrap_or(0).min(joints.len().saturating_sub(1));
                        let bone = joints[j];
                        let entry = by_bone.entry((bone, lights)).or_insert_with(|| (inverse[j], MeshData::default()));
                        push_tri(&mut entry.1, tri, &pos, &normals, color, Mat4::IDENTITY);
                    }
                } else {
                    let m = GLTF_TO_WORLD * globals[node.index()];
                    for tri in idx.chunks_exact(3) {
                        push_tri(&mut static_mesh, tri, &pos, &normals, color, m);
                    }
                }
            }
        }

        let mut pieces = Vec::new();
        if !static_mesh.vertices.is_empty() {
            pieces.push(Piece { mesh: static_mesh, bone: None, glow: false });
        }
        for ((bone, glow), (inv, mesh)) in by_bone {
            pieces.push(Piece { mesh, bone: Some((bone, inv)), glow });
        }

        let mut clips = Vec::new();
        for a in doc.animations() {
            let mut channels = Vec::new();
            let mut duration = 0.0f32;
            for ch in a.channels() {
                let r = ch.reader(|b| match b.source() {
                    gltf::buffer::Source::Bin => blob,
                    _ => None,
                });
                let Some(times) = r.read_inputs() else {
                    continue;
                };
                let times: Vec<f32> = times.collect();
                duration = duration.max(times.last().copied().unwrap_or(0.0));
                use gltf::animation::util::ReadOutputs;
                let track = match r.read_outputs() {
                    Some(ReadOutputs::Translations(t)) => Track::T(t.map(Vec3::from).collect()),
                    Some(ReadOutputs::Rotations(q)) => Track::R(q.into_f32().map(Quat::from_array).collect()),
                    Some(ReadOutputs::Scales(s)) => Track::S(s.map(Vec3::from).collect()),
                    _ => continue,
                };
                channels.push(Channel { node: ch.target().node().index(), times, track });
            }
            let name = a.name().unwrap_or("").rsplit('|').next().unwrap_or("").to_string();
            clips.push(Clip { name, duration, channels });
        }

        let mut model = Model { pieces, rest, parents, names, clips, min: Vec3::ZERO, max: Vec3::ZERO };
        let (min, max) = model.bounds_at_rest();
        model.min = min;
        model.max = max;
        Ok(model)
    }

    pub fn clip(&self, name: &str) -> Option<usize> {
        self.clips.iter().position(|c| c.name == name)
    }

    /// Borrow `from`'s animation clips for this model, matching bones by name: both must use the same kind of
    /// skeleton (Quaternius's humanoid rig, for example) and stand in the same rest pose. Each clip is sampled at
    /// 30 frames a second and every matched bone made to turn in the world as the source bone does, which holds
    /// even where the two rigs' bones point their local axes differently. The hips' movement is scaled by how
    /// much taller or shorter this model's hips are. Bones this model lacks are skipped.
    pub fn borrow_clips(&mut self, from: &Model) {
        self.borrow_clips_named(from, &|n| Some(n));
    }

    /// [`Model::borrow_clips`] from a rig whose bones have other names: `source` gives the source bone's name
    /// for each of this model's bones (None for a bone to leave alone).
    pub fn borrow_clips_named(&mut self, from: &Model, source: &dyn Fn(&str) -> Option<&str>) {
        let src_rest = globals(&from.rest, &from.parents);
        let dst_rest = globals(&self.rest, &self.parents);
        let rot = |m: &Mat4| m.to_scale_rotation_translation().1;
        let pos = |m: &Mat4| m.w_axis.truncate();
        let n = self.names.len();
        // Target bone -> source bone.
        let src_of: Vec<Option<usize>> = (0..n).map(|i| source(&self.names[i]).and_then(|s| from.node(s)).filter(|_| !self.names[i].is_empty())).collect();
        // How each target bone must turn, at rest, to point the way its source bone points at rest (the two rigs
        // rest in different poses: the operative with arms down, the modular characters in a T).
        let mut align: Vec<Option<Quat>> = vec![None; n];
        for i in 0..n {
            let Some(j) = src_of[i] else { continue };
            let kids: Vec<usize> = (0..n).filter(|&k| self.parents[k] == Some(i) && src_of[k].is_some_and(|m| from.parents[m] == Some(j))).collect();
            // With two matched children (the hips: spine and a leg; the chest: neck and a shoulder) the two give
            // the bone's whole turn, twist included; with one, only the way it points.
            if kids.len() >= 2 {
                let dir = |g: &[Mat4], a: usize, b: usize| (pos(&g[b]) - pos(&g[a])).normalize_or_zero();
                let frame = |p: Vec3, q: Vec3| {
                    let z = p.cross(q).normalize_or_zero();
                    Quat::from_mat3(&glam::Mat3::from_cols(p, z.cross(p), z))
                };
                let (k0, k1) = (kids[0], kids[1]);
                let (m0, m1) = (src_of[k0].unwrap(), src_of[k1].unwrap());
                let fd = frame(dir(&dst_rest, i, k0), dir(&dst_rest, i, k1));
                let fs = frame(dir(&src_rest, j, m0), dir(&src_rest, j, m1));
                if fd.is_finite() && fs.is_finite() && dir(&dst_rest, i, k0).cross(dir(&dst_rest, i, k1)).length() > 0.05 {
                    align[i] = Some((fs * fd.inverse()).normalize());
                    continue;
                }
            }
            if let Some(&k) = kids.first() {
                let m = src_of[k].unwrap();
                let d_dst = (pos(&dst_rest[k]) - pos(&dst_rest[i])).normalize_or_zero();
                let d_src = (pos(&src_rest[m]) - pos(&src_rest[j])).normalize_or_zero();
                if d_dst != Vec3::ZERO && d_src != Vec3::ZERO {
                    align[i] = Some(Quat::from_rotation_arc(d_dst, d_src));
                }
            }
        }
        // Bones with no matched child (hands, head) turn as their parent was turned.
        for i in 0..n {
            if src_of[i].is_some() && align[i].is_none() {
                let mut p = self.parents[i];
                while let Some(q) = p {
                    if let Some(a) = align[q] {
                        align[i] = Some(a);
                        break;
                    }
                    p = self.parents[q];
                }
            }
        }
        // A rig without the operative's "Weapon" bone gets one on its right hand, placed so a held gun sits in the
        // hand as it does in the operative's.
        if self.node("Weapon").is_none() {
            if let (Some(w), Some(hand)) = (from.node("Weapon"), self.node("Hand.R")) {
                let src_hand = from.parents[w].unwrap_or(w);
                let (hs, _, hp) = dst_rest[hand].to_scale_rotation_translation();
                let a = align[hand].unwrap_or(Quat::IDENTITY);
                let aligned = Mat4::from_scale_rotation_translation(hs, a * rot(&dst_rest[hand]), hp);
                let (ws, wr, wp) = src_rest[w].to_scale_rotation_translation();
                let size = |m: &Model, g: &[Mat4]| m.node("Hips").map(|i| pos(&g[i]).y).unwrap_or(1.0).max(1e-3);
                let k = size(self, &dst_rest) / size(from, &src_rest);
                let off = (wp - pos(&src_rest[src_hand])) * k;
                let want = Mat4::from_scale_rotation_translation(ws, wr, hp + off);
                let (ls, lr, lt) = (aligned.inverse() * want).to_scale_rotation_translation();
                self.names.push("Weapon".into());
                self.parents.push(Some(hand));
                self.rest.push(Trs { t: lt, r: lr, s: ls });
            }
        }
        let src_hips = source("Hips").and_then(|h| from.node(h));
        let dst_hips = self.node("Hips");
        let height = |i: Option<usize>, g: &[Mat4]| i.map(|i| pos(&g[i]).y).unwrap_or(1.0).max(1e-3);
        let scale = height(dst_hips, &dst_rest) / height(src_hips, &src_rest);
        let follow: Vec<usize> =
            (0..n).filter(|&i| src_of[i].is_some_and(|j| src_hips.is_some() && from.parents[j] == src_hips) && self.parents[i] != dst_hips).collect();
        for c in &from.clips {
            let frames = ((c.duration * 30.0).ceil() as usize).max(1) + 1;
            let times: Vec<f32> = (0..frames).map(|k| c.duration * k as f32 / (frames - 1) as f32).collect();
            let mut rots: Vec<Vec<Quat>> = vec![Vec::with_capacity(frames); n];
            let mut hips_t = Vec::with_capacity(frames);
            let mut follow_t: Vec<Vec<Vec3>> = vec![Vec::with_capacity(frames); follow.len()];
            for &t in &times {
                let src = globals(&from.local_at(c, t), &from.parents);
                // The target's global turn per bone, parents first.
                let mut dst: Vec<Option<Quat>> = vec![None; n];
                #[allow(clippy::too_many_arguments)]
                fn get(
                    i: usize,
                    m: &Model,
                    src_of: &[Option<usize>],
                    align: &[Option<Quat>],
                    src: &[Mat4],
                    src_rest: &[Mat4],
                    dst_rest: &[Mat4],
                    dst: &mut Vec<Option<Quat>>,
                ) -> Quat {
                    if let Some(q) = dst[i] {
                        return q;
                    }
                    let rot = |m: &Mat4| m.to_scale_rotation_translation().1;
                    let q = match (src_of[i], align[i]) {
                        (Some(j), Some(a)) => {
                            // How the source bone has turned from its rest, in the model's frame.
                            let turned = rot(&src[j]) * rot(&src_rest[j]).inverse();
                            turned * a * rot(&dst_rest[i])
                        }
                        _ => {
                            let parent = m.parents[i].map(|p| get(p, m, src_of, align, src, src_rest, dst_rest, dst)).unwrap_or(Quat::IDENTITY);
                            parent * m.rest[i].r
                        }
                    };
                    dst[i] = Some(q);
                    q
                }
                for i in 0..n {
                    let g = get(i, self, &src_of, &align, &src, &src_rest, &dst_rest, &mut dst);
                    let parent = self.parents[i].map(|p| get(p, self, &src_of, &align, &src, &src_rest, &dst_rest, &mut dst)).unwrap_or(Quat::IDENTITY);
                    rots[i].push((parent.inverse() * g).normalize());
                }
                if let (Some(s), Some(h)) = (src_hips, dst_hips) {
                    // The hips move (bob, crouch, fall) as the source's do, scaled to this model's height.
                    let moved = (pos(&src[s]) - pos(&src_rest[s])) * scale;
                    let world = pos(&dst_rest[h]) + moved;
                    let parent = self.parents[h].map(|p| dst_rest[p]).unwrap_or(Mat4::IDENTITY);
                    hips_t.push(parent.inverse().transform_point3(world));
                    // Bones the source hangs on its hips but this rig does not (some kits hang the legs on the
                    // root) are carried along with the hips.
                    let hs = dst_rest[h].to_scale_rotation_translation().0;
                    let hips_now = Mat4::from_scale_rotation_translation(hs, dst[h].unwrap_or(Quat::IDENTITY), world);
                    for (k, &b) in follow.iter().enumerate() {
                        let at = hips_now.transform_point3(dst_rest[h].inverse().transform_point3(pos(&dst_rest[b])));
                        let parent = self.parents[b].map(|p| dst_rest[p]).unwrap_or(Mat4::IDENTITY);
                        follow_t[k].push(parent.inverse().transform_point3(at));
                    }
                }
            }
            let _ = rot;
            let mut channels: Vec<Channel> = rots
                .into_iter()
                .enumerate()
                .filter(|(i, _)| src_of[*i].is_some())
                .map(|(node, v)| Channel { node, times: times.clone(), track: Track::R(v) })
                .collect();
            if let Some(h) = dst_hips {
                if !hips_t.is_empty() {
                    channels.push(Channel { node: h, times: times.clone(), track: Track::T(hips_t) });
                }
            }
            for (k, &b) in follow.iter().enumerate() {
                if !follow_t[k].is_empty() {
                    channels.push(Channel { node: b, times: times.clone(), track: Track::T(std::mem::take(&mut follow_t[k])) });
                }
            }
            self.clips.retain(|k| k.name != c.name);
            self.clips.push(Clip { name: c.name.clone(), duration: c.duration, channels });
        }
    }

    /// Every node's local transform in `clip` at `time`.
    fn local_at(&self, c: &Clip, time: f32) -> Vec<Trs> {
        let mut local = self.rest.clone();
        let t = if c.duration > 0.0 { time.rem_euclid(c.duration + 1e-6).min(c.duration) } else { 0.0 };
        for ch in &c.channels {
            let (i, f) = key(&ch.times, t);
            let tr = &mut local[ch.node];
            match &ch.track {
                Track::T(v) => tr.t = lerp_at(v, i, f, |a, b, f| a.lerp(b, f)),
                Track::R(v) => tr.r = lerp_at(v, i, f, |a, b, f| a.slerp(b, f)),
                Track::S(v) => tr.s = lerp_at(v, i, f, |a, b, f| a.lerp(b, f)),
            }
        }
        local
    }

    /// Every node's local transform in a blend of clips. Weights need not add up to one; rotations are mixed
    /// as normalised sums (all turned into the first clip's hemisphere first), which is smooth and cheap for
    /// clips of one skeleton.
    fn local_blend(&self, layers: &[Layer]) -> Vec<Trs> {
        let live: Vec<(&Clip, f32, f32)> =
            layers.iter().filter(|l| l.weight > 1e-3).filter_map(|l| Some((self.clips.get(l.clip?)?, l.time, l.weight))).collect();
        match live.len() {
            0 => return self.rest.clone(),
            1 => return self.local_at(live[0].0, live[0].1),
            _ => {}
        }
        let total: f32 = live.iter().map(|l| l.2).sum();
        let mut out: Vec<Trs> = Vec::new();
        for (k, &(c, t, w)) in live.iter().enumerate() {
            let pose = self.local_at(c, t);
            let w = w / total;
            if k == 0 {
                out = pose.into_iter().map(|p| Trs { t: p.t * w, r: Quat::from_vec4(Vec4::from(p.r) * w), s: p.s * w }).collect();
                continue;
            }
            for (o, p) in out.iter_mut().zip(pose) {
                let q = if Vec4::from(o.r).dot(Vec4::from(p.r)) < 0.0 { -p.r } else { p.r };
                o.t += p.t * w;
                o.r = Quat::from_vec4(Vec4::from(o.r) + Vec4::from(q) * w);
                o.s += p.s * w;
            }
        }
        for o in &mut out {
            o.r = o.r.normalize();
        }
        out
    }

    /// The node a node hangs from, and how many nodes there are.
    pub fn parent(&self, i: usize) -> Option<usize> {
        self.parents.get(i).copied().flatten()
    }
    pub fn node_count(&self) -> usize {
        self.names.len()
    }
    pub fn node_name(&self, i: usize) -> &str {
        self.names.get(i).map_or("", |s| s.as_str())
    }

    /// A node (bone) by name, for [`Model::pose_with`].
    pub fn node(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| n == name)
    }

    /// Every piece's matrix (in game axes, before the model's own placement) for `clip` at `time` seconds
    /// (looping). `None` gives the rest pose.
    pub fn pose(&self, clip: Option<usize>, time: f32) -> Vec<Mat4> {
        self.pose_with(clip, time, &[]).0
    }

    /// [`Model::pose`], and also where the nodes in `nodes` are (their frames in game axes), to hang things
    /// such as a gun on a hand.
    pub fn pose_with(&self, clip: Option<usize>, time: f32, nodes: &[usize]) -> (Vec<Mat4>, Vec<Mat4>) {
        self.pose_blend(&[Layer::new(clip, time, 1.0)], nodes)
    }

    /// [`Model::pose_with`] for a blend of clips.
    pub fn pose_blend(&self, layers: &[Layer], nodes: &[usize]) -> (Vec<Mat4>, Vec<Mat4>) {
        let local = self.local_blend(layers);
        let g = globals(&local, &self.parents);
        let pieces = self
            .pieces
            .iter()
            .map(|p| match p.bone {
                Some((bone, inv)) => GLTF_TO_WORLD * g[bone] * inv,
                None => Mat4::IDENTITY,
            })
            .collect();
        (pieces, nodes.iter().map(|&n| GLTF_TO_WORLD * g[n]).collect())
    }

    /// [`Model::pose_with`] for a figure holding a gun on node `weapon` in both hands. With `shoulder` (the gun
    /// arm, and how far ahead of its shoulder the hand goes) a long gun is brought in to the shoulder, keeping the
    /// way it points. Then the arm `arm` (upper arm, forearm, hand) reaches the hand to `grip`, a point in the held
    /// gun's frame (see [`held_frame`]). Returns the pieces' matrices and the held gun's frame, in game axes.
    #[allow(clippy::too_many_arguments)]
    pub fn pose_two_hands(
        &self,
        layers: &[Layer],
        weapon: usize,
        arm: [usize; 3],
        grip: Vec3,
        shoulder: Option<([usize; 3], f32)>,
        body: Option<(usize, Option<usize>, Adjust)>,
    ) -> (Vec<Mat4>, Mat4) {
        let mut local = self.local_blend(layers);
        let to_gltf = GLTF_TO_WORLD.inverse();
        let mut g = globals(&local, &self.parents);
        let mut aim = Quat::IDENTITY;
        if let Some((spine, hips, adj)) = body.filter(|b| b.2.is_some()) {
            // Turns in game axes (the figure faces +x, +z up) carried into the model's frame.
            let about = |v: Vec3, a: f32| Quat::from_axis_angle(to_gltf.transform_vector3(v).normalize(), a);
            if let Some(h) = hips.filter(|_| adj.hips_yaw.abs() > 1e-4) {
                self.turn(&mut local, &g, h, about(Vec3::Z, adj.hips_yaw));
                g = globals(&local, &self.parents);
            }
            // The spine turns back from the hips, tips to the aim and rolls for a lean; a hit knocks it back and
            // twists it a little.
            aim = Quat::from_rotation_y(-adj.pitch);
            let q = about(Vec3::Z, -adj.hips_yaw + adj.flinch * 0.12) * about(Vec3::Y, -adj.pitch - adj.flinch * 0.3) * about(Vec3::X, adj.roll);
            self.turn(&mut local, &g, spine, q);
            g = globals(&local, &self.parents);
        }
        let mut held = held_frame(GLTF_TO_WORLD * g[weapon]);
        if let Some((gun_arm, ahead)) = shoulder {
            // The figure faces +x: the hand goes that far ahead of the shoulder, a little in and down.
            let at = (GLTF_TO_WORLD * g[gun_arm[0]]).w_axis.truncate();
            let target = at + Vec3::new(ahead, 0.07, -0.02);
            self.reach(&mut local, &g, gun_arm, to_gltf.transform_point3(target));
            g = globals(&local, &self.parents);
            let moved = held_frame(GLTF_TO_WORLD * g[weapon]);
            held.w_axis = moved.w_axis;
        }
        // Whatever the clip does with the hand (a jog swings it), the gun stays level and points where the
        // figure faces, as a player aiming would hold it.
        let (scale, _, at) = held.to_scale_rotation_translation();
        held = Mat4::from_scale_rotation_translation(scale, aim, at);
        let target = to_gltf.transform_point3(held.transform_point3(grip));
        self.reach(&mut local, &g, arm, target);
        let g = globals(&local, &self.parents);
        (self.pieces_at(&g), held)
    }

    /// Every piece's matrix (game axes) in the blend `layers`, with each arm reached to its target (see [`Reach`]):
    /// first-person arms holding a gun.
    pub fn pose_reaching(&self, layers: &[Layer], reaches: &[Reach]) -> Vec<Mat4> {
        self.pose_reaching_with(layers, reaches, &[]).0
    }

    /// [`Model::pose_reaching`], and the frames (game axes) of `nodes`.
    pub fn pose_reaching_with(&self, layers: &[Layer], reaches: &[Reach], nodes: &[usize]) -> (Vec<Mat4>, Vec<Mat4>) {
        let mut local = self.local_blend(layers);
        let to_gltf = GLTF_TO_WORLD.inverse();
        let world_rot = GLTF_TO_WORLD.to_scale_rotation_translation().1;
        let rot = |m: &Mat4| m.to_scale_rotation_translation().1;
        for r in reaches {
            // With a held thing to place, twice: the second time the hand goes as far off as the thing sits from it.
            let mut target = r.target;
            for pass in 0..if r.orient.is_some_and(|o| o.0 != r.arm[2]) { 2 } else { 1 } {
                let g = globals(&local, &self.parents);
                self.reach_toward(&mut local, &g, r.arm, to_gltf.transform_point3(target), Some(to_gltf.transform_vector3(r.pole)));
                if let Some((node, want)) = r.orient {
                    // Turn the hand so that `node` (the hand, or something it holds) ends up turned as wanted.
                    let g = globals(&local, &self.parents);
                    let hand = r.arm[2];
                    let rel = rot(&g[hand]).inverse() * rot(&g[node]);
                    let hand_want = world_rot.inverse() * want * rel.inverse();
                    let parent = self.parents[hand].map_or(Quat::IDENTITY, |p| rot(&g[p]));
                    local[hand].r = (parent.inverse() * hand_want).normalize();
                    if pass == 0 && node != hand {
                        let g = globals(&local, &self.parents);
                        let off = GLTF_TO_WORLD.transform_vector3(g[node].w_axis.truncate() - g[hand].w_axis.truncate());
                        target = r.target - off;
                    }
                }
            }
        }
        let g = globals(&local, &self.parents);
        (self.pieces_at(&g), nodes.iter().map(|&n| GLTF_TO_WORLD * g[n]).collect())
    }

    /// Where every node is turned (game axes) in the blend `layers`.
    pub fn turns(&self, layers: &[Layer]) -> Vec<Quat> {
        let g = globals(&self.local_blend(layers), &self.parents);
        g.iter().map(|m| (GLTF_TO_WORLD * *m).to_scale_rotation_translation().1).collect()
    }

    /// Two-bone reach: bend `arm` (upper arm, forearm, hand) so the hand gets to `target` (in the model's frame), the
    /// elbow staying in the arm's current bending plane.
    fn reach(&self, local: &mut [Trs], g: &[Mat4], arm: [usize; 3], target: Vec3) {
        self.reach_toward(local, g, arm, target, None)
    }

    /// [`Model::reach`], the elbow bending towards `pole` (a direction in the model's frame) if given.
    fn reach_toward(&self, local: &mut [Trs], g: &[Mat4], arm: [usize; 3], target: Vec3, pole: Option<Vec3>) {
        let at = |g: &[Mat4], i: usize| g[i].w_axis.truncate();
        let (a, b, c) = (at(g, arm[0]), at(g, arm[1]), at(g, arm[2]));
        let (l1, l2) = ((b - a).length(), (c - b).length());
        let to = target - a;
        if l1 < 1e-6 || l2 < 1e-6 || to.length() < 1e-6 {
            return;
        }
        let d = to.length().clamp((l1 - l2).abs() + 1e-4, l1 + l2 - 1e-4);
        let u = to / to.length();
        let hint = pole.unwrap_or(b - a);
        let bend = hint - u * hint.dot(u);
        let v = if bend.length_squared() > 1e-12 { bend.normalize() } else { u.any_orthonormal_vector() };
        let cos_a = ((l1 * l1 + d * d - l2 * l2) / (2.0 * l1 * d)).clamp(-1.0, 1.0);
        let elbow = a + u * (l1 * cos_a) + v * (l1 * (1.0 - cos_a * cos_a).sqrt());
        self.turn(local, g, arm[0], Quat::from_rotation_arc((b - a).normalize(), (elbow - a).normalize()));
        let g = globals(local, &self.parents);
        let (b, c) = (at(&g, arm[1]), at(&g, arm[2]));
        if let (Some(from), Some(to)) = ((c - b).try_normalize(), (target - b).try_normalize()) {
            self.turn(local, &g, arm[1], Quat::from_rotation_arc(from, to));
        }
    }

    /// Turn node `i` by `delta` (in the model's frame), keeping its children attached.
    fn turn(&self, local: &mut [Trs], g: &[Mat4], i: usize, delta: Quat) {
        let parent = self.parents[i].map_or(Quat::IDENTITY, |p| g[p].to_scale_rotation_translation().1);
        local[i].r = (parent.inverse() * delta * parent * local[i].r).normalize();
    }

    fn pieces_at(&self, g: &[Mat4]) -> Vec<Mat4> {
        self.pieces
            .iter()
            .map(|p| match p.bone {
                Some((bone, inv)) => GLTF_TO_WORLD * g[bone] * inv,
                None => Mat4::IDENTITY,
            })
            .collect()
    }

    fn bounds_at_rest(&self) -> (Vec3, Vec3) {
        let mats = self.pose(None, 0.0);
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for (p, m) in self.pieces.iter().zip(&mats) {
            for v in &p.mesh.vertices {
                let w = m.transform_point3(Vec3::from(v.pos));
                lo = lo.min(w);
                hi = hi.max(w);
            }
        }
        if lo.x > hi.x {
            (Vec3::ZERO, Vec3::ZERO)
        } else {
            (lo, hi)
        }
    }

    /// All pieces merged into one mesh at rest (for props and guns).
    pub fn merged(&self) -> MeshData {
        let mut out = MeshData::default();
        for (p, m) in self.pieces.iter().zip(self.pose(None, 0.0)) {
            out.append(&p.mesh, m);
        }
        out
    }
}

fn push_tri(out: &mut MeshData, tri: &[u32], pos: &[Vec3], nrm: &[Vec3], color: [f32; 3], m: Mat4) {
    let nm = Mat4::from_mat3(glam::Mat3::from_mat4(m).inverse().transpose());
    let base = out.vertices.len() as u32;
    for &v in tri {
        let p = m.transform_point3(pos[v as usize]);
        let n = nm.transform_vector3(nrm[v as usize]).normalize_or_zero();
        out.vertices.push(Vertex { pos: p.to_array(), normal: n.to_array(), color });
    }
    // Keep the winding: a mirroring matrix would flip faces.
    if m.determinant() < 0.0 {
        out.indices.extend([base, base + 2, base + 1]);
    } else {
        out.indices.extend([base, base + 1, base + 2]);
    }
}

/// The key before `t` and how far towards the next one.
fn key(times: &[f32], t: f32) -> (usize, f32) {
    if times.len() < 2 || t <= times[0] {
        return (0, 0.0);
    }
    let i = times.partition_point(|&k| k <= t).saturating_sub(1).min(times.len() - 2);
    let span = times[i + 1] - times[i];
    let f = if span > 0.0 { ((t - times[i]) / span).clamp(0.0, 1.0) } else { 0.0 };
    (i, f)
}

fn lerp_at<T: Copy>(v: &[T], i: usize, f: f32, mix: impl Fn(T, T, f32) -> T) -> T {
    match (v.get(i), v.get(i + 1)) {
        (Some(&a), Some(&b)) => mix(a, b, f),
        (Some(&a), None) => a,
        _ => v[0],
    }
}

/// A hand bone's frame (in game axes) turned into a held gun's: barrel along +x, up +z, without the armature's scale.
pub fn held_frame(m: Mat4) -> Mat4 {
    let (_, r, t) = m.to_scale_rotation_translation();
    Mat4::from_rotation_translation(r, t) * Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2)
}

/// Each node's transform in the model's frame.
fn globals(local: &[Trs], parents: &[Option<usize>]) -> Vec<Mat4> {
    let mut out: Vec<Option<Mat4>> = vec![None; local.len()];
    fn get(i: usize, local: &[Trs], parents: &[Option<usize>], out: &mut Vec<Option<Mat4>>) -> Mat4 {
        if let Some(m) = out[i] {
            return m;
        }
        let m = match parents[i] {
            Some(p) => get(p, local, parents, out) * local[i].mat(),
            None => local[i].mat(),
        };
        out[i] = Some(m);
        m
    }
    (0..local.len()).map(|i| get(i, local, parents, &mut out)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPERATIVE: &[u8] = include_bytes!("../../../assets/models/operative.glb");
    const RIFLE: &[u8] = include_bytes!("../../../assets/models/AR_1.glb");

    #[test]
    fn the_operative_loads_upright_with_its_animations() {
        let m = Model::from_glb(OPERATIVE).unwrap();
        let h = m.max.z - m.min.z;
        assert!(h > 1.2 && h < 2.6, "height {h}, bounds {:?} {:?}", m.min, m.max);
        assert!(m.min.z.abs() < 0.2, "feet at the origin: {:?}", m.min);
        assert!(m.pieces.len() > 5);
        for name in ["Idle_Gun_Pointing", "Run", "Run_Back", "Run_Left", "Run_Right", "Gun_Shoot", "Death"] {
            assert!(m.clip(name).is_some(), "missing {name}");
        }
        // Running moves the pieces; the pose has one matrix per piece.
        let run = m.clip("Run");
        let (a, b) = (m.pose(run, 0.1), m.pose(run, 0.4));
        assert_eq!(a.len(), m.pieces.len());
        assert!(a.iter().zip(&b).any(|(x, y)| !x.abs_diff_eq(*y, 1e-3)));
    }

    #[test]
    fn a_gun_is_one_static_piece() {
        let m = Model::from_glb(RIFLE).unwrap();
        assert_eq!(m.pieces.len(), 1);
        assert!(m.merged().indices.len() > 1000);
        assert!(m.clips.is_empty());
    }
}
