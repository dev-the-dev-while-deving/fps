//! Fighting: rifles, health, bots and a team deathmatch. Deterministic for a given seed and sequence of
//! controls, so the match server can run the same rules.

use crate::{Aabb, Input, Player, World, EYE, STAND_HEIGHT};
use glam::{Vec2, Vec3};

/// Small deterministic random numbers (xorshift).
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 32) as u32
    }
    /// 0..1.
    pub fn f(&mut self) -> f32 {
        self.next_u32() as f32 / u32::MAX as f32
    }
    /// -1..1.
    pub fn signed(&mut self) -> f32 {
        self.f() * 2.0 - 1.0
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u32() as usize) % n.max(1)
    }
}

/// The pulse rifle.
pub const MAG: u32 = 30;
/// Seconds between shots (600 a minute).
pub const FIRE_INTERVAL: f32 = 0.1;
pub const RELOAD_TIME: f32 = 1.8;
pub const DAMAGE: f32 = 24.0;
pub const HEADSHOT: f32 = 2.0;
pub const RANGE: f32 = 150.0;
/// Spread when still and fresh, radians, and how far each shot opens it.
const SPREAD: f32 = 0.004;
const BLOOM: f32 = 0.009;
const BLOOM_MAX: f32 = 0.05;
const MOVE_SPREAD: f32 = 0.012;
pub const HEALTH: f32 = 100.0;
pub const RESPAWN: f32 = 3.0;
/// Health comes back after this long without being hit, at REGEN a second.
const REGEN_DELAY: f32 = 4.0;
const REGEN: f32 = 25.0;
pub const SCORE_TO_WIN: u32 = 30;
/// Seconds the result shows before the next match starts.
pub const BETWEEN_MATCHES: f32 = 8.0;
/// A head is the top of the body.
const HEAD: f32 = 0.26;

/// What a fighter asks for in one step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Controls {
    pub input: Input,
    pub fire: bool,
    pub reload: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gun {
    pub ammo: u32,
    pub cooldown: f32,
    /// Seconds of reload left (0 when not reloading).
    pub reloading: f32,
    pub bloom: f32,
}

impl Default for Gun {
    fn default() -> Self {
        Self { ammo: MAG, cooldown: 0.0, reloading: 0.0, bloom: 0.0 }
    }
}

/// A bot's state of mind.
#[derive(Clone, Debug, Default)]
pub struct Brain {
    goal: Vec3,
    target: Option<usize>,
    /// Seconds until it reacts to a new target, until it next looks around, and of the current burst or pause.
    react: f32,
    scan: f32,
    burst: f32,
    pause: f32,
    strafe: f32,
    strafe_left: f32,
    stuck: f32,
    /// Its aim wanders off the target by this much (yaw, pitch), radians.
    aim_off: Vec2,
    /// 0 (poor) to 1 (sharp).
    skill: f32,
}

#[derive(Clone, Debug)]
pub struct Fighter {
    pub name: String,
    pub team: usize,
    pub body: Player,
    pub health: f32,
    pub alive: bool,
    /// Seconds until respawn while dead; seconds since death in `dead_for`.
    pub respawn_in: f32,
    pub dead_for: f32,
    pub gun: Gun,
    pub kills: u32,
    pub deaths: u32,
    /// Seconds since this fighter last fired and was last hit.
    pub since_shot: f32,
    pub since_hurt: f32,
    pub brain: Option<Brain>,
}

impl Fighter {
    fn new(name: &str, team: usize, at: Vec3, yaw: f32, bot: Option<f32>) -> Self {
        Fighter {
            name: name.into(),
            team,
            body: Player::new(at, yaw),
            health: HEALTH,
            alive: true,
            respawn_in: 0.0,
            dead_for: 0.0,
            gun: Gun::default(),
            kills: 0,
            deaths: 0,
            since_shot: 10.0,
            since_hurt: 10.0,
            brain: bot.map(|skill| Brain { skill, ..Default::default() }),
        }
    }

    /// Where shots leave from: the eye for aiming.
    pub fn eye(&self) -> Vec3 {
        self.body.eye()
    }

    pub fn hitbox(&self) -> Aabb {
        self.body.bounds()
    }

    /// A point to aim at: the chest.
    fn chest(&self) -> Vec3 {
        self.body.pos + Vec3::Z * (self.body.height * 0.72)
    }
}

/// Something that happened this step, for effects, sounds and the kill feed.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Shot { by: usize, from: Vec3, to: Vec3, hit: Option<usize> },
    Hit { by: usize, victim: usize, damage: f32, head: bool },
    Kill { by: usize, victim: usize, head: bool },
    Reload { by: usize },
    Spawn { who: usize },
    MatchOver { winner: usize },
    MatchStart,
}

/// The playable area, for bots to roam.
#[derive(Clone, Copy, Debug)]
pub struct Arena {
    pub min: Vec3,
    pub max: Vec3,
}

pub struct Match {
    pub world: World,
    pub spawns: [Vec<(Vec3, f32)>; 2],
    pub arena: Arena,
    pub fighters: Vec<Fighter>,
    pub score: [u32; 2],
    pub time: f32,
    /// Seconds until the next match while a result is showing.
    pub over_in: Option<f32>,
    pub winner: Option<usize>,
    pub events: Vec<Event>,
    rng: Rng,
}

const NAMES: [[&str; 5]; 2] = [["You", "Vega", "Halo", "Kite", "Rook"], ["Nyx", "Vandal", "Echo", "Jinx", "Sable"]];

impl Match {
    /// A 5 v 5 match: fighter 0 is the human on team 0, everyone else a bot.
    pub fn new(world: World, spawns: [Vec<(Vec3, f32)>; 2], arena: Arena, seed: u64) -> Match {
        let mut rng = Rng::new(seed);
        let mut fighters = Vec::new();
        for team in 0..2 {
            for (i, name) in NAMES[team].iter().enumerate() {
                let (at, yaw) = spawns[team][i % spawns[team].len()];
                let bot = if team == 0 && i == 0 { None } else { Some(0.35 + 0.5 * rng.f()) };
                fighters.push(Fighter::new(name, team, at, yaw, bot));
            }
        }
        let mut m = Match { world, spawns, arena, fighters, score: [0; 2], time: 0.0, over_in: None, winner: None, events: vec![], rng };
        for i in 0..m.fighters.len() {
            m.pick_goal(i);
        }
        m
    }

    /// Advance by `dt` with the human's controls (fighter 0). Events of this step are in `events`.
    pub fn step(&mut self, human: &Controls, dt: f32) {
        self.events.clear();
        self.time += dt;
        if let Some(t) = &mut self.over_in {
            *t -= dt;
            if *t <= 0.0 {
                self.restart();
            }
        }
        let playing = self.over_in.is_none();
        for i in 0..self.fighters.len() {
            let controls = if self.fighters[i].brain.is_some() {
                self.think(i, dt)
            } else {
                *human
            };
            self.act(i, &controls, dt, playing);
        }
    }

    fn restart(&mut self) {
        self.score = [0; 2];
        self.over_in = None;
        self.winner = None;
        for i in 0..self.fighters.len() {
            let f = &mut self.fighters[i];
            f.kills = 0;
            f.deaths = 0;
            self.respawn(i);
        }
        self.events.push(Event::MatchStart);
    }

    fn respawn(&mut self, i: usize) {
        let team = self.fighters[i].team;
        let spots = &self.spawns[team];
        let (at, yaw) = spots[self.rng.below(spots.len())];
        let jitter = Vec3::new(self.rng.signed() * 0.8, self.rng.signed() * 0.8, 0.0);
        let f = &mut self.fighters[i];
        f.body = Player::new(at + jitter, yaw);
        f.health = HEALTH;
        f.alive = true;
        f.gun = Gun::default();
        f.since_hurt = 10.0;
        if let Some(b) = &mut f.brain {
            b.target = None;
        }
        self.pick_goal(i);
        self.events.push(Event::Spawn { who: i });
    }

    fn act(&mut self, i: usize, c: &Controls, dt: f32, playing: bool) {
        {
            let f = &mut self.fighters[i];
            f.since_shot += dt;
            f.since_hurt += dt;
            if !f.alive {
                f.dead_for += dt;
                f.respawn_in -= dt;
                if f.respawn_in <= 0.0 && playing {
                    self.respawn(i);
                }
                return;
            }
            f.body.step(&self.world, &c.input, dt);
            if f.since_hurt > REGEN_DELAY {
                f.health = (f.health + REGEN * dt).min(HEALTH);
            }
            let g = &mut f.gun;
            g.cooldown = (g.cooldown - dt).max(0.0);
            g.bloom = (g.bloom - dt * 0.12).max(0.0);
            if g.reloading > 0.0 {
                g.reloading -= dt;
                if g.reloading <= 0.0 {
                    g.reloading = 0.0;
                    g.ammo = MAG;
                }
            }
        }
        let f = &self.fighters[i];
        if !playing {
            return;
        }
        let wants_reload = (c.reload && f.gun.ammo < MAG) || (c.fire && f.gun.ammo == 0);
        if wants_reload && f.gun.reloading == 0.0 {
            self.fighters[i].gun.reloading = RELOAD_TIME;
            self.events.push(Event::Reload { by: i });
            return;
        }
        if c.fire && f.gun.ammo > 0 && f.gun.cooldown == 0.0 && f.gun.reloading == 0.0 {
            self.fire(i);
        }
    }

    fn fire(&mut self, i: usize) {
        let (from, dir, spread) = {
            let f = &mut self.fighters[i];
            f.gun.ammo -= 1;
            f.gun.cooldown = FIRE_INTERVAL;
            f.since_shot = 0.0;
            let moving = (f.body.speed() / crate::SPRINT_SPEED).min(1.0) + if f.body.on_ground { 0.0 } else { 1.0 };
            // Bots are less steady than people: extra spread, more for weaker ones.
            let shaky = f.brain.as_ref().map_or(0.0, |b| 0.035 - 0.025 * b.skill);
            let spread = SPREAD + f.gun.bloom + MOVE_SPREAD * moving + shaky;
            f.gun.bloom = (f.gun.bloom + BLOOM).min(BLOOM_MAX);
            (f.eye(), f.body.look_dir(), spread)
        };
        let dir = jitter(dir, spread * self.rng.f().sqrt(), self.rng.f() * std::f32::consts::TAU);
        let wall = self.world.raycast(from, dir, RANGE).unwrap_or(RANGE);
        let mut best = (wall, None);
        for (j, o) in self.fighters.iter().enumerate() {
            if j == i || !o.alive || o.team == self.fighters[i].team {
                continue;
            }
            if let Some(t) = o.hitbox().ray(from, dir) {
                if t < best.0 {
                    best = (t, Some(j));
                }
            }
        }
        let to = from + dir * best.0;
        self.events.push(Event::Shot { by: i, from, to, hit: best.1 });
        if let Some(v) = best.1 {
            let top = self.fighters[v].body.pos.z + self.fighters[v].body.height;
            let head = to.z > top - HEAD;
            self.damage(i, v, DAMAGE * if head { HEADSHOT } else { 1.0 }, head);
        }
    }

    fn damage(&mut self, by: usize, victim: usize, amount: f32, head: bool) {
        let v = &mut self.fighters[victim];
        v.health -= amount;
        v.since_hurt = 0.0;
        self.events.push(Event::Hit { by, victim, damage: amount, head });
        // A bot that is shot turns to face whoever shot it.
        if let Some(b) = &mut v.brain {
            if b.target.is_none() {
                b.target = Some(by);
                b.react = 0.25;
            }
        }
        if v.health <= 0.0 && v.alive {
            v.alive = false;
            v.health = 0.0;
            v.deaths += 1;
            v.respawn_in = RESPAWN;
            v.dead_for = 0.0;
            let team = self.fighters[by].team;
            self.fighters[by].kills += 1;
            self.score[team] += 1;
            self.events.push(Event::Kill { by, victim, head });
            if self.score[team] >= SCORE_TO_WIN && self.over_in.is_none() {
                self.over_in = Some(BETWEEN_MATCHES);
                self.winner = Some(team);
                self.events.push(Event::MatchOver { winner: team });
            }
        }
    }

    /// Whether `a` can see `b`'s chest.
    pub fn can_see(&self, a: usize, b: usize) -> bool {
        let (from, to) = (self.fighters[a].eye(), self.fighters[b].chest());
        let d = to - from;
        let len = d.length();
        len < 1e-3 || self.world.raycast(from, d / len, len).is_none()
    }

    fn pick_goal(&mut self, i: usize) {
        let (a, team) = (self.arena, self.fighters[i].team);
        // Push towards the far half of the street, roaming across it.
        let ahead = 0.35 + 0.6 * self.rng.f();
        let x = if team == 0 { a.min.x + (a.max.x - a.min.x) * ahead } else { a.max.x - (a.max.x - a.min.x) * ahead };
        let y = a.min.y + 1.0 + (a.max.y - a.min.y - 2.0) * self.rng.f();
        if let Some(b) = &mut self.fighters[i].brain {
            b.goal = Vec3::new(x, y, 0.0);
            b.stuck = 0.0;
        }
    }

    /// A bot's controls for this step.
    fn think(&mut self, i: usize, dt: f32) -> Controls {
        let mut c = Controls::default();
        if !self.fighters[i].alive {
            return c;
        }
        // Look for the nearest visible enemy now and then.
        let rescan = {
            let b = self.fighters[i].brain.as_mut().unwrap();
            b.scan -= dt;
            b.react -= dt;
            b.burst -= dt;
            b.pause -= dt;
            b.strafe_left -= dt;
            b.scan <= 0.0
        };
        if rescan {
            let me = &self.fighters[i];
            let mut best: Option<(f32, usize)> = None;
            for (j, o) in self.fighters.iter().enumerate() {
                if o.team == me.team || !o.alive {
                    continue;
                }
                let d = (o.body.pos - me.body.pos).length();
                if d < 70.0 && best.is_none_or(|(bd, _)| d < bd) && self.can_see(i, j) {
                    best = Some((d, j));
                }
            }
            let new = best.map(|(_, j)| j);
            let (r1, r2, r3) = (self.rng.f(), self.rng.signed(), self.rng.signed());
            let b = self.fighters[i].brain.as_mut().unwrap();
            b.scan = 0.2 + 0.15 * r1;
            if new != b.target {
                b.target = new;
                b.react = 0.7 - 0.35 * b.skill + 0.2 * r1;
                b.aim_off = Vec2::new(r2, r3 * 0.5) * (0.16 - 0.08 * b.skill);
            }
        }
        let me = self.fighters[i].clone();
        let b = me.brain.as_ref().unwrap();
        let target = b.target.filter(|&t| self.fighters[t].alive);
        let mut yaw = me.body.yaw;
        let mut pitch = me.body.pitch;
        if let Some(t) = target {
            // Turn towards the target, with a wandering error that tightens while it keeps aiming.
            let to = self.fighters[t].chest() - me.eye();
            let want_yaw = to.y.atan2(to.x) + b.aim_off.x;
            let want_pitch = (to.z / to.truncate().length().max(0.1)).atan() + b.aim_off.y;
            let turn = (3.0 + 4.0 * b.skill) * dt;
            yaw += wrap(want_yaw - yaw).clamp(-turn, turn);
            pitch += (want_pitch - pitch).clamp(-turn, turn);
            let aimed = wrap(want_yaw - yaw).abs() < 0.05;
            // Strafe while fighting.
            let (r1, r2) = (self.rng.f(), self.rng.f());
            let b = self.fighters[i].brain.as_mut().unwrap();
            b.aim_off *= (1.0 - dt * (0.8 + 1.5 * b.skill)).max(0.0);
            if b.strafe_left <= 0.0 {
                b.strafe = if r1 < 0.5 { -1.0 } else { 1.0 } * if r2 < 0.3 { 0.0 } else { 1.0 };
                b.strafe_left = 0.5 + r2;
            }
            c.input.right = b.strafe;
            c.input.forward = if to.length() > 25.0 { 0.6 } else { 0.0 };
            if b.react <= 0.0 && aimed {
                if b.burst > 0.0 {
                    c.fire = true;
                } else if b.pause <= 0.0 {
                    b.burst = 0.25 + 0.35 * r1;
                    b.pause = b.burst + 0.45 + 0.6 * r2;
                }
            }
        } else {
            // Walk to the goal; pick another on arrival or when stuck.
            let to = b.goal - me.body.pos;
            if to.truncate().length() < 2.0 {
                self.pick_goal(i);
            } else {
                let want = to.y.atan2(to.x);
                yaw += wrap(want - yaw).clamp(-4.0 * dt, 4.0 * dt);
                pitch *= 1.0 - (3.0 * dt).min(1.0);
                c.input.forward = 1.0;
                c.input.sprint = to.length() > 15.0;
                let slow = me.body.speed() < 1.0;
                let b = self.fighters[i].brain.as_mut().unwrap();
                b.stuck = if slow { b.stuck + dt } else { 0.0 };
                if b.stuck > 0.4 {
                    c.input.jump = true;
                }
                if b.stuck > 1.2 {
                    self.pick_goal(i);
                }
            }
            c.reload = me.gun.ammo < MAG / 2;
        }
        c.input.yaw = yaw;
        c.input.pitch = pitch;
        c
    }
}

fn wrap(a: f32) -> f32 {
    let t = std::f32::consts::TAU;
    (a + std::f32::consts::PI).rem_euclid(t) - std::f32::consts::PI
}

/// `dir` turned off by `angle` radians, around it at `around`.
fn jitter(dir: Vec3, angle: f32, around: f32) -> Vec3 {
    let side = dir.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::Y);
    let up = side.cross(dir);
    (dir + (side * around.cos() + up * around.sin()) * angle.tan()).normalize()
}

impl Aabb {
    /// Distance along a ray (unit `dir`) to where it enters this box, if it does.
    pub fn ray(&self, from: Vec3, dir: Vec3) -> Option<f32> {
        let inv = dir.recip();
        let a = (self.min - from) * inv;
        let b = (self.max - from) * inv;
        let near = a.min(b).max_element();
        let far = a.max(b).min_element();
        (far >= near.max(0.0)).then_some(near.max(0.0))
    }
}

impl World {
    /// Distance to the first solid thing (a box or the ground) along a ray, within `max`.
    pub fn raycast(&self, from: Vec3, dir: Vec3, max: f32) -> Option<f32> {
        let mut best = if dir.z < -1e-6 && from.z >= 0.0 { Some(-from.z / dir.z) } else { None };
        for b in &self.boxes {
            if let Some(t) = b.ray(from, dir) {
                if best.is_none_or(|x| t < x) {
                    best = Some(t);
                }
            }
        }
        best.filter(|&t| t <= max)
    }
}

const _: () = assert!(EYE < STAND_HEIGHT);

#[cfg(test)]
mod tests {
    use super::*;

    fn arena() -> (World, [Vec<(Vec3, f32)>; 2], Arena) {
        let world = World { boxes: vec![Aabb::new(Vec3::new(-1.0, -20.0, 0.0), Vec3::new(0.0, 20.0, 5.0)), Aabb::new(Vec3::new(60.0, -20.0, 0.0), Vec3::new(61.0, 20.0, 5.0))] };
        let spawns = [vec![(Vec3::new(3.0, 0.0, 0.0), 0.0)], vec![(Vec3::new(57.0, 0.0, 0.0), std::f32::consts::PI)]];
        (world, spawns, Arena { min: Vec3::new(0.0, -10.0, 0.0), max: Vec3::new(60.0, 10.0, 0.0) })
    }

    #[test]
    fn rays_hit_boxes_and_the_ground() {
        let b = Aabb::new(Vec3::new(5.0, -1.0, 0.0), Vec3::new(6.0, 1.0, 2.0));
        assert_eq!(b.ray(Vec3::new(0.0, 0.0, 1.0), Vec3::X), Some(5.0));
        assert_eq!(b.ray(Vec3::new(0.0, 0.0, 3.0), Vec3::X), None);
        assert_eq!(b.ray(Vec3::new(0.0, 0.0, 1.0), -Vec3::X), None);
        let w = World { boxes: vec![b] };
        let down = Vec3::new(1.0, 0.0, -1.0).normalize();
        assert!((w.raycast(Vec3::new(0.0, 0.0, 1.0), down, 100.0).unwrap() - 2f32.sqrt()).abs() < 1e-4);
    }

    #[test]
    fn a_held_trigger_empties_the_magazine_then_reloads() {
        let (w, s, a) = arena();
        let mut m = Match::new(w, s, a, 1);
        // Keep the bots out of it: everyone else far away and dead for the test.
        for f in m.fighters.iter_mut().skip(1) {
            f.alive = false;
            f.respawn_in = 1e9;
        }
        let fire = Controls { fire: true, ..Default::default() };
        let mut shots = 0;
        let mut reloads = 0;
        for _ in 0..(60 * 9) {
            m.step(&fire, 1.0 / 60.0);
            shots += m.events.iter().filter(|e| matches!(e, Event::Shot { .. })).count();
            reloads += m.events.iter().filter(|e| matches!(e, Event::Reload { .. })).count();
        }
        // A magazine lasts 3 s and a reload 1.8 s: two magazines and two reloads in 9 s.
        assert!(shots >= 2 * MAG as usize, "{shots} shots");
        assert!(reloads >= 2, "{reloads} reloads");
    }

    #[test]
    fn shots_kill_and_score_and_headshots_hit_harder() {
        let (w, s, a) = arena();
        let mut m = Match::new(w, s, a, 2);
        for f in m.fighters.iter_mut().skip(1) {
            f.alive = false;
            f.respawn_in = 1e9;
        }
        // One enemy standing still 10 m ahead.
        let e = 5;
        m.fighters[e].alive = true;
        m.fighters[e].brain = None;
        m.fighters[e].body = Player::new(Vec3::new(13.0, 0.0, 0.0), 0.0);
        m.fighters[e].body.on_ground = true;
        m.fighters[0].body = Player::new(Vec3::new(3.0, 0.0, 0.0), 0.0);
        // Aim at the head: eye height on both.
        let fire = Controls { fire: true, ..Default::default() };
        let mut head = false;
        for _ in 0..120 {
            m.step(&fire, 1.0 / 60.0);
            for ev in &m.events {
                if let Event::Kill { by: 0, victim, head: h } = ev {
                    assert_eq!(*victim, e);
                    head = *h;
                }
            }
            if m.score[0] == 1 {
                break;
            }
        }
        assert_eq!(m.score, [1, 0]);
        assert!(head, "aimed at eye level, so a headshot");
        assert_eq!(m.fighters[0].kills, 1);
        assert_eq!(m.fighters[e].deaths, 1);
    }

    #[test]
    fn walls_stop_bullets_and_sight() {
        let (mut w, s, a) = arena();
        w.boxes.push(Aabb::new(Vec3::new(8.0, -5.0, 0.0), Vec3::new(9.0, 5.0, 3.0)));
        let mut m = Match::new(w, s, a, 3);
        m.fighters[0].body = Player::new(Vec3::new(3.0, 0.0, 0.0), 0.0);
        m.fighters[5].body = Player::new(Vec3::new(13.0, 0.0, 0.0), 0.0);
        assert!(!m.can_see(0, 5));
        m.fighters[5].body.pos.y = 12.0;
        assert!(m.can_see(0, 5));
    }

    #[test]
    fn bots_fight_a_match_to_the_end() {
        let (w, s, a) = arena();
        let mut m = Match::new(w, s, a, 4);
        // The human idles at spawn; the bots must still finish a match within ten minutes.
        let mut over = false;
        for _ in 0..(60 * 600) {
            m.step(&Controls::default(), 1.0 / 60.0);
            if m.events.iter().any(|e| matches!(e, Event::MatchOver { .. })) {
                over = true;
                break;
            }
        }
        assert!(over, "score {:?} after 10 minutes", m.score);
        assert!(m.score.contains(&SCORE_TO_WIN));
    }
}
