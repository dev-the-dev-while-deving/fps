//! Breach operatives and their kits: two abilities on Z and V with a few charges a round, and an ultimate on X
//! that fills with kills and objective play. Everything here runs in the match on the host, so it is the same
//! for everyone.

use super::*;

/// What an ability does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skill {
    /// A burst of speed the way you are moving (forward if standing still).
    Dash,
    /// A thrown flare that pops after a moment and blinds enemies looking towards it.
    Flash,
    /// A thrown canister that lands and blooms into a cloud nobody can see through.
    Smoke,
    /// A barrier of hard light across the way you face, which stops bodies and bullets for a while.
    Wall,
    /// A thrown dart that sticks where it lands and shows enemies near it to your team.
    Dart,
    /// Heals you over a few seconds.
    Heal,
}

/// What an ultimate does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ultimate {
    /// A sun-strike where the crosshair is.
    Strike,
    /// A line of smoke clouds the way you look.
    Blackout,
    /// Every enemy shows on your team's radar for a while.
    Sweep,
    /// You and teammates near you are healed to full.
    Rally,
}

pub struct Operative {
    pub name: &'static str,
    pub role: &'static str,
    /// Its Z and V abilities with their charges a round, and its ultimate.
    pub z: (Skill, u8),
    pub v: (Skill, u8),
    pub x: Ultimate,
}

pub const OPERATIVES: [Operative; 4] = [
    Operative { name: "Flare", role: "Duelist", z: (Skill::Dash, 2), v: (Skill::Flash, 1), x: Ultimate::Strike },
    Operative { name: "Haze", role: "Controller", z: (Skill::Smoke, 2), v: (Skill::Flash, 1), x: Ultimate::Blackout },
    Operative { name: "Wire", role: "Sentinel", z: (Skill::Dart, 2), v: (Skill::Wall, 1), x: Ultimate::Sweep },
    Operative { name: "Mend", role: "Support", z: (Skill::Heal, 1), v: (Skill::Wall, 1), x: Ultimate::Rally },
];

pub const SKILLS: [Skill; 6] = [Skill::Dash, Skill::Flash, Skill::Smoke, Skill::Wall, Skill::Dart, Skill::Heal];

pub fn skill_name(s: Skill) -> &'static str {
    match s {
        Skill::Dash => "Dash",
        Skill::Flash => "Flare",
        Skill::Smoke => "Smoke",
        Skill::Wall => "Light wall",
        Skill::Dart => "Recon dart",
        Skill::Heal => "Patch",
    }
}

pub fn ultimate_name(u: Ultimate) -> &'static str {
    match u {
        Ultimate::Strike => "Sun-strike",
        Ultimate::Blackout => "Blackout",
        Ultimate::Sweep => "Sweep",
        Ultimate::Rally => "Rally",
    }
}

/// Points an ultimate needs: one a kill, one a plant or defuse.
pub const ULT_COST: u8 = 6;
pub const SMOKE_RADIUS: f32 = 4.2;
pub const SMOKE_TIME: f32 = 15.0;
pub const WALL_WIDTH: f32 = 5.0;
pub const WALL_HEIGHT: f32 = 3.2;
pub const WALL_TIME: f32 = 12.0;
pub const DART_RADIUS: f32 = 15.0;
pub const DART_TIME: f32 = 5.0;
pub const FLASH_REACH: f32 = 30.0;
pub const FLASH_BLIND: f32 = 2.2;
pub const SWEEP_TIME: f32 = 7.0;
const THROW_SPEED: f32 = 17.0;
const THROW_GRAVITY: f32 = 14.0;
const FLASH_FUSE: f32 = 0.7;
const DASH_TIME: f32 = 0.22;
const DASH_SPEED: f32 = 15.0;
const HEAL_RATE: f32 = 20.0;
const HEAL_TIME: f32 = 3.0;

/// Something thrown, in flight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Throw {
    pub kind: Skill,
    pub by: usize,
    pub pos: Vec3,
    pub vel: Vec3,
    /// Seconds of flight so far.
    pub age: f32,
}

/// A smoke cloud: where its middle is, and seconds left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cloud {
    pub at: Vec3,
    pub left: f32,
}

/// A light wall: its middle on the ground, whether it runs along x (else along y), its team, and seconds left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Barrier {
    pub at: Vec3,
    pub along_x: bool,
    pub team: usize,
    pub left: f32,
}

impl Barrier {
    pub fn aabb(&self) -> Aabb {
        let half = if self.along_x { Vec3::new(WALL_WIDTH * 0.5, 0.2, 0.0) } else { Vec3::new(0.2, WALL_WIDTH * 0.5, 0.0) };
        Aabb::new(self.at - half, self.at + half + Vec3::Z * WALL_HEIGHT)
    }
}

/// A recon dart stuck somewhere: where, whose team, and seconds left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dart {
    pub at: Vec3,
    pub team: usize,
    pub left: f32,
}

/// A fighter's kit state.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Kit {
    /// Which operative (an index into [`OPERATIVES`]).
    pub op: usize,
    /// Charges left this round of the Z and V abilities.
    pub charges: [u8; 2],
    /// Ultimate points.
    pub ult: u8,
    /// Seconds left blinded, of a dash, of healing, and of showing on the other team's radar.
    pub blind: f32,
    pub dash: f32,
    pub heal: f32,
    pub shown: f32,
    /// The ability key held last step (abilities go off as the key goes down).
    pub held_was: u8,
}

impl Kit {
    pub fn of(op: usize) -> Kit {
        let o = &OPERATIVES[op % OPERATIVES.len()];
        Kit { op: op % OPERATIVES.len(), charges: [o.z.1, o.v.1], ..Default::default() }
    }

    pub fn operative(&self) -> &'static Operative {
        &OPERATIVES[self.op % OPERATIVES.len()]
    }

    /// A new round: charges back.
    pub fn refill(&mut self) {
        let o = self.operative();
        self.charges = [o.z.1, o.v.1];
        (self.blind, self.dash, self.heal, self.shown) = (0.0, 0.0, 0.0, 0.0);
    }
}

/// Whether the line from `a` to `b` passes through a smoke cloud.
pub fn smoked(clouds: &[Cloud], a: Vec3, b: Vec3) -> bool {
    let d = b - a;
    let len2 = d.length_squared().max(1e-6);
    clouds.iter().any(|c| {
        let r = SMOKE_RADIUS * (1.0 - (-(SMOKE_TIME - c.left) * 3.0).exp()).max(0.2);
        let t = ((c.at - a).dot(d) / len2).clamp(0.0, 1.0);
        (a + d * t - c.at).length() < r
    })
}

impl Match {
    /// Fighter `i` uses an ability key (1 Z, 2 V, 3 X) as it goes down.
    pub(super) fn use_kit(&mut self, i: usize, key: u8, playing: bool) {
        let was = std::mem::replace(&mut self.fighters[i].kit.held_was, key);
        if key == 0 || key == was || !playing || self.mode != Mode::Breach || !self.fighters[i].alive {
            return;
        }
        let o = self.fighters[i].kit.operative();
        match key {
            1 | 2 => {
                let k = key as usize - 1;
                if self.fighters[i].kit.charges[k] == 0 {
                    return;
                }
                let skill = if k == 0 { o.z.0 } else { o.v.0 };
                if self.skill(i, skill) {
                    self.fighters[i].kit.charges[k] -= 1;
                    self.events.push(Event::Ability { by: i, key });
                }
            }
            3 => {
                if self.fighters[i].kit.ult < ULT_COST {
                    return;
                }
                self.fighters[i].kit.ult = 0;
                self.ultimate(i, o.x);
                self.events.push(Event::Ability { by: i, key });
            }
            _ => {}
        }
    }

    /// Does `s` for fighter `i`; false if it could not (a wall with no room).
    fn skill(&mut self, i: usize, s: Skill) -> bool {
        let f = &self.fighters[i];
        let look = f.body.look_dir();
        match s {
            Skill::Dash => {
                self.fighters[i].kit.dash = DASH_TIME;
                true
            }
            Skill::Flash | Skill::Smoke | Skill::Dart => {
                let from = f.eye() + look * 0.4;
                let lob = if s == Skill::Smoke { 0.25 } else { 0.12 };
                let vel = (look + Vec3::Z * lob).normalize() * THROW_SPEED;
                self.throws.push(Throw { kind: s, by: i, pos: from, vel, age: 0.0 });
                true
            }
            Skill::Wall => {
                // Snap to the nearer axis across the way faced, 3 m ahead.
                let yaw = f.body.yaw;
                let ahead = Vec3::new(yaw.cos(), yaw.sin(), 0.0);
                let along_x = ahead.y.abs() > ahead.x.abs();
                let at = Vec3::new(f.body.pos.x, f.body.pos.y, f.body.pos.z) + ahead * 3.0;
                let b = Barrier { at, along_x, team: f.team, left: WALL_TIME };
                // Not on top of anyone.
                let bb = b.aabb();
                let r = crate::RADIUS;
                if self.fighters.iter().any(|o| o.alive && bb.overlaps(&Aabb::new(o.body.pos - Vec3::new(r, r, 0.0), o.body.pos + Vec3::new(r, r, o.body.height)))) {
                    return false;
                }
                self.barriers.push(b);
                self.rebuild_world();
                true
            }
            Skill::Heal => {
                self.fighters[i].kit.heal = HEAL_TIME;
                true
            }
        }
    }

    fn ultimate(&mut self, i: usize, u: Ultimate) {
        match u {
            Ultimate::Strike => {
                let at = self.aim_point(i);
                self.strikes.push(Strike { by: i, at, left: STRIKE_DELAY });
                self.events.push(Event::StrikeCalled { by: i, at });
            }
            Ultimate::Blackout => {
                let f = &self.fighters[i];
                let yaw = f.body.yaw;
                let ahead = Vec3::new(yaw.cos(), yaw.sin(), 0.0);
                for d in [9.0f32, 15.0, 21.0] {
                    let from = f.eye();
                    let far = self.world.raycast(from, ahead, d).map_or(d, |t| (t - 1.0).max(1.0));
                    let p = from + ahead * far;
                    self.clouds.push(Cloud { at: Vec3::new(p.x, p.y, f.body.pos.z + 1.4), left: SMOKE_TIME });
                }
            }
            Ultimate::Sweep => {
                let team = self.fighters[i].team;
                for f in &mut self.fighters {
                    if f.team != team {
                        f.kit.shown = SWEEP_TIME;
                    }
                }
            }
            Ultimate::Rally => {
                let (team, at) = (self.fighters[i].team, self.fighters[i].body.pos);
                for f in &mut self.fighters {
                    if f.alive && f.team == team && (f.body.pos - at).length() < 20.0 {
                        f.health = HEALTH;
                    }
                }
            }
        }
    }

    /// The world's boxes: the map's, and the light walls standing now.
    pub fn rebuild_world(&mut self) {
        self.world.boxes.truncate(self.base_boxes);
        let walls: Vec<Aabb> = self.barriers.iter().map(|b| b.aabb()).collect();
        self.world.boxes.extend(walls);
    }

    /// Before a fighter moves: a dash pushes them along.
    pub(super) fn kit_move(&mut self, i: usize, input: &Input) {
        let f = &mut self.fighters[i];
        if f.kit.dash > 0.0 {
            let yaw = f.body.yaw;
            let (fw, rt) = (input.forward, input.right);
            let ahead = Vec3::new(yaw.cos(), yaw.sin(), 0.0);
            let right = Vec3::new(yaw.sin(), -yaw.cos(), 0.0);
            let wish = ahead * fw + right * rt;
            let dir = if wish.length() > 0.1 { wish.normalize() } else { ahead };
            f.body.vel = Vec3::new(dir.x * DASH_SPEED, dir.y * DASH_SPEED, f.body.vel.z.max(0.0));
        }
    }

    /// Things thrown, clouds, walls and darts move on; timers run down.
    pub(super) fn step_kit(&mut self, dt: f32) {
        for f in &mut self.fighters {
            let k = &mut f.kit;
            k.blind = (k.blind - dt).max(0.0);
            k.dash = (k.dash - dt).max(0.0);
            k.shown = (k.shown - dt).max(0.0);
            if k.heal > 0.0 {
                k.heal -= dt;
                if f.alive {
                    f.health = (f.health + HEAL_RATE * dt).min(HEALTH);
                }
            }
        }
        // In flight: fall, and stop at the first thing hit.
        let mut k = 0;
        while k < self.throws.len() {
            let t = &mut self.throws[k];
            t.age += dt;
            t.vel.z -= THROW_GRAVITY * dt;
            let step = t.vel * dt;
            let len = step.length();
            let hit = if len > 1e-5 { self.world.raycast(t.pos, step / len, len) } else { None };
            let ground = t.pos.z + step.z <= 0.05 && t.vel.z < 0.0 && self.world.raycast(t.pos, Vec3::NEG_Z, 0.3).is_none();
            let t = &mut self.throws[k];
            let landed = hit.is_some() || ground;
            match hit {
                Some(u) => t.pos += step / len * (u - 0.05).max(0.0),
                None => t.pos += step,
            }
            let t = self.throws[k];
            let pops = match t.kind {
                Skill::Flash => t.age >= FLASH_FUSE || landed,
                _ => landed || t.age > 4.0,
            };
            if !pops {
                k += 1;
                continue;
            }
            self.throws.remove(k);
            self.pop(t);
        }
        for c in &mut self.clouds {
            c.left -= dt;
        }
        self.clouds.retain(|c| c.left > 0.0);
        let walls = self.barriers.len();
        for b in &mut self.barriers {
            b.left -= dt;
        }
        self.barriers.retain(|b| b.left > 0.0);
        if self.barriers.len() != walls {
            self.rebuild_world();
        }
        // Darts show enemies they can see.
        for d in &mut self.darts {
            d.left -= dt;
        }
        self.darts.retain(|d| d.left > 0.0);
        for di in 0..self.darts.len() {
            let d = self.darts[di];
            for j in 0..self.fighters.len() {
                let o = &self.fighters[j];
                if o.alive && o.team != d.team && (o.chest() - d.at).length() < DART_RADIUS {
                    let to = o.chest() - d.at;
                    let len = to.length();
                    if self.world.raycast(d.at, to / len.max(1e-3), len).is_none() && !smoked(&self.clouds, d.at, o.chest()) {
                        self.fighters[j].kit.shown = self.fighters[j].kit.shown.max(0.3);
                    }
                }
            }
        }
    }

    /// Something thrown goes off where it is.
    fn pop(&mut self, t: Throw) {
        let team = self.fighters[t.by].team;
        match t.kind {
            Skill::Smoke => {
                let at = Vec3::new(t.pos.x, t.pos.y, t.pos.z.max(0.0) + 1.4);
                self.clouds.push(Cloud { at, left: SMOKE_TIME });
            }
            Skill::Dart => self.darts.push(Dart { at: t.pos, team, left: DART_TIME }),
            Skill::Flash => {
                // Blinds enemies who can see it, most those looking straight at it.
                for f in &mut self.fighters.iter_mut().filter(|f| f.alive && f.team != team) {
                    let to = t.pos - f.eye();
                    let len = to.length();
                    if len > FLASH_REACH || self.world.raycast(f.eye(), to / len.max(1e-3), len).is_some() || smoked(&self.clouds, f.eye(), t.pos) {
                        continue;
                    }
                    let facing = f.body.look_dir().dot(to / len.max(1e-3));
                    let k = ((facing + 0.3) / 1.3).clamp(0.0, 1.0);
                    let blind = FLASH_BLIND * k * (1.0 - len / FLASH_REACH * 0.5);
                    f.kit.blind = f.kit.blind.max(blind);
                }
                self.events.push(Event::Flare { at: t.pos });
            }
            _ => {}
        }
    }
}
