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

/// One kind of gun.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weapon {
    pub name: &'static str,
    pub mag: u32,
    /// Seconds between shots, and to reload.
    pub interval: f32,
    pub reload: f32,
    /// Per pellet, and how many pellets a shot fires.
    pub damage: f32,
    pub pellets: u32,
    pub headshot: f32,
    /// Spread when still and fresh (radians), how much each shot opens it and the most it opens.
    pub spread: f32,
    pub bloom: f32,
    pub bloom_max: f32,
    /// Spread is multiplied by this while aiming down the sights.
    pub aimed: f32,
    pub range: f32,
    /// Damage falls from full at `falloff.0` metres to `falloff.2` of it at `falloff.1`.
    pub falloff: (f32, f32, f32),
    /// Fires while the trigger is held; otherwise once a pull.
    pub auto: bool,
    /// How far the view zooms while aiming.
    pub zoom: f32,
    /// How much moving opens the spread (1 for a rifle; run-and-gun guns less, the sniper more).
    pub run: f32,
    /// Recoil pattern: how far each shot of a spray climbs, and how wide the sway gets once it tops out, radians.
    /// The same every spray, so it can be learned and pulled against.
    pub kick: (f32, f32),
    /// The thickest cover a shot goes through, m (it loses half its damage doing so).
    pub pierce: f32,
}

pub const RIFLE: usize = 0;
pub const SMG: usize = 1;
pub const SCATTERGUN: usize = 2;
pub const SNIPER: usize = 3;
pub const SIDEARM: usize = 4;

/// The five guns everyone carries, in slot order (keys 1 to 5).
pub const WEAPONS: [Weapon; 5] = [
    Weapon { name: "Pulse Rifle", mag: 30, interval: 0.1, reload: 1.8, damage: 24.0, pellets: 1, headshot: 2.0, spread: 0.004, bloom: 0.009, bloom_max: 0.05, aimed: 0.4, range: 150.0, falloff: (40.0, 90.0, 0.7), auto: true, zoom: 1.35, run: 1.0, kick: (0.007, 0.022), pierce: 0.35 },
    Weapon { name: "Vector SMG", mag: 40, interval: 0.065, reload: 1.6, damage: 16.0, pellets: 1, headshot: 1.5, spread: 0.012, bloom: 0.006, bloom_max: 0.06, aimed: 0.6, range: 100.0, falloff: (12.0, 35.0, 0.5), auto: true, zoom: 1.15, run: 0.35, kick: (0.004, 0.016), pierce: 0.2 },
    Weapon { name: "Scattergun", mag: 6, interval: 0.8, reload: 2.4, damage: 14.0, pellets: 8, headshot: 1.5, spread: 0.07, bloom: 0.0, bloom_max: 0.0, aimed: 0.8, range: 45.0, falloff: (7.0, 20.0, 0.25), auto: false, zoom: 1.1, run: 0.15, kick: (0.03, 0.0), pierce: 0.0 },
    Weapon { name: "Rail Sniper", mag: 5, interval: 1.2, reload: 2.6, damage: 90.0, pellets: 1, headshot: 2.5, spread: 0.06, bloom: 0.0, bloom_max: 0.0, aimed: 0.015, range: 300.0, falloff: (300.0, 301.0, 1.0), auto: false, zoom: 3.5, run: 2.5, kick: (0.05, 0.0), pierce: 0.8 },
    Weapon { name: "Sidearm", mag: 12, interval: 0.2, reload: 1.3, damage: 30.0, pellets: 1, headshot: 2.0, spread: 0.006, bloom: 0.012, bloom_max: 0.04, aimed: 0.5, range: 120.0, falloff: (25.0, 60.0, 0.6), auto: false, zoom: 1.25, run: 0.5, kick: (0.012, 0.008), pierce: 0.15 },
];

/// Seconds to put one gun away and bring out another.
pub const SWITCH_TIME: f32 = 0.35;
/// Spread added at a full sprint (times the gun's `run`), and in the air: moving costs accuracy.
const MOVE_SPREAD: f32 = 0.03;
/// Shot damage left after going through cover.
const PIERCED: f32 = 0.5;

/// Where shot `n` of a spray goes, relative to the crosshair: (up, right), radians. It climbs for the first
/// eight shots, then sways left and right at the top.
pub fn recoil(w: &Weapon, n: f32) -> (f32, f32) {
    let up = w.kick.0 * n.min(8.0);
    let sway = ((n - 8.0).max(0.0) * 0.45).sin() * w.kick.1 * ((n - 6.0) / 4.0).clamp(0.0, 1.0);
    (up, sway)
}
pub const HEALTH: f32 = 100.0;
pub const RESPAWN: f32 = 3.0;
/// Spawn protection, s.
pub const SHIELD: f32 = 1.5;
/// Health comes back after this long without being hit, at REGEN a second.
const REGEN_DELAY: f32 = 4.0;
const REGEN: f32 = 25.0;
/// Seconds the result shows before the next match starts.
pub const BETWEEN_MATCHES: f32 = 8.0;
/// A head is the top of the body.
const HEAD: f32 = 0.26;

/// How a match is played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Two teams; the first team to 30 kills wins.
    Team,
    /// Everyone for themselves; the first fighter to 20 kills wins.
    FreeForAll,
}

impl Mode {
    pub fn target(self) -> u32 {
        match self {
            Mode::Team => 30,
            Mode::FreeForAll => 20,
        }
    }
    /// How many fighters (people and bots) a match holds.
    pub fn size(self) -> usize {
        match self {
            Mode::Team => 10,
            Mode::FreeForAll => 8,
        }
    }
    pub fn from_name(name: &str) -> Mode {
        if name.eq_ignore_ascii_case("ffa") || name.eq_ignore_ascii_case("deathmatch") { Mode::FreeForAll } else { Mode::Team }
    }
    pub fn name(self) -> &'static str {
        match self {
            Mode::Team => "tdm",
            Mode::FreeForAll => "ffa",
        }
    }
}

/// What a fighter asks for in one step.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Controls {
    pub input: Input,
    pub fire: bool,
    pub reload: bool,
    /// Aim down the sights (tighter spread, zoom).
    pub aim: bool,
    /// Change to the gun in this slot (1 to 5); 0 keeps the current one.
    pub switch: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gun {
    pub ammo: u32,
    pub cooldown: f32,
    /// Seconds of reload left (0 when not reloading).
    pub reloading: f32,
    pub bloom: f32,
    /// Shots into the current spray (eases back to 0 off the trigger).
    pub spray: f32,
}

impl Gun {
    fn full(w: &Weapon) -> Self {
        Self { ammo: w.mag, cooldown: 0.0, reloading: 0.0, bloom: 0.0, spray: 0.0 }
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
    /// Every gun's state, the one in hand, and seconds left of changing guns.
    pub guns: [Gun; 5],
    pub weapon: usize,
    pub switching: f32,
    /// Whether the trigger was held last step (semi-automatic guns fire once a pull) and the sights are up.
    pub trigger_was: bool,
    pub aiming: bool,
    pub kills: u32,
    pub deaths: u32,
    /// Seconds since this fighter last fired and was last hit.
    pub since_shot: f32,
    pub since_hurt: f32,
    /// Seconds of spawn protection left: no damage taken until it runs out or they fire.
    pub shield: f32,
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
            guns: WEAPONS.map(|w| Gun::full(&w)),
            weapon: RIFLE,
            switching: 0.0,
            trigger_was: false,
            aiming: false,
            kills: 0,
            deaths: 0,
            since_shot: 10.0,
            since_hurt: 10.0,
            shield: 0.0,
            brain: bot.map(|skill| Brain { skill, ..Default::default() }),
        }
    }

    /// The gun in hand.
    pub fn gun(&self) -> &Gun {
        &self.guns[self.weapon]
    }

    pub fn is_bot(&self) -> bool {
        self.brain.is_some()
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
    pub mode: Mode,
    pub fighters: Vec<Fighter>,
    /// Each person's latest controls, by fighter (bots ignore theirs).
    pub controls: Vec<Controls>,
    /// Team kills (team mode).
    pub score: [u32; 2],
    pub time: f32,
    /// Seconds until the next match while a result is showing.
    pub over_in: Option<f32>,
    /// The winning team (team mode) or fighter (free-for-all).
    pub winner: Option<usize>,
    pub events: Vec<Event>,
    rng: Rng,
}

const BOT_NAMES: [&str; 12] = ["Vega", "Nyx", "Halo", "Vandal", "Kite", "Echo", "Rook", "Jinx", "Sable", "Onyx", "Wren", "Ash"];

impl Match {
    /// A match for `people` (fighters 0, 1, ... in that order) with bots filling the other places. In team mode
    /// people alternate between the teams.
    pub fn new(world: World, spawns: [Vec<(Vec3, f32)>; 2], arena: Arena, mode: Mode, people: &[String], seed: u64) -> Match {
        let mut rng = Rng::new(seed);
        let size = mode.size().max(people.len());
        let mut fighters = Vec::new();
        let mut bots = 0;
        for i in 0..size {
            let team = match mode {
                Mode::Team => i % 2,
                Mode::FreeForAll => i,
            };
            let (name, bot) = match people.get(i) {
                Some(n) => (n.clone(), None),
                None => {
                    bots += 1;
                    (BOT_NAMES[(bots - 1) % BOT_NAMES.len()].to_string(), Some(0.35 + 0.5 * rng.f()))
                }
            };
            fighters.push(Fighter::new(&name, team, Vec3::ZERO, 0.0, bot));
        }
        let n = fighters.len();
        let mut m = Match {
            world,
            spawns,
            arena,
            mode,
            fighters,
            controls: vec![Controls::default(); n],
            score: [0; 2],
            time: 0.0,
            over_in: None,
            winner: None,
            events: vec![],
            rng,
        };
        for i in 0..n {
            m.respawn(i);
        }
        m.events.clear();
        m
    }

    /// A person joins mid-match, taking a bot's place (on the smaller team in team mode). Returns their fighter.
    pub fn join(&mut self, name: &str) -> Option<usize> {
        let count = |m: &Match, t: usize| m.fighters.iter().filter(|f| f.team == t && !f.is_bot()).count();
        let team = match self.mode {
            Mode::Team => Some(if count(self, 0) <= count(self, 1) { 0 } else { 1 }),
            Mode::FreeForAll => None,
        };
        let i = self.fighters.iter().position(|f| f.is_bot() && team.is_none_or(|t| f.team == t))
            .or_else(|| self.fighters.iter().position(|f| f.is_bot()))?;
        let f = &mut self.fighters[i];
        f.name = name.to_string();
        f.brain = None;
        f.kills = 0;
        f.deaths = 0;
        self.controls[i] = Controls::default();
        self.respawn(i);
        Some(i)
    }

    /// A person leaves: a bot takes over their place.
    pub fn leave(&mut self, i: usize) {
        if let Some(f) = self.fighters.get_mut(i) {
            if f.brain.is_none() {
                f.brain = Some(Brain { skill: 0.6, ..Default::default() });
                f.name = BOT_NAMES[i % BOT_NAMES.len()].to_string();
                self.pick_goal(i);
            }
        }
    }

    /// The leading score: the top team's (team mode) or the top fighter's kills (free-for-all).
    pub fn lead(&self) -> u32 {
        match self.mode {
            Mode::Team => self.score[0].max(self.score[1]),
            Mode::FreeForAll => self.fighters.iter().map(|f| f.kills).max().unwrap_or(0),
        }
    }

    /// Advance by `dt`, with each person's controls from `controls`. Events of this step are in `events`.
    pub fn step(&mut self, dt: f32) {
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
            let controls = if self.fighters[i].brain.is_some() { self.think(i, dt) } else { self.controls[i] };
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
        let (at, yaw) = match self.mode {
            Mode::Team => {
                let spots = &self.spawns[team];
                spots[self.rng.below(spots.len())]
            }
            // Free-for-all: of a few spots tried, the one furthest from everyone alive.
            Mode::FreeForAll => {
                let all: Vec<(Vec3, f32)> = self.spawns.iter().flatten().copied().collect();
                let mut best = (f32::MIN, all[0]);
                for k in 0..10 {
                    // Half the tries are the map's spawn points, half open ground anywhere in the arena.
                    let s = if k % 2 == 0 { all[self.rng.below(all.len())] } else {
                        let (a, b) = (self.arena.min, self.arena.max);
                        let p = Vec3::new(a.x + (b.x - a.x) * self.rng.f(), a.y + (b.y - a.y) * self.rng.f(), a.z.max(0.0));
                        let room = Aabb::new(p - Vec3::new(0.6, 0.6, -0.05), p + Vec3::new(0.6, 0.6, crate::STAND_HEIGHT + 0.2));
                        if self.world.boxes.iter().any(|b| b.overlaps(&room)) {
                            continue;
                        }
                        let c = (a + b) * 0.5 - p;
                        (p, c.y.atan2(c.x))
                    };
                    let near = self
                        .fighters
                        .iter()
                        .enumerate()
                        .filter(|(j, f)| *j != i && f.alive)
                        .map(|(_, f)| (f.body.pos - s.0).length())
                        .fold(f32::MAX, f32::min);
                    if near > best.0 {
                        best = (near, s);
                    }
                }
                best.1
            }
        };
        let jitter = Vec3::new(self.rng.signed() * 0.8, self.rng.signed() * 0.8, 0.0);
        let pick = self.rng.below(WEAPONS.len());
        let f = &mut self.fighters[i];
        f.body = Player::new(at + jitter, yaw);
        f.health = HEALTH;
        f.alive = true;
        f.guns = WEAPONS.map(|w| Gun::full(&w));
        f.switching = 0.0;
        f.since_hurt = 10.0;
        f.shield = SHIELD;
        if let Some(b) = &mut f.brain {
            b.target = None;
            // Bots carry one favourite gun each life.
            f.weapon = pick;
        }
        self.pick_goal(i);
        self.events.push(Event::Spawn { who: i });
    }

    fn act(&mut self, i: usize, c: &Controls, dt: f32, playing: bool) {
        {
            let f = &mut self.fighters[i];
            f.since_shot += dt;
            f.since_hurt += dt;
            f.shield = (f.shield - dt).max(0.0);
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
            f.switching = (f.switching - dt).max(0.0);
            f.aiming = c.aim && f.switching == 0.0;
            let idle = f.since_shot;
            for (k, g) in f.guns.iter_mut().enumerate() {
                let w = &WEAPONS[k];
                g.cooldown = (g.cooldown - dt).max(0.0);
                g.bloom = (g.bloom - dt * 0.12).max(0.0);
                if idle > w.interval * 1.5 {
                    g.spray = (g.spray - dt * 12.0).max(0.0);
                }
                if g.reloading > 0.0 && k == f.weapon {
                    g.reloading -= dt;
                    if g.reloading <= 0.0 {
                        g.reloading = 0.0;
                        g.ammo = w.mag;
                    }
                }
            }
            let slot = c.switch as usize;
            if (1..=WEAPONS.len()).contains(&slot) && slot - 1 != f.weapon {
                // Changing guns cancels a reload.
                f.guns[f.weapon].reloading = 0.0;
                f.weapon = slot - 1;
                f.switching = SWITCH_TIME;
            }
        }
        let held = c.fire;
        let was = std::mem::replace(&mut self.fighters[i].trigger_was, held);
        let f = &self.fighters[i];
        if !playing || f.switching > 0.0 {
            return;
        }
        let (k, w, g) = (f.weapon, WEAPONS[f.weapon], *f.gun());
        let wants_reload = (c.reload && g.ammo < w.mag) || (c.fire && g.ammo == 0);
        if wants_reload && g.reloading == 0.0 {
            self.fighters[i].guns[k].reloading = w.reload;
            self.events.push(Event::Reload { by: i });
            return;
        }
        let pulled = held && (w.auto || !was);
        if pulled && g.ammo > 0 && g.cooldown == 0.0 && g.reloading == 0.0 {
            self.fire(i);
        }
    }

    fn fire(&mut self, i: usize) {
        let (from, dir, spread, w) = {
            let f = &mut self.fighters[i];
            f.shield = 0.0;
            let w = WEAPONS[f.weapon];
            let aiming = f.aiming;
            let moving = (f.body.speed() / crate::SPRINT_SPEED).min(1.0) + if f.body.on_ground { 0.0 } else { 1.0 };
            // Bots are less steady than people: extra spread, more for weaker ones.
            let shaky = f.brain.as_ref().map_or(0.0, |b| 0.035 - 0.025 * b.skill);
            let g = &mut f.guns[f.weapon];
            g.ammo -= 1;
            g.cooldown = w.interval;
            let mut spread = w.spread + g.bloom + MOVE_SPREAD * moving * w.run;
            if aiming {
                spread *= w.aimed;
            }
            spread += shaky;
            g.bloom = (g.bloom + w.bloom).min(w.bloom_max);
            // The pattern: the view itself climbs part of the way (see the page), the shot goes the rest.
            let (up, right) = recoil(&w, g.spray);
            g.spray += 1.0;
            f.since_shot = 0.0;
            let look = f.body.look_dir();
            let side = look.cross(Vec3::Z).normalize_or_zero();
            let lift = side.cross(look).normalize_or_zero();
            let dir = (look + lift * (up * 0.6) + side * (right * 0.6)).normalize();
            (f.eye(), dir, spread, w)
        };
        // Per victim: total damage, and whether any of it was to the head.
        let mut dealt: Vec<(usize, f32, bool)> = vec![];
        for _ in 0..w.pellets {
            let dir = jitter(dir, spread * self.rng.f().sqrt(), self.rng.f() * std::f32::consts::TAU);
            // Thin cover lets the shot through, weakened: find the first wall, how thick it is, and the next.
            let (wall, through) = match self.world.raycast_box(from, dir, w.range) {
                Some((t, Some(b))) => {
                    let exit = self.world.boxes[b].exit(from, dir).unwrap_or(t);
                    if exit - t <= w.pierce {
                        let next = self.world.raycast(from + dir * (exit + 0.01), dir, w.range).map_or(w.range, |u| u + exit + 0.01);
                        (next.min(w.range), Some(t))
                    } else {
                        (t, None)
                    }
                }
                Some((t, None)) => (t, None),
                None => (w.range, None),
            };
            if let Some(t) = through {
                // Sparks where it went in.
                self.events.push(Event::Shot { by: i, from, to: from + dir * t, hit: None });
            }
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
                let (near, far, least) = w.falloff;
                let k = ((best.0 - near) / (far - near)).clamp(0.0, 1.0);
                let pierced = if through.is_some_and(|t| t < best.0) { PIERCED } else { 1.0 };
                let amount = w.damage * pierced * (1.0 - k * (1.0 - least)) * if head { w.headshot } else { 1.0 };
                match dealt.iter_mut().find(|d| d.0 == v) {
                    Some(d) => {
                        d.1 += amount;
                        d.2 |= head;
                    }
                    None => dealt.push((v, amount, head)),
                }
            }
        }
        for (v, amount, head) in dealt {
            self.damage(i, v, amount, head);
        }
    }

    fn damage(&mut self, by: usize, victim: usize, amount: f32, head: bool) {
        let v = &mut self.fighters[victim];
        if v.shield > 0.0 {
            return;
        }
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
            if team < 2 {
                self.score[team] += 1;
            }
            self.events.push(Event::Kill { by, victim, head });
            let winner = match self.mode {
                Mode::Team => team,
                Mode::FreeForAll => by,
            };
            if self.lead() >= self.mode.target() && self.over_in.is_none() {
                self.over_in = Some(BETWEEN_MATCHES);
                self.winner = Some(winner);
                self.events.push(Event::MatchOver { winner });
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
        let ahead = if self.mode == Mode::FreeForAll { self.rng.f() } else { 0.35 + 0.6 * self.rng.f() };
        let x = if team != 1 { a.min.x + (a.max.x - a.min.x) * ahead } else { a.max.x - (a.max.x - a.min.x) * ahead };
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
            c.aim = true;
            c.input.forward = if to.length() > 25.0 { 0.6 } else { 0.0 };
            if b.react <= 0.0 && aimed {
                if b.burst > 0.0 {
                    // Semi-automatic guns need the trigger let go between shots.
                    c.fire = WEAPONS[me.weapon].auto || !me.trigger_was;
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
            c.reload = me.gun().ammo < WEAPONS[me.weapon].mag / 2;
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

    /// Where a ray leaves the box, if it passes through it.
    pub fn exit(&self, from: Vec3, dir: Vec3) -> Option<f32> {
        let inv = dir.recip();
        let a = (self.min - from) * inv;
        let b = (self.max - from) * inv;
        let near = a.min(b).max_element();
        let far = a.max(b).min_element();
        (far >= near.max(0.0)).then_some(far)
    }
}

impl World {
    /// Like [`World::raycast`], also saying which box was hit (None for the ground).
    pub fn raycast_box(&self, from: Vec3, dir: Vec3, max: f32) -> Option<(f32, Option<usize>)> {
        let mut best = if dir.z < -1e-6 && from.z >= 0.0 { Some((-from.z / dir.z, None)) } else { None };
        for (i, b) in self.boxes.iter().enumerate() {
            if let Some(t) = b.ray(from, dir) {
                if best.is_none_or(|(x, _)| t < x) {
                    best = Some((t, Some(i)));
                }
            }
        }
        best.filter(|&(t, _)| t <= max)
    }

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
        let mut m = Match::new(w, s, a, Mode::Team, &["You".into()], 1);
        // Keep the bots out of it: everyone else far away and dead for the test.
        for f in m.fighters.iter_mut().skip(1) {
            f.alive = false;
            f.respawn_in = 1e9;
        }
        let fire = Controls { fire: true, ..Default::default() };
        let mut shots = 0;
        let mut reloads = 0;
        for _ in 0..(60 * 9) {
            m.controls[0] = fire;
            m.step(1.0 / 60.0);
            shots += m.events.iter().filter(|e| matches!(e, Event::Shot { .. })).count();
            reloads += m.events.iter().filter(|e| matches!(e, Event::Reload { .. })).count();
        }
        // A magazine lasts 3 s and a reload 1.8 s: two magazines and two reloads in 9 s.
        assert!(shots >= 2 * WEAPONS[RIFLE].mag as usize, "{shots} shots");
        assert!(reloads >= 2, "{reloads} reloads");
    }

    #[test]
    fn shots_kill_and_score_and_headshots_hit_harder() {
        let (w, s, a) = arena();
        let mut m = Match::new(w, s, a, Mode::Team, &["You".into()], 2);
        for f in m.fighters.iter_mut().skip(1) {
            f.alive = false;
            f.respawn_in = 1e9;
        }
        // One enemy standing still 10 m ahead.
        let e = 1;
        m.fighters[e].alive = true;
        m.fighters[e].brain = None;
        m.fighters[e].shield = 0.0;
        m.fighters[e].body = Player::new(Vec3::new(13.0, 0.0, 0.0), 0.0);
        m.fighters[e].body.on_ground = true;
        m.fighters[0].body = Player::new(Vec3::new(3.0, 0.0, 0.0), 0.0);
        // Aim at the head: eye height on both.
        let fire = Controls { fire: true, ..Default::default() };
        let mut head = false;
        for _ in 0..120 {
            m.controls[0] = fire;
            m.step(1.0 / 60.0);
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
        let mut m = Match::new(w, s, a, Mode::Team, &["You".into()], 3);
        m.fighters[0].body = Player::new(Vec3::new(3.0, 0.0, 0.0), 0.0);
        m.fighters[1].body = Player::new(Vec3::new(13.0, 0.0, 0.0), 0.0);
        assert!(!m.can_see(0, 1));
        m.fighters[1].body.pos.y = 12.0;
        assert!(m.can_see(0, 1));
    }

    #[test]
    fn bots_fight_a_match_to_the_end() {
        let (w, s, a) = arena();
        let mut m = Match::new(w, s, a, Mode::Team, &["You".into()], 4);
        // The human idles at spawn; the bots must still finish a match within ten minutes.
        let mut over = false;
        for _ in 0..(60 * 600) {
            m.step(1.0 / 60.0);
            if m.events.iter().any(|e| matches!(e, Event::MatchOver { .. })) {
                over = true;
                break;
            }
        }
        assert!(over, "score {:?} after 10 minutes", m.score);
        assert!(m.score.contains(&Mode::Team.target()));
    }

    #[test]
    fn semi_automatic_guns_fire_once_a_pull() {
        let (w, s, a) = arena();
        let mut m = Match::new(w, s, a, Mode::Team, &["You".into()], 5);
        for f in m.fighters.iter_mut().skip(1) {
            f.alive = false;
            f.respawn_in = 1e9;
        }
        m.controls[0] = Controls { switch: 5, ..Default::default() };
        m.step(1.0 / 60.0);
        assert_eq!(m.fighters[0].weapon, SIDEARM);
        m.controls[0] = Controls::default();
        for _ in 0..30 {
            m.step(1.0 / 60.0);
        }
        let mut shots = 0;
        for k in 0..120 {
            m.controls[0] = Controls { fire: true, ..Default::default() };
            m.step(1.0 / 60.0);
            shots += m.events.iter().filter(|e| matches!(e, Event::Shot { .. })).count();
            let _ = k;
        }
        assert_eq!(shots, 1, "held trigger, one shot");
        m.controls[0] = Controls::default();
        m.step(1.0 / 60.0);
        m.controls[0] = Controls { fire: true, ..Default::default() };
        m.step(1.0 / 60.0);
        assert!(m.events.iter().any(|e| matches!(e, Event::Shot { .. })), "pulled again, fires again");
    }

    #[test]
    fn a_scattergun_blast_is_eight_pellets_and_kills_up_close() {
        let (w, s, a) = arena();
        let mut m = Match::new(w, s, a, Mode::Team, &["You".into()], 6);
        for f in m.fighters.iter_mut().skip(1) {
            f.alive = false;
            f.respawn_in = 1e9;
        }
        let e = 1;
        m.fighters[e].alive = true;
        m.fighters[e].brain = None;
        m.fighters[e].shield = 0.0;
        m.fighters[e].body = Player::new(Vec3::new(6.0, 0.0, 0.0), 0.0);
        m.fighters[0].body = Player::new(Vec3::new(3.0, 0.0, 0.0), 0.0);
        m.fighters[0].weapon = SCATTERGUN;
        m.controls[0] = Controls { fire: true, ..Default::default() };
        m.step(1.0 / 60.0);
        assert_eq!(m.events.iter().filter(|e| matches!(e, Event::Shot { .. })).count(), 8);
        assert!(!m.fighters[e].alive, "a point-blank blast kills");
    }

    /// One enemy 10 m ahead of fighter 0 with a wall `thick` m thick between, fighter 0 with the rifle.
    fn wall_between(thick: f32) -> Match {
        let (mut w, s, a) = arena();
        w.boxes.push(Aabb::new(Vec3::new(8.0, -3.0, 0.0), Vec3::new(8.0 + thick, 3.0, 3.0)));
        let mut m = Match::new(w, s, a, Mode::Team, &["You".into()], 4);
        for f in m.fighters.iter_mut().skip(1) {
            f.alive = false;
            f.respawn_in = 1e9;
        }
        m.fighters[1].alive = true;
        m.fighters[1].brain = None;
        m.fighters[1].shield = 0.0;
        m.fighters[1].body = Player::new(Vec3::new(13.0, 0.0, 0.0), 0.0);
        m.fighters[0].body = Player::new(Vec3::new(3.0, 0.0, 0.0), 0.0);
        m.fighters[0].weapon = RIFLE;
        m
    }

    #[test]
    fn shots_go_through_thin_cover_weakened_but_not_thick_walls() {
        for (thick, through) in [(0.2, true), (2.0, false)] {
            let mut m = wall_between(thick);
            m.controls[0] = Controls { fire: true, input: Input { pitch: -0.05, ..Default::default() }, ..Default::default() };
            m.step(1.0 / 60.0);
            let hit = m.events.iter().find_map(|e| match e { Event::Hit { damage, .. } => Some(*damage), _ => None });
            if through {
                let d = hit.expect("a shot through thin cover hits");
                assert!(d < WEAPONS[RIFLE].damage * 0.6, "and loses damage ({d})");
            } else {
                assert!(hit.is_none(), "a thick wall stops the shot");
            }
        }
    }

    #[test]
    fn the_recoil_pattern_climbs_then_sways_the_same_every_spray() {
        let w = &WEAPONS[RIFLE];
        let p: Vec<(f32, f32)> = (0..20).map(|n| recoil(w, n as f32)).collect();
        assert_eq!(p[0], (0.0, 0.0), "the first shot goes where you aim");
        assert!(p[1].0 < p[4].0 && p[4].0 < p[8].0, "it climbs");
        assert_eq!(p[12].0, p[8].0, "then holds height");
        assert!(p[12].1.abs() > 0.005 && p.iter().any(|q| q.1 < -0.005), "and sways both ways");
        assert_eq!(p, (0..20).map(|n| recoil(w, n as f32)).collect::<Vec<_>>());
    }

    #[test]
    fn spray_resets_after_letting_go() {
        let mut m = wall_between(0.0);
        m.world.boxes.pop();
        m.controls[0] = Controls { fire: true, ..Default::default() };
        for _ in 0..40 {
            m.step(1.0 / 60.0);
        }
        assert!(m.fighters[0].gun().spray >= 5.0);
        m.controls[0] = Controls::default();
        for _ in 0..60 {
            m.step(1.0 / 60.0);
        }
        assert_eq!(m.fighters[0].gun().spray, 0.0);
    }

    #[test]
    fn spawn_protection_holds_until_it_runs_out_or_they_fire() {
        let (w, s, a) = arena();
        let mut m = Match::new(w, s, a, Mode::Team, &["You".into()], 9);
        assert!(m.fighters[1].shield > 0.0);
        m.damage(0, 1, 50.0, false);
        assert_eq!(m.fighters[1].health, HEALTH, "a fresh spawn takes no damage");
        m.fighters[1].shield = 0.0;
        m.damage(0, 1, 50.0, false);
        assert_eq!(m.fighters[1].health, HEALTH - 50.0);
    }

    #[test]
    fn free_for_all_ends_when_someone_reaches_twenty() {
        let (w, s, a) = arena();
        let mut m = Match::new(w, s, a, Mode::FreeForAll, &["You".into(), "Friend".into()], 7);
        assert_eq!(m.fighters.len(), 8);
        assert_ne!(m.fighters[0].team, m.fighters[1].team);
        let mut over = None;
        for _ in 0..(60 * 900) {
            m.step(1.0 / 60.0);
            if let Some(Event::MatchOver { winner }) = m.events.iter().find(|e| matches!(e, Event::MatchOver { .. })) {
                over = Some(*winner);
                break;
            }
        }
        let w = over.expect("someone wins within 15 minutes");
        assert_eq!(m.fighters[w].kills, 20);
    }

    #[test]
    fn people_join_and_leave_in_place_of_bots() {
        let (w, s, a) = arena();
        let mut m = Match::new(w, s, a, Mode::Team, &["You".into()], 8);
        let id = m.join("Friend").unwrap();
        assert_eq!(m.fighters[id].team, 1, "the emptier team");
        assert!(!m.fighters[id].is_bot());
        m.leave(id);
        assert!(m.fighters[id].is_bot());
    }
}
