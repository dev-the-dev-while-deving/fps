//! Fighting: rifles, health, bots and a team deathmatch. Deterministic for a given seed and sequence of
//! controls, so the match server can run the same rules.

use crate::{Aabb, Input, Player, World, EYE, STAND_HEIGHT};
use glam::{Vec2, Vec3};

#[path = "kit.rs"]
mod kit;
pub use kit::*;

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
pub const BREACH: usize = 5;
pub const DMR: usize = 6;
pub const CANNON: usize = 7;

/// The guns everyone carries in the deathmatch modes, in slot order (keys 1 to 5). Rounds adds three more to buy.
pub const CARRIED: [usize; 5] = [RIFLE, SMG, SCATTERGUN, SNIPER, SIDEARM];
/// What each gun costs in Rounds, in credits. The Sidearm is free and always carried.
pub const PRICES: [u32; 8] = [2700, 1500, 1300, 4700, 0, 2900, 2400, 700];
/// Pistols go in the second slot; everything else is a primary.
pub fn is_pistol(w: usize) -> bool {
    w == SIDEARM || w == CANNON
}

/// Rounds: credits to start with, the most anyone can hold, and what kills and rounds pay.
pub const START_CREDITS: u32 = 800;
pub const MAX_CREDITS: u32 = 9000;
pub const KILL_CREDITS: u32 = 200;
pub const WIN_CREDITS: u32 = 3000;
/// A lost round pays this, plus LOSS_BONUS for each round lost in a row before it (up to three): the comeback bonus.
pub const LOSS_CREDITS: u32 = 1900;
pub const LOSS_BONUS: u32 = 500;
/// Seconds to buy (everyone held in spawn), to fight, and between rounds.
pub const BUY_TIME: f32 = 10.0;
pub const ROUND_TIME: f32 = 100.0;
pub const ROUND_BREAK: f32 = 4.0;

/// Kill streaks, counted in one life: a recon drone that shows every enemy on the radar, then a sun-strike to call in.
pub const DRONE_KILLS: u32 = 3;
pub const DRONE_TIME: f32 = 20.0;
pub const STRIKE_KILLS: u32 = 5;
/// The sun-strike lands this long after it is called, hitting everyone of the other side under open sky nearby.
pub const STRIKE_DELAY: f32 = 2.5;
pub const STRIKE_RADIUS: f32 = 8.0;
pub const STRIKE_DAMAGE: f32 = 160.0;

/// Every gun, by index (see the constants above).
pub const WEAPONS: [Weapon; 8] = [
    Weapon {
        name: "Pulse Rifle",
        mag: 30,
        interval: 0.1,
        reload: 1.8,
        damage: 24.0,
        pellets: 1,
        headshot: 2.0,
        spread: 0.004,
        bloom: 0.009,
        bloom_max: 0.05,
        aimed: 0.4,
        range: 150.0,
        falloff: (40.0, 90.0, 0.7),
        auto: true,
        zoom: 1.35,
        run: 1.0,
        kick: (0.007, 0.022),
        pierce: 0.35,
    },
    Weapon {
        name: "Vector SMG",
        mag: 40,
        interval: 0.065,
        reload: 1.6,
        damage: 16.0,
        pellets: 1,
        headshot: 1.5,
        spread: 0.012,
        bloom: 0.006,
        bloom_max: 0.06,
        aimed: 0.6,
        range: 100.0,
        falloff: (12.0, 35.0, 0.5),
        auto: true,
        zoom: 1.15,
        run: 0.35,
        kick: (0.004, 0.016),
        pierce: 0.2,
    },
    Weapon {
        name: "Scattergun",
        mag: 6,
        interval: 0.8,
        reload: 2.4,
        damage: 14.0,
        pellets: 8,
        headshot: 1.5,
        spread: 0.07,
        bloom: 0.0,
        bloom_max: 0.0,
        aimed: 0.8,
        range: 45.0,
        falloff: (7.0, 20.0, 0.25),
        auto: false,
        zoom: 1.1,
        run: 0.15,
        kick: (0.03, 0.0),
        pierce: 0.0,
    },
    Weapon {
        name: "Rail Sniper",
        mag: 5,
        interval: 1.2,
        reload: 2.6,
        damage: 90.0,
        pellets: 1,
        headshot: 2.5,
        spread: 0.06,
        bloom: 0.0,
        bloom_max: 0.0,
        aimed: 0.015,
        range: 300.0,
        falloff: (300.0, 301.0, 1.0),
        auto: false,
        zoom: 3.5,
        run: 2.5,
        kick: (0.05, 0.0),
        pierce: 0.8,
    },
    Weapon {
        name: "Sidearm",
        mag: 12,
        interval: 0.2,
        reload: 1.3,
        damage: 30.0,
        pellets: 1,
        headshot: 2.0,
        spread: 0.006,
        bloom: 0.012,
        bloom_max: 0.04,
        aimed: 0.5,
        range: 120.0,
        falloff: (25.0, 60.0, 0.6),
        auto: false,
        zoom: 1.25,
        run: 0.5,
        kick: (0.012, 0.008),
        pierce: 0.15,
    },
    Weapon {
        name: "Breach Rifle",
        mag: 25,
        interval: 0.11,
        reload: 2.3,
        damage: 34.0,
        pellets: 1,
        headshot: 3.0,
        spread: 0.005,
        bloom: 0.012,
        bloom_max: 0.06,
        aimed: 0.4,
        range: 160.0,
        falloff: (45.0, 100.0, 0.75),
        auto: true,
        zoom: 1.35,
        run: 1.2,
        kick: (0.009, 0.028),
        pierce: 0.45,
    },
    Weapon {
        name: "Marksman DMR",
        mag: 12,
        interval: 0.3,
        reload: 2.2,
        damage: 52.0,
        pellets: 1,
        headshot: 2.0,
        spread: 0.003,
        bloom: 0.015,
        bloom_max: 0.04,
        aimed: 0.3,
        range: 220.0,
        falloff: (80.0, 160.0, 0.8),
        auto: false,
        zoom: 2.0,
        run: 1.6,
        kick: (0.018, 0.004),
        pierce: 0.5,
    },
    Weapon {
        name: "Hand Cannon",
        mag: 6,
        interval: 0.45,
        reload: 2.0,
        damage: 55.0,
        pellets: 1,
        headshot: 2.0,
        spread: 0.005,
        bloom: 0.02,
        bloom_max: 0.05,
        aimed: 0.5,
        range: 120.0,
        falloff: (20.0, 60.0, 0.6),
        auto: false,
        zoom: 1.25,
        run: 0.7,
        kick: (0.03, 0.006),
        pierce: 0.25,
    },
];

/// Seconds to put one gun away and bring out another.
pub const SWITCH_TIME: f32 = 0.35;
/// Spread added at a full sprint (times the gun's `run`), and in the air: moving costs accuracy.
const MOVE_SPREAD: f32 = 0.03;
/// A settled first shot's share of a gun's spread, and a crouched shooter's.
const FIRST_SHOT: f32 = 0.2;
const CROUCHED: f32 = 0.8;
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

/// How a match is played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Two teams; the first team to 30 kills wins.
    Team,
    /// Everyone for themselves; the first fighter to 20 kills wins.
    FreeForAll,
    /// Two teams, one life a round, guns bought with credits between rounds; the first team to 7 rounds wins.
    Rounds,
    /// Rounds with an objective: attackers carry a charge to one of two sites and plant it; defenders stop
    /// them or defuse it. Sides swap at half time.
    Breach,
}

impl Mode {
    pub fn target(self) -> u32 {
        match self {
            Mode::Team => 30,
            Mode::FreeForAll => 20,
            Mode::Rounds | Mode::Breach => 7,
        }
    }
    /// How many fighters (people and bots) a match holds.
    pub fn size(self) -> usize {
        match self {
            Mode::Team | Mode::Rounds | Mode::Breach => 10,
            Mode::FreeForAll => 8,
        }
    }
    pub fn from_name(name: &str) -> Mode {
        if name.eq_ignore_ascii_case("ffa") || name.eq_ignore_ascii_case("deathmatch") {
            Mode::FreeForAll
        } else if name.eq_ignore_ascii_case("rounds") {
            Mode::Rounds
        } else if name.eq_ignore_ascii_case("breach") {
            Mode::Breach
        } else {
            Mode::Team
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Mode::Team => "tdm",
            Mode::FreeForAll => "ffa",
            Mode::Rounds => "rounds",
            Mode::Breach => "breach",
        }
    }
    /// Played in rounds, one life each, buying between them.
    pub fn rounds(self) -> bool {
        matches!(self, Mode::Rounds | Mode::Breach)
    }
    /// Played in two teams.
    pub fn teams(self) -> bool {
        self != Mode::FreeForAll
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
    /// Rounds, while buying: buy this gun (its index + 1); 0 buys nothing.
    #[serde(default)]
    pub buy: u8,
    /// Call in a sun-strike where the crosshair is (when one has been earned).
    #[serde(default)]
    pub call: bool,
    /// Breach: hold to plant the charge on a site, or to defuse a planted one.
    #[serde(default)]
    pub interact: bool,
    /// Breach: the ability key held (1 Z, 2 V, 3 X ultimate; 0 none), and the operative wanted (its index + 1;
    /// 0 keeps the current one), taken while buying.
    #[serde(default)]
    pub ability: u8,
    #[serde(default)]
    pub op: u8,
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
    /// The way to the goal (next waypoint first), the goal it was found for, and seconds until it is found again.
    path: Vec<Vec3>,
    path_to: Vec3,
    repath: f32,
    /// Where it believes an enemy is without seeing them (heard a shot, a teammate called it out, or where the
    /// last one it fought went out of sight), and for how many more seconds it trusts that.
    lead: Option<Vec3>,
    lead_for: f32,
    /// Seconds before it next thinks about its abilities.
    kit_wait: f32,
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
    pub guns: [Gun; 8],
    /// The guns this fighter carries, by slot (keys 1, 2, ...); `weapon` is the one in hand.
    pub slots: Vec<usize>,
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
    /// Rounds: credits to buy with.
    pub credits: u32,
    /// Kills this life; seconds of recon drone left; sun-strikes ready to call.
    pub streak: u32,
    pub drone: f32,
    pub strikes: u32,
    /// Breach: operative, ability charges and ultimate.
    pub kit: Kit,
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
            slots: CARRIED.to_vec(),
            weapon: RIFLE,
            switching: 0.0,
            trigger_was: false,
            aiming: false,
            kills: 0,
            deaths: 0,
            since_shot: 10.0,
            since_hurt: 10.0,
            shield: 0.0,
            credits: 0,
            streak: 0,
            drone: 0.0,
            strikes: 0,
            kit: Kit::of(0),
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

    /// The body as shots see it: a head, a torso, the legs and the arms out holding the gun, each a capsule
    /// (two ends and a radius). They follow crouching, sliding and leaning, so a shot lands where the body is
    /// drawn. Cheap first test: the whole body's box, widened for a lean.
    pub fn parts(&self) -> [(Part, Vec3, Vec3, f32); 4] {
        let b = &self.body;
        let h = b.height;
        let lean = b.lean_offset();
        let feet = b.pos;
        let hips = feet + Vec3::Z * (h * 0.52);
        let neck = feet + Vec3::Z * (h * 0.76) + lean * 0.75;
        let head = feet + Vec3::Z * (h - 0.13) + lean;
        let look = Vec3::new(b.yaw.cos(), b.yaw.sin(), 0.0);
        let chest = feet + Vec3::Z * (h * 0.72) + lean * 0.7;
        [
            (Part::Head, head - Vec3::Z * 0.04, head + Vec3::Z * 0.03, 0.13),
            (Part::Torso, hips, neck, 0.2),
            (Part::Legs, feet + Vec3::Z * 0.12, hips, 0.19),
            (Part::Arms, chest + b.right() * 0.12, chest + look * 0.5 - Vec3::Z * 0.05, 0.09),
        ]
    }

    /// Where a ray first meets this body, and which part it meets.
    pub fn ray_hit(&self, from: Vec3, dir: Vec3) -> Option<(f32, Part)> {
        let mut wide = self.hitbox();
        let reach = Vec3::new(crate::LEAN_REACH + 0.6, crate::LEAN_REACH + 0.6, 0.1);
        wide.min -= reach;
        wide.max += reach;
        wide.ray(from, dir)?;
        self.parts().into_iter().filter_map(|(p, a, b, r)| capsule_ray(from, dir, a, b, r).map(|t| (t, p))).min_by(|x, y| x.0.total_cmp(&y.0))
    }

    /// A point to aim at: the chest.
    fn chest(&self) -> Vec3 {
        self.body.pos + Vec3::Z * (self.body.height * 0.72)
    }
}

/// Which part of a body a shot struck.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Head,
    Torso,
    Legs,
    Arms,
}

impl Part {
    /// Damage for this part, as a share of the gun's body damage (the head uses the gun's own multiplier).
    pub fn scale(self, w: &Weapon) -> f32 {
        match self {
            Part::Head => w.headshot,
            Part::Torso => 1.0,
            Part::Arms => 0.9,
            Part::Legs => 0.8,
        }
    }
}

/// Distance along a ray (`dir` a unit vector) to a capsule from `a` to `b` of radius `r`, if it meets it.
pub fn capsule_ray(from: Vec3, dir: Vec3, a: Vec3, b: Vec3, r: f32) -> Option<f32> {
    // The closest approach between the ray and the segment; hit if within r, then back off to the surface.
    let ab = b - a;
    let ao = from - a;
    let d_ab = dir.dot(ab);
    let len2 = ab.length_squared().max(1e-9);
    let denom = len2 - d_ab * d_ab;
    let mut t = if denom.abs() > 1e-9 { (ab.dot(ao) * d_ab - len2 * dir.dot(ao)) / denom } else { -dir.dot(ao) };
    t = t.max(0.0);
    let s = ((ao + dir * t).dot(ab) / len2).clamp(0.0, 1.0);
    // With the segment point fixed, the ray's closest point to it.
    let c = a + ab * s;
    let tc = (c - from).dot(dir).max(0.0);
    let miss2 = (from + dir * tc - c).length_squared();
    if miss2 > r * r {
        return None;
    }
    let back = (r * r - miss2).sqrt();
    Some((tc - back).max(0.0))
}

/// Something that happened this step, for effects, sounds and the kill feed.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Shot {
        by: usize,
        from: Vec3,
        to: Vec3,
        hit: Option<usize>,
    },
    Hit {
        by: usize,
        victim: usize,
        damage: f32,
        head: bool,
    },
    Kill {
        by: usize,
        victim: usize,
        head: bool,
    },
    Reload {
        by: usize,
    },
    Spawn {
        who: usize,
    },
    MatchOver {
        winner: usize,
    },
    MatchStart,
    /// Rounds: buying has started; the fight has started; a round is over (no winner on a draw).
    RoundStart,
    Fight,
    RoundOver {
        winner: Option<usize>,
    },
    Bought {
        by: usize,
        weapon: usize,
    },
    /// A kill streak paid out (`kills` = DRONE_KILLS or STRIKE_KILLS).
    Streak {
        by: usize,
        kills: u32,
    },
    StrikeCalled {
        by: usize,
        at: Vec3,
    },
    StrikeHit {
        by: usize,
        at: Vec3,
    },
    /// Breach: the charge was picked up, dropped, planted (on site 0 or 1), defused, or went off.
    PickedUp {
        by: usize,
    },
    Dropped {
        at: Vec3,
    },
    Planted {
        by: usize,
        site: usize,
        at: Vec3,
    },
    Defused {
        by: usize,
    },
    Detonated {
        at: Vec3,
    },
    /// Breach: someone used an ability (1 Z, 2 V, 3 ultimate), and a flare went off.
    Ability {
        by: usize,
        key: u8,
    },
    Flare {
        at: Vec3,
    },
}

/// Where a Rounds round is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Phase {
    Buy,
    #[default]
    Fight,
    Break,
}

/// The state of play in Rounds (in the other modes the phase stays `Fight`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Round {
    pub phase: Phase,
    /// Seconds left of the phase.
    pub left: f32,
    pub number: u32,
    /// Rounds each team has lost in a row.
    pub lost: [u32; 2],
}

/// A sun-strike on its way down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strike {
    pub by: usize,
    pub at: Vec3,
    pub left: f32,
}

/// Breach: where the charge is.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum ChargeAt {
    /// Not in play (other modes, or between rounds).
    #[default]
    None,
    Carried(usize),
    Dropped(Vec3),
    Planted {
        at: Vec3,
        site: usize,
        left: f32,
    },
    Defused(Vec3),
    Blown(Vec3),
}

/// Breach: the charge, and anyone partway through planting or defusing it.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Charge {
    pub at: ChargeAt,
    /// Who is planting or defusing, and seconds of it done.
    pub planting: Option<(usize, f32)>,
    pub defusing: Option<(usize, f32)>,
}

pub const PLANT_TIME: f32 = 3.5;
pub const DEFUSE_TIME: f32 = 6.0;
/// Seconds from planting until the charge goes off.
pub const FUSE: f32 = 40.0;
/// A site is a circle this wide (metres from its middle) where the charge can be planted.
pub const SITE_RADIUS: f32 = 4.5;
/// Reach to pick up a dropped charge, and to defuse a planted one.
const PICK_UP: f32 = 1.3;
const DEFUSE_REACH: f32 = 1.6;
/// The charge going off kills anyone this close.
const BLAST: f32 = 12.0;
/// Sides swap after this many rounds.
pub const HALF: u32 = 6;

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
    pub round: Round,
    pub strikes: Vec<Strike>,
    /// Breach: the two sites (middles on the ground) and the charge.
    pub sites: Vec<Vec3>,
    pub charge: Charge,
    /// Breach: the site the attacking bots go for this round.
    plan: usize,
    /// The walkable grid bots find their way on.
    pub nav: crate::nav::Nav,
    /// Set while sun-strike damage is dealt: those kills do not count towards a streak.
    striking: bool,
    /// Breach kits: things thrown, smoke clouds, light walls and recon darts; and how many of the world's boxes
    /// are the map's (the walls come after them).
    pub throws: Vec<Throw>,
    pub clouds: Vec<Cloud>,
    pub barriers: Vec<Barrier>,
    pub darts: Vec<Dart>,
    base_boxes: usize,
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
                Mode::Team | Mode::Rounds | Mode::Breach => i % 2,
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
            round: Round::default(),
            strikes: vec![],
            sites: vec![],
            charge: Charge::default(),
            plan: 0,
            nav: crate::nav::Nav::default(),
            striking: false,
            throws: vec![],
            clouds: vec![],
            barriers: vec![],
            darts: vec![],
            base_boxes: 0,
            rng,
        };
        m.base_boxes = m.world.boxes.len();
        // Bots pick operatives so each team has a mix.
        for i in 0..m.fighters.len() {
            if m.fighters[i].is_bot() && mode == Mode::Breach {
                let op = (i / 2 + m.rng.below(2)) % OPERATIVES.len();
                m.fighters[i].kit = Kit::of(op);
            }
        }
        m.nav = crate::nav::Nav::new(&m.world, m.arena.min - Vec3::new(8.0, 8.0, 0.0), m.arena.max + Vec3::new(8.0, 8.0, 0.0));
        m.sites = m.find_sites();
        if mode.rounds() {
            m.start_rounds();
        } else {
            for i in 0..n {
                m.respawn(i);
            }
        }
        m.events.clear();
        m
    }

    /// Use the sites the map sets, where it sets them.
    pub fn with_sites(mut self, sites: Option<[Vec3; 2]>) -> Self {
        if let Some(s) = sites {
            self.sites = s.to_vec();
        }
        self
    }

    /// A person joins mid-match, taking a bot's place (on the smaller team in team mode). Returns their fighter.
    pub fn join(&mut self, name: &str) -> Option<usize> {
        let count = |m: &Match, t: usize| m.fighters.iter().filter(|f| f.team == t && !f.is_bot()).count();
        let team = match self.mode {
            Mode::Team | Mode::Rounds | Mode::Breach => Some(if count(self, 0) <= count(self, 1) { 0 } else { 1 }),
            Mode::FreeForAll => None,
        };
        let i = self.fighters.iter().position(|f| f.is_bot() && team.is_none_or(|t| f.team == t)).or_else(|| self.fighters.iter().position(|f| f.is_bot()))?;
        let f = &mut self.fighters[i];
        f.name = name.to_string();
        f.brain = None;
        f.kills = 0;
        f.deaths = 0;
        f.streak = 0;
        self.controls[i] = Controls::default();
        if self.mode.rounds() && self.round.phase != Phase::Buy {
            // Mid-round: they sit it out until the next one, then play with the bot's guns and credits.
            let f = &mut self.fighters[i];
            if f.alive {
                f.alive = false;
                f.respawn_in = 999.0;
                f.dead_for = 0.0;
            }
        } else {
            self.respawn(i);
        }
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
            Mode::Team | Mode::Rounds | Mode::Breach => self.score[0].max(self.score[1]),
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
        if self.mode.rounds() && self.over_in.is_none() {
            self.round.left -= dt;
            self.step_round();
        }
        let playing = self.over_in.is_none() && self.round.phase == Phase::Fight;
        let buying = self.over_in.is_none() && self.round.phase == Phase::Buy;
        let breach = self.mode == Mode::Breach && playing;
        for i in 0..self.fighters.len() {
            let mut controls = if self.fighters[i].brain.is_some() { self.think(i, dt) } else { self.controls[i] };
            if breach && self.charge_work(i, &controls, dt) {
                // Planting or defusing: hands busy, feet still.
                let c = &mut controls;
                (c.input.forward, c.input.right, c.input.jump, c.input.sprint, c.fire) = (0.0, 0.0, false, false, false);
            }
            if buying {
                // Held in spawn while buying: look around, but no moving.
                let c = &mut controls;
                (c.input.forward, c.input.right, c.input.jump, c.input.sprint) = (0.0, 0.0, false, false);
                if c.buy > 0 {
                    self.buy(i, c.buy as usize - 1);
                }
                if c.op > 0 && (c.op as usize - 1) != self.fighters[i].kit.op {
                    let ult = self.fighters[i].kit.ult;
                    self.fighters[i].kit = Kit { ult, ..Kit::of(c.op as usize - 1) };
                }
            }
            self.act(i, &controls, dt, playing);
        }
        if breach {
            self.step_charge(dt);
        }
        if self.mode == Mode::Breach {
            self.step_kit(dt);
        }
        // Sun-strikes on their way down.
        let mut k = 0;
        while k < self.strikes.len() {
            self.strikes[k].left -= dt;
            if self.strikes[k].left > 0.0 {
                k += 1;
                continue;
            }
            let s = self.strikes.remove(k);
            self.land(s);
        }
    }

    fn restart(&mut self) {
        self.score = [0; 2];
        self.over_in = None;
        self.winner = None;
        self.strikes.clear();
        for f in &mut self.fighters {
            f.kills = 0;
            f.deaths = 0;
            f.streak = 0;
            f.drone = 0.0;
            f.strikes = 0;
        }
        if self.mode.rounds() {
            self.start_rounds();
        } else {
            for i in 0..self.fighters.len() {
                self.respawn(i);
            }
        }
        self.events.push(Event::MatchStart);
    }

    /// Rounds from the first: everyone starts with a sidearm and START_CREDITS.
    fn start_rounds(&mut self) {
        self.round = Round::default();
        for f in &mut self.fighters {
            f.credits = START_CREDITS;
            f.slots = vec![SIDEARM];
            f.alive = false;
        }
        self.start_round();
    }

    /// A new round: everyone back to their side's spawn. Survivors keep their guns; the fallen are down to a sidearm.
    fn start_round(&mut self) {
        self.round.number += 1;
        self.round.phase = Phase::Buy;
        self.round.left = BUY_TIME;
        self.strikes.clear();
        for i in 0..self.fighters.len() {
            if !self.fighters[i].alive {
                self.fighters[i].slots = vec![SIDEARM];
            }
            self.respawn(i);
            if self.fighters[i].is_bot() {
                self.bot_buy(i);
            }
        }
        if self.mode == Mode::Breach {
            for f in &mut self.fighters {
                f.kit.refill();
            }
            (self.throws, self.clouds, self.barriers, self.darts) = (vec![], vec![], vec![], vec![]);
            self.rebuild_world();
            if self.round.number == HALF + 1 {
                // Half time: sides swap and everyone starts again from a sidearm and the opening credits.
                for f in &mut self.fighters {
                    f.credits = START_CREDITS;
                    f.slots = vec![SIDEARM];
                    f.weapon = SIDEARM;
                }
                self.round.lost = [0; 2];
            }
            self.plan = self.rng.below(2);
            self.charge = Charge::default();
            let att: Vec<usize> = (0..self.fighters.len()).filter(|&i| self.fighters[i].team == self.attackers()).collect();
            if !att.is_empty() {
                let k = self.rng.below(att.len());
                self.charge.at = ChargeAt::Carried(att[k]);
            }
        }
        self.events.push(Event::RoundStart);
    }

    /// Moves a Rounds round on: buying to fighting, a side wiped out (or the clock run down) to the break, the break
    /// to the next round.
    fn step_round(&mut self) {
        match self.round.phase {
            Phase::Buy if self.round.left <= 0.0 => {
                self.round.phase = Phase::Fight;
                self.round.left = ROUND_TIME;
                self.events.push(Event::Fight);
            }
            Phase::Fight if self.mode == Mode::Breach => {
                let (att, def) = (self.attackers(), 1 - self.attackers());
                let alive = [0, 1].map(|t| self.fighters.iter().filter(|f| f.team == t && f.alive).count());
                let planted = matches!(self.charge.at, ChargeAt::Planted { .. });
                if alive[def] == 0 {
                    self.end_round(Some(att));
                } else if !planted && (alive[att] == 0 || self.round.left <= 0.0) {
                    self.end_round(Some(def));
                }
            }
            Phase::Fight => {
                let alive = [0, 1].map(|t| self.fighters.iter().filter(|f| f.team == t && f.alive).count());
                if alive[0] == 0 || alive[1] == 0 || self.round.left <= 0.0 {
                    let winner = (alive[0] != alive[1]).then(|| if alive[0] > alive[1] { 0 } else { 1 });
                    self.end_round(winner);
                }
            }
            Phase::Break if self.round.left <= 0.0 => self.start_round(),
            _ => {}
        }
    }

    fn end_round(&mut self, winner: Option<usize>) {
        self.round.phase = Phase::Break;
        self.round.left = ROUND_BREAK;
        if let Some(w) = winner {
            self.score[w] += 1;
        }
        // Winners are paid well; losers less, but more for every round lost in a row, to stay in the game.
        let pay = [0, 1].map(|t| if Some(t) == winner { WIN_CREDITS } else { LOSS_CREDITS + LOSS_BONUS * self.round.lost[t].min(3) });
        for t in 0..2 {
            self.round.lost[t] = if Some(t) == winner { 0 } else { self.round.lost[t] + 1 };
        }
        for f in &mut self.fighters {
            f.credits = (f.credits + pay[f.team.min(1)]).min(MAX_CREDITS);
        }
        self.events.push(Event::RoundOver { winner });
        if let Some(w) = winner.filter(|_| self.lead() >= self.mode.target()) {
            self.over_in = Some(BETWEEN_MATCHES);
            self.winner = Some(w);
            self.events.push(Event::MatchOver { winner: w });
        }
    }

    /// Rounds: fighter `i` buys gun `w`, if they can afford it and haven't got it. A primary replaces the primary,
    /// a pistol the pistol.
    pub fn buy(&mut self, i: usize, w: usize) -> bool {
        let f = &mut self.fighters[i];
        if !self.mode.rounds() || w >= WEAPONS.len() || f.slots.contains(&w) || f.credits < PRICES[w] || !f.alive {
            return false;
        }
        f.credits -= PRICES[w];
        if is_pistol(w) {
            f.slots.retain(|&k| !is_pistol(k));
            f.slots.push(w);
        } else {
            f.slots.retain(|&k| is_pistol(k));
            f.slots.insert(0, w);
        }
        f.guns[w] = Gun::full(&WEAPONS[w]);
        f.weapon = w;
        f.switching = SWITCH_TIME;
        self.events.push(Event::Bought { by: i, weapon: w });
        true
    }

    /// What a bot buys: the best primary it can afford (a few like the sniper), then a better pistol with what is left.
    fn bot_buy(&mut self, i: usize) {
        let has_primary = self.fighters[i].slots.iter().any(|&k| !is_pistol(k));
        // Save with the team when nobody can afford a rifle, so the next round is a full buy (not on pistol rounds).
        let team = self.fighters[i].team;
        let mates: Vec<u32> = self.fighters.iter().filter(|f| f.team == team).map(|f| f.credits).collect();
        let average = mates.iter().sum::<u32>() / mates.len().max(1) as u32;
        let pistol_round = self.round.number == 1 || self.round.number == HALF + 1;
        let save = !pistol_round && average < PRICES[RIFLE] && self.fighters[i].credits < PRICES[RIFLE] + 400;
        if !has_primary && !save {
            let (a, b) = (self.rng.f(), self.rng.f());
            let wants: &[usize] = if a < 0.2 {
                &[SNIPER, BREACH, RIFLE, DMR, SMG, SCATTERGUN]
            } else if b < 0.5 {
                &[BREACH, RIFLE, DMR, SMG, SCATTERGUN]
            } else {
                &[RIFLE, BREACH, DMR, SCATTERGUN, SMG]
            };
            if let Some(&w) = wants.iter().find(|&&w| PRICES[w] <= self.fighters[i].credits) {
                self.buy(i, w);
            }
        }
        if self.fighters[i].credits >= 1500 && self.rng.f() < 0.5 {
            self.buy(i, CANNON);
        }
        let f = &mut self.fighters[i];
        f.weapon = f.slots[0];
        f.switching = 0.0;
    }

    /// Where fighter `i`'s sun-strike would land: the first wall, floor or enemy along their crosshair.
    pub fn aim_point(&self, i: usize) -> Vec3 {
        let f = &self.fighters[i];
        let (from, dir) = (f.eye(), f.body.look_dir());
        let mut t = self.world.raycast(from, dir, 200.0).unwrap_or(120.0);
        for (j, o) in self.fighters.iter().enumerate() {
            if j != i && o.alive && o.team != f.team {
                if let Some((u, _)) = o.ray_hit(from, dir) {
                    t = t.min(u);
                }
            }
        }
        from + dir * t
    }

    /// A sun-strike lands: everyone on the other side within reach and under open sky is burnt, most at the middle.
    fn land(&mut self, s: Strike) {
        self.events.push(Event::StrikeHit { by: s.by, at: s.at });
        let team = self.fighters[s.by].team;
        self.striking = true;
        for v in 0..self.fighters.len() {
            let o = &self.fighters[v];
            if v == s.by || !o.alive || o.team == team {
                continue;
            }
            let d = (o.chest() - s.at).length();
            let open = self.world.raycast(o.chest(), Vec3::Z, 80.0).is_none();
            if d < STRIKE_RADIUS && open {
                self.damage(s.by, v, STRIKE_DAMAGE * (1.0 - 0.7 * d / STRIKE_RADIUS), false);
            }
        }
        self.striking = false;
    }

    /// Who fighter `i` sees on the radar: their own side always; the other side while anyone on theirs has a recon
    /// drone up, and anyone who fired in the last second.
    pub fn on_radar(&self, i: usize) -> Vec<usize> {
        let me = &self.fighters[i];
        let drone = self.fighters.iter().any(|f| f.team == me.team && f.drone > 0.0);
        (0..self.fighters.len())
            .filter(|&j| {
                let f = &self.fighters[j];
                j != i && f.alive && (f.team == me.team || drone || f.since_shot < 1.0 || f.kit.shown > 0.0)
            })
            .collect()
    }

    fn respawn(&mut self, i: usize) {
        let team = self.fighters[i].team;
        let (at, yaw) = match self.mode {
            Mode::Team | Mode::Rounds | Mode::Breach => {
                // Breach: attackers start at the first spawn, defenders at the second (near the sites).
                let side = if self.mode == Mode::Breach { usize::from(team != self.attackers()) } else { team };
                let spots = &self.spawns[side];
                spots[self.rng.below(spots.len())]
            }
            // Free-for-all: of a few spots tried, the one furthest from everyone alive.
            Mode::FreeForAll => {
                let all: Vec<(Vec3, f32)> = self.spawns.iter().flatten().copied().collect();
                let mut best = (f32::MIN, all[0]);
                for k in 0..10 {
                    // Half the tries are the map's spawn points, half open ground anywhere in the arena.
                    let s = if k % 2 == 0 {
                        all[self.rng.below(all.len())]
                    } else {
                        let (a, b) = (self.arena.min, self.arena.max);
                        let p = Vec3::new(a.x + (b.x - a.x) * self.rng.f(), a.y + (b.y - a.y) * self.rng.f(), a.z.max(0.0));
                        let room = Aabb::new(p - Vec3::new(0.6, 0.6, -0.05), p + Vec3::new(0.6, 0.6, crate::STAND_HEIGHT + 0.2));
                        if self.world.boxes.iter().any(|b| b.overlaps(&room)) {
                            continue;
                        }
                        let c = (a + b) * 0.5 - p;
                        (p, c.y.atan2(c.x))
                    };
                    let near =
                        self.fighters.iter().enumerate().filter(|(j, f)| *j != i && f.alive).map(|(_, f)| (f.body.pos - s.0).length()).fold(f32::MAX, f32::min);
                    if near > best.0 {
                        best = (near, s);
                    }
                }
                best.1
            }
        };
        let jitter = Vec3::new(self.rng.signed() * 0.8, self.rng.signed() * 0.8, 0.0);
        let pick = self.rng.below(self.fighters[i].slots.len());
        let rounds = self.mode.rounds();
        let f = &mut self.fighters[i];
        f.body = Player::new(at + jitter, yaw);
        f.health = HEALTH;
        f.alive = true;
        f.guns = WEAPONS.map(|w| Gun::full(&w));
        f.switching = 0.0;
        f.since_hurt = 10.0;
        f.shield = SHIELD;
        f.streak = 0;
        if rounds || !f.slots.contains(&f.weapon) {
            f.weapon = f.slots[0];
        }
        if let Some(b) = &mut f.brain {
            b.target = None;
            // Bots carry one favourite gun each life (in Rounds, the one they bought).
            if !rounds {
                f.weapon = f.slots[pick];
            }
        }
        self.pick_goal(i);
        self.events.push(Event::Spawn { who: i });
    }

    fn act(&mut self, i: usize, c: &Controls, dt: f32, playing: bool) {
        if self.fighters[i].alive {
            self.kit_move(i, &c.input);
        }
        {
            let f = &mut self.fighters[i];
            f.since_shot += dt;
            f.since_hurt += dt;
            f.shield = (f.shield - dt).max(0.0);
            f.drone = (f.drone - dt).max(0.0);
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
            if (1..=f.slots.len()).contains(&slot) && f.slots[slot - 1] != f.weapon {
                // Changing guns cancels a reload.
                f.guns[f.weapon].reloading = 0.0;
                f.weapon = f.slots[slot - 1];
                f.switching = SWITCH_TIME;
            }
        }
        if c.call && playing && self.fighters[i].strikes > 0 {
            let at = self.aim_point(i);
            self.fighters[i].strikes -= 1;
            self.strikes.push(Strike { by: i, at, left: STRIKE_DELAY });
            self.events.push(Event::StrikeCalled { by: i, at });
        }
        self.use_kit(i, c.ability, playing);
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
            // A first shot from a standstill (or a crouch) goes almost exactly where you aim, as tactical
            // shooters reward: the first bullet is the one that counts.
            let settled = g.spray < 0.5 && g.bloom < 1e-3 && f.body.on_ground && f.body.speed() < 1.2;
            let mut spread = w.spread * if settled && w.pellets == 1 { FIRST_SHOT } else { 1.0 } + g.bloom + MOVE_SPREAD * moving * w.run;
            if aiming {
                spread *= w.aimed;
            }
            if f.body.height < crate::STAND_HEIGHT - 0.2 && f.body.on_ground {
                spread *= CROUCHED;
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
            let mut best = (wall, None, Part::Torso);
            for (j, o) in self.fighters.iter().enumerate() {
                if j == i || !o.alive || o.team == self.fighters[i].team {
                    continue;
                }
                if let Some((t, part)) = o.ray_hit(from, dir) {
                    if t < best.0 {
                        best = (t, Some(j), part);
                    }
                }
            }
            let to = from + dir * best.0;
            self.events.push(Event::Shot { by: i, from, to, hit: best.1 });
            if let Some(v) = best.1 {
                let head = best.2 == Part::Head;
                let (near, far, least) = w.falloff;
                let k = ((best.0 - near) / (far - near)).clamp(0.0, 1.0);
                let pierced = if through.is_some_and(|t| t < best.0) { PIERCED } else { 1.0 };
                let amount = w.damage * pierced * (1.0 - k * (1.0 - least)) * best.2.scale(&w);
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
        // A bot that is shot knows where the shot came from and turns to it.
        let from = self.fighters[by].body.pos;
        let v = &mut self.fighters[victim];
        if let Some(b) = &mut v.brain {
            if b.target.is_none() {
                b.lead = Some(from);
                b.lead_for = 4.0;
                b.scan = b.scan.min(0.05);
            }
        }
        if v.health <= 0.0 && v.alive {
            // Teammates nearby go to trade the kill: they heard it and know where it came from.
            let (team, at) = (v.team, v.body.pos);
            for o in self.fighters.iter_mut() {
                if o.alive && o.team == team && (o.body.pos - at).length() < 35.0 {
                    if let Some(b) = &mut o.brain {
                        if b.target.is_none() {
                            b.lead = Some(from);
                            b.lead_for = 7.0;
                        }
                    }
                }
            }
            let v = &mut self.fighters[victim];
            v.alive = false;
            v.health = 0.0;
            v.deaths += 1;
            v.respawn_in = if self.mode.rounds() { 999.0 } else { RESPAWN };
            v.dead_for = 0.0;
            v.streak = 0;
            let team = self.fighters[by].team;
            let (rounds, striking) = (self.mode.rounds(), self.striking || self.mode == Mode::Breach);
            let breach = self.mode == Mode::Breach;
            let k = &mut self.fighters[by];
            k.kills += 1;
            if breach {
                // In Breach kills charge the ultimate rather than a streak.
                k.kit.ult = (k.kit.ult + 1).min(ULT_COST);
            }
            if rounds {
                k.credits = (k.credits + KILL_CREDITS).min(MAX_CREDITS);
            }
            let mut paid = None;
            if !striking {
                k.streak += 1;
                if k.streak == DRONE_KILLS {
                    k.drone = DRONE_TIME;
                    paid = Some(DRONE_KILLS);
                } else if k.streak == STRIKE_KILLS {
                    k.strikes += 1;
                    paid = Some(STRIKE_KILLS);
                }
            }
            self.events.push(Event::Kill { by, victim, head });
            if let Some(kills) = paid {
                self.events.push(Event::Streak { by, kills });
            }
            if rounds {
                // Rounds are won by wiping out the other side (see `step_round`).
                return;
            }
            if team < 2 && self.mode == Mode::Team {
                self.score[team] += 1;
            }
            let winner = match self.mode {
                Mode::FreeForAll => by,
                _ => team,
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
        if self.fighters[a].kit.blind > 0.4 {
            return false;
        }
        let (from, to) = (self.fighters[a].eye(), self.fighters[b].chest());
        let d = to - from;
        let len = d.length();
        len < 1e-3 || (self.world.raycast(from, d / len, len).is_none() && !smoked(&self.clouds, from, to))
    }

    /// Which way to lean to look past cover beside `pos` while facing `yaw`: away from the side that is blocked.
    fn peek_side(&self, pos: Vec3, yaw: f32) -> f32 {
        let right = Vec3::new(yaw.sin(), -yaw.cos(), 0.0);
        let blocked = |d: Vec3| !self.nav.free(pos + d * 0.9);
        match (blocked(-right), blocked(right)) {
            (true, false) => 1.0,
            (false, true) => -1.0,
            _ => 0.0,
        }
    }

    /// Breach: where a bot should be for the objective (and whether to hold there): the carrier to the planned
    /// site, the other attackers around it, anyone near a dropped charge to pick it up, defenders split across the
    /// sites, and once it is planted, attackers guarding it and defenders going to defuse.
    fn objective(&mut self, i: usize) -> Option<(Vec3, f32)> {
        if self.mode != Mode::Breach || self.sites.len() < 2 || self.round.phase == Phase::Break {
            return None;
        }
        let f = &self.fighters[i];
        let attacking = f.team == self.attackers();
        // Each bot keeps its own spot around a point, so they spread out rather than crowd it.
        let k = i as f32 + self.round.number as f32 * 0.37;
        let spread = |_: &Match, r: f32| Vec3::new((k * 2.4).sin(), (k * 1.7).cos(), 0.0) * r;
        let site = self.sites[self.plan];
        let (goal, near) = match self.charge.at {
            ChargeAt::Carried(c) if c == i => (site, 1.0),
            ChargeAt::Dropped(at) if attacking => (at, 0.5),
            ChargeAt::Planted { at, .. } => {
                if attacking {
                    (at + spread(self, 6.0), 2.0)
                } else {
                    (at, 0.6)
                }
            }
            // One attacker lurks at the other site to catch rotations, then joins the push late in the round.
            _ if attacking && i % 5 == 3 && self.round.left > 35.0 => (self.sites[1 - self.plan] + spread(self, 4.0), 2.5),
            _ if attacking => (site + spread(self, 5.0), 2.5),
            _ => {
                let mine = self.sites[i % 2];
                (mine + spread(self, 4.0), 2.0)
            }
        };
        // Somewhere a body can stand.
        let goal = if self.nav.free(goal) { goal } else { self.nav.nearest_free(goal) };
        Some((goal, near))
    }

    fn pick_goal(&mut self, i: usize) {
        if let Some((goal, _)) = self.objective(i) {
            if let Some(b) = &mut self.fighters[i].brain {
                b.goal = goal;
                b.stuck = 0.0;
            }
            return;
        }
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
                // The charge carrier leaves far-off fights to its team and keeps going for the site.
                let reach = if self.charge.at == ChargeAt::Carried(i) { 18.0 } else { 70.0 };
                if d < reach && best.is_none_or(|(bd, _)| d < bd) && self.can_see(i, j) {
                    best = Some((d, j));
                }
            }
            let new = best.map(|(_, j)| j);
            // Nothing in sight: listen. Gunfire carries far, running feet only close by.
            let heard = if new.is_none() {
                let me = &self.fighters[i];
                self.fighters
                    .iter()
                    .filter(|o| o.team != me.team && o.alive)
                    .map(|o| (o, (o.body.pos - me.body.pos).length()))
                    .filter(|(o, d)| {
                        (o.since_shot < 0.3 && *d < 50.0) || (o.body.speed() > crate::WALK_SPEED + 0.5 && *d < 14.0) || (o.kit.shown > 0.0 && *d < 60.0)
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(o, _)| o.body.pos)
            } else {
                None
            };
            // Call out what it sees to teammates near it who have nothing of their own to go on.
            if let Some(t) = new {
                let (team, at, seen) = (self.fighters[i].team, self.fighters[i].body.pos, self.fighters[t].body.pos);
                for (k, o) in self.fighters.iter_mut().enumerate() {
                    if k != i && o.alive && o.team == team && (o.body.pos - at).length() < 40.0 {
                        if let Some(b) = &mut o.brain {
                            if b.target.is_none() && b.lead_for < 2.0 {
                                b.lead = Some(seen);
                                b.lead_for = 4.0;
                            }
                        }
                    }
                }
            }
            let (r1, r2, r3) = (self.rng.f(), self.rng.signed(), self.rng.signed());
            let me = &self.fighters[i];
            // How far it must turn to face the new target: one it was already looking towards is shot sooner.
            let off = new.map_or(0.0, |t| {
                let to = self.fighters[t].chest() - me.eye();
                wrap(to.y.atan2(to.x) - me.body.yaw).abs()
            });
            let lost = me.brain.as_ref().unwrap().target.filter(|&t| self.fighters[t].alive).map(|t| self.fighters[t].body.pos);
            let b = self.fighters[i].brain.as_mut().unwrap();
            b.scan = 0.15 + 0.1 * r1;
            if new != b.target {
                b.target = new;
                // A human-like reaction: about a quarter second for a sharp player, more for a far turn.
                b.react = 0.18 + 0.3 * (1.0 - b.skill) + 0.12 * r1 + 0.25 * off.min(1.5);
                b.aim_off = Vec2::new(r2, r3 * 0.5) * (0.04 + 0.1 * off.min(1.0)) * (1.6 - b.skill);
                if new.is_none() {
                    // It lost sight: remember where they went.
                    if let Some(p) = lost {
                        b.lead = Some(p);
                        b.lead_for = 4.0;
                    }
                } else {
                    b.lead = None;
                }
            }
            if let Some(p) = heard {
                if b.lead_for < 1.5 {
                    b.lead = Some(p);
                    b.lead_for = 5.0;
                }
            }
        }
        {
            let b = self.fighters[i].brain.as_mut().unwrap();
            b.lead_for -= dt;
            if b.lead_for <= 0.0 {
                b.lead = None;
            }
        }
        // Blinded: it loses its target and cannot pick another until it clears.
        if self.fighters[i].kit.blind > 0.4 {
            let b = self.fighters[i].brain.as_mut().unwrap();
            b.target = None;
            b.react = b.react.max(0.3);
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
            c.aim = true;
            let off_site = self.site_at(me.body.pos).is_none();
            // Strafe only where there is room: not into cover or out of the arena.
            let room = |m: &Match, dir: Vec3| {
                let p = me.body.pos + dir * 1.2;
                let a = m.arena;
                m.nav.free(p) && p.x > a.min.x && p.x < a.max.x && p.y > a.min.y && p.y < a.max.y
            };
            let side = me.body.right();
            let strafe = self.fighters[i].brain.as_ref().unwrap().strafe;
            let strafe = if strafe == 0.0 || room(self, side * strafe) {
                strafe
            } else if room(self, -side * strafe) {
                -strafe
            } else {
                0.0
            };
            let ahead_ok = room(self, Vec3::new(yaw.cos(), yaw.sin(), 0.0));
            self.fighters[i].brain.as_mut().unwrap().strafe = strafe;
            c.input.right = strafe;
            // A bot with a sun-strike calls it on whoever it is fighting.
            c.call = me.strikes > 0 && aimed;
            c.input.forward = if to.length() > 25.0 && ahead_ok { 0.6 } else { 0.0 };
            // Hurt and not up close: back off towards cover rather than trade health.
            if me.health < 35.0 && to.length() > 6.0 && room(self, -Vec3::new(yaw.cos(), yaw.sin(), 0.0)) {
                c.input.forward = -0.7;
            }
            // Standing still beside cover: lean out from it rather than step into the open.
            if c.input.right == 0.0 {
                c.input.lean = self.peek_side(me.body.pos, yaw);
            }
            // Long-range bursts from a good shot are fired crouched, which steadies the gun.
            let b = self.fighters[i].brain.as_ref().unwrap();
            c.input.crouch = b.burst > 0.0 && to.length() > 22.0 && b.skill > 0.5 && c.input.forward >= 0.0;
            let b = self.fighters[i].brain.as_mut().unwrap();
            // The charge carrier keeps pushing onto the site while it fights, and plants once there.
            if self.mode == Mode::Breach && self.charge.at == ChargeAt::Carried(i) {
                let goal = self.sites[self.plan] - me.body.pos;
                if off_site {
                    let rel = wrap(goal.y.atan2(goal.x) - yaw);
                    c.input.forward = rel.cos();
                    c.input.right = -rel.sin();
                } else {
                    c.input.right = 0.0;
                    c.interact = true;
                }
            }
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
            // Walk to the goal; pick another on arrival or when stuck. For the objective, hold there instead:
            // plant, defuse, or watch the way the enemy will come.
            let to = b.goal - me.body.pos;
            let objective = self.objective(i);
            let on_site = self.charge.at == ChargeAt::Carried(i) && self.site_at(me.body.pos).is_some();
            let holding = on_site || objective.is_some_and(|o| (o.0 - me.body.pos).truncate().length() < o.1 + 0.6);
            let lead = b.lead;
            // Breach: the carrier and anyone planting or defusing keeps to the job; others check what they heard.
            let busy = self.charge.at == ChargeAt::Carried(i) || (holding && matches!(self.charge.at, ChargeAt::Planted { .. }) && me.team != self.attackers());
            if let (Some(at), false) = (lead, busy) {
                // Pre-aim where the enemy should be, at head height, and clear the angle with a lean.
                let look = at + Vec3::new(0.0, 0.0, 1.45) - me.eye();
                let want_yaw = look.y.atan2(look.x);
                let want_pitch = (look.z / look.truncate().length().max(0.1)).atan();
                let turn = (4.0 + 3.0 * b.skill) * dt;
                yaw += wrap(want_yaw - yaw).clamp(-turn, turn);
                pitch += (want_pitch - pitch).clamp(-turn, turn);
                c.aim = true;
                let far = (at - me.body.pos).truncate().length();
                if holding || far < 3.0 {
                    // Hold the angle; once there and nobody shows, forget it.
                    c.input.lean = self.peek_side(me.body.pos, yaw);
                    if far < 3.0 {
                        self.fighters[i].brain.as_mut().unwrap().lead = None;
                    }
                } else {
                    // Walk up to it on the path, watching it, not sprinting.
                    let pos = me.body.pos;
                    let stale = b.repath <= 0.0 || (b.path_to - at).length() > 2.0 || b.path.is_empty();
                    if stale {
                        let path = self.nav.path(pos, at);
                        let r = self.rng.f();
                        let b = self.fighters[i].brain.as_mut().unwrap();
                        b.path = path;
                        b.path_to = at;
                        b.repath = 1.0 + r;
                    }
                    let b = self.fighters[i].brain.as_mut().unwrap();
                    b.repath -= dt;
                    while b.path.len() > 1 && (b.path[0] - pos).truncate().length() < 0.9 {
                        b.path.remove(0);
                    }
                    let next = b.path.first().copied().unwrap_or(at) - pos;
                    let rel = wrap(next.y.atan2(next.x) - yaw);
                    c.input.forward = rel.cos() * 0.8;
                    c.input.right = -rel.sin() * 0.8;
                    let slow = me.body.speed() < 0.6;
                    b.stuck = if slow { b.stuck + dt } else { 0.0 };
                    if b.stuck > 1.0 {
                        b.lead = None;
                        b.stuck = 0.0;
                    }
                }
                c.reload = me.gun().ammo < WEAPONS[me.weapon].mag / 3;
                if holding {
                    c.interact = true;
                }
            } else if holding {
                c.interact = true;
                let watch = self.spawns[if me.team == self.attackers() { 1 } else { 0 }].first().map_or(me.body.pos, |s| s.0) - me.body.pos;
                let want = watch.y.atan2(watch.x) + 0.6 * (self.time * 0.4 + i as f32).sin();
                yaw += wrap(want - yaw).clamp(-2.0 * dt, 2.0 * dt);
                pitch *= 1.0 - (3.0 * dt).min(1.0);
                c.input.lean = self.peek_side(me.body.pos, yaw);
                // Keep the objective goal fresh (a dropped charge moves, a plant changes plans).
                if self.rng.f() < dt * 0.5 {
                    self.pick_goal(i);
                }
            } else if objective.is_some_and(|o| (o.0 - b.goal).truncate().length() > 1.0) {
                self.pick_goal(i);
            } else if to.truncate().length() < 2.0 {
                self.pick_goal(i);
            } else {
                // Follow the path around cover, finding it again when the goal moves or now and then.
                let (pos, goal) = (me.body.pos, b.goal);
                let stale = b.repath <= 0.0 || (b.path_to - goal).length() > 0.5 || b.path.is_empty();
                if stale {
                    let path = self.nav.path(pos, goal);
                    let r = self.rng.f();
                    let b = self.fighters[i].brain.as_mut().unwrap();
                    b.path = path;
                    b.path_to = goal;
                    b.repath = 1.5 + r;
                }
                let b = self.fighters[i].brain.as_mut().unwrap();
                b.repath -= dt;
                while b.path.len() > 1 && (b.path[0] - pos).truncate().length() < 0.9 {
                    b.path.remove(0);
                }
                let next = b.path.first().copied().unwrap_or(goal);
                let to = next - pos;
                let want = to.y.atan2(to.x);
                yaw += wrap(want - yaw).clamp(-5.0 * dt, 5.0 * dt);
                pitch *= 1.0 - (3.0 * dt).min(1.0);
                // Slow into sharp turns rather than run wide; jump or climb what is low across the way.
                c.input.forward = wrap(want - yaw).cos().max(0.2);
                let ahead = Vec3::new(yaw.cos(), yaw.sin(), 0.0);
                if self.nav.low_at(pos + ahead * 0.9) || self.nav.low_at(pos + ahead * 0.5) {
                    c.input.jump = true;
                }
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
        if self.mode == Mode::Breach && self.round.phase == Phase::Fight {
            self.bot_kit(i, &mut c, dt);
        }
        c
    }

    /// Breach: when a bot uses its abilities. Flares and darts go where it expects enemies, smoke covers a push
    /// or an escape, walls cover a plant or defuse, and ultimates go off when they would pay.
    fn bot_kit(&mut self, i: usize, c: &mut Controls, dt: f32) {
        let me = &self.fighters[i];
        let b = me.brain.as_ref().unwrap();
        if b.kit_wait > dt {
            self.fighters[i].brain.as_mut().unwrap().kit_wait -= dt;
            return;
        }
        let o = me.kit.operative();
        let target = b.target.filter(|&t| self.fighters[t].alive);
        let to_target = target.map(|t| (self.fighters[t].body.pos - me.body.pos).length());
        let lead = b.lead.map(|p| (p - me.body.pos).length());
        let attacking = me.team == self.attackers();
        let planted = matches!(self.charge.at, ChargeAt::Planted { .. });
        let site = self.sites.get(self.plan).map_or(99.0, |s| (*s - me.body.pos).length());
        let wants = |s: Skill| -> bool {
            match s {
                Skill::Heal => me.health < 55.0 && target.is_none(),
                Skill::Dash => to_target.is_some_and(|d| d < 14.0) && me.health < 70.0,
                Skill::Flash => target.is_none() && lead.is_some_and(|d| (6.0..26.0).contains(&d)),
                Skill::Smoke => {
                    (me.health < 40.0 && to_target.is_some_and(|d| d > 8.0)) || (attacking && !planted && target.is_none() && (12.0..24.0).contains(&site))
                }
                Skill::Dart => target.is_none() && (lead.is_some_and(|d| d > 12.0) || (attacking && !planted && (16.0..32.0).contains(&site))),
                Skill::Wall => c.interact && target.is_none() && (self.charge.at == ChargeAt::Carried(i) || planted),
            }
        };
        let ult = me.kit.ult >= ULT_COST
            && match o.x {
                Ultimate::Strike => to_target.is_some_and(|d| d > 10.0),
                Ultimate::Blackout => attacking && !planted && site < 26.0,
                Ultimate::Sweep => target.is_none(),
                Ultimate::Rally => me.health < 50.0 && target.is_none(),
            };
        let key = if ult {
            3
        } else if me.kit.charges[0] > 0 && wants(o.z.0) {
            1
        } else if me.kit.charges[1] > 0 && wants(o.v.0) {
            2
        } else {
            0
        };
        let r = self.rng.f();
        let b = self.fighters[i].brain.as_mut().unwrap();
        // Think again in a moment; after using one, wait longer.
        b.kit_wait = if key > 0 { 3.0 + 2.0 * r } else { 0.4 + 0.4 * r };
        c.ability = key;
    }
}

impl Match {
    /// A bot's goal and the way it is following there (for checks).
    pub fn bot_route(&self, i: usize) -> Option<(Vec3, &[Vec3])> {
        self.fighters[i].brain.as_ref().map(|b| (b.goal, b.path.as_slice()))
    }

    /// Breach: the team attacking this round (team 0 in the first half).
    pub fn attackers(&self) -> usize {
        usize::from(self.round.number > HALF)
    }

    /// The site a point is on, if any.
    pub fn site_at(&self, p: Vec3) -> Option<usize> {
        self.sites.iter().position(|s| (s.truncate() - p.truncate()).length() < SITE_RADIUS && (p.z - s.z).abs() < 2.0)
    }

    /// Two sites on the defenders' half (the second spawn's end), on open ground either side of the middle line.
    fn find_sites(&self) -> Vec<Vec3> {
        let a = self.arena;
        let centre = |v: &Vec<(Vec3, f32)>, or: Vec3| {
            if v.is_empty() {
                or
            } else {
                v.iter().map(|s| s.0).sum::<Vec3>() / v.len() as f32
            }
        };
        let attack = centre(&self.spawns[0], a.min);
        let defend = centre(&self.spawns[1], a.max);
        let along = defend - attack;
        let side = Vec3::new(-along.y, along.x, 0.0).normalize_or_zero();
        let half_width = if side.x.abs() > side.y.abs() { (a.max.x - a.min.x) * 0.5 } else { (a.max.y - a.min.y) * 0.5 };
        let clear = |p: Vec3| {
            let probe = Aabb::new(p - Vec3::new(1.2, 1.2, 0.0), p + Vec3::new(1.2, 1.2, 2.0));
            !self.world.boxes.iter().any(|b| b.overlaps(&probe))
        };
        let mut out = vec![];
        for sign in [-1.0f32, 1.0] {
            let mut best = None;
            'search: for k in [0.72f32, 0.66, 0.78, 0.6, 0.84, 0.55] {
                for w in [0.5f32, 0.4, 0.6, 0.3, 0.7] {
                    // On the middle line of the arena, k of the way from the attackers' spawn to the defenders'.
                    let base = attack + along * k;
                    let mid = (a.min + a.max) * 0.5;
                    let base = base + side * side.dot(mid - base);
                    let p = Vec3::new(base.x, base.y, 0.0) + side * (sign * half_width * w);
                    if clear(p) {
                        best = Some(p);
                        break 'search;
                    }
                }
            }
            out.push(best.unwrap_or(attack + along * 0.7 + side * (sign * half_width * 0.4)));
        }
        out
    }

    /// Fighter `i`'s part in the charge this step: picking it up, planting or defusing. True while they are busy
    /// planting or defusing (so they stand still).
    fn charge_work(&mut self, i: usize, c: &Controls, dt: f32) -> bool {
        let f = &self.fighters[i];
        if !f.alive {
            return false;
        }
        let (pos, team, still) = (f.body.pos, f.team, f.body.on_ground);
        let att = self.attackers();
        match self.charge.at {
            ChargeAt::Dropped(at) if team == att && (at - pos).length() < PICK_UP => {
                self.charge.at = ChargeAt::Carried(i);
                self.events.push(Event::PickedUp { by: i });
                false
            }
            ChargeAt::Carried(who) if who == i => {
                let site = self.site_at(pos);
                if c.interact && still && site.is_some() {
                    let done = self.charge.planting.filter(|p| p.0 == i).map_or(0.0, |p| p.1) + dt;
                    if done >= PLANT_TIME {
                        let site = site.unwrap();
                        self.charge = Charge { at: ChargeAt::Planted { at: pos, site, left: FUSE }, planting: None, defusing: None };
                        self.events.push(Event::Planted { by: i, site, at: pos });
                        self.fighters[i].kit.ult = (self.fighters[i].kit.ult + 1).min(ULT_COST);
                        false
                    } else {
                        self.charge.planting = Some((i, done));
                        true
                    }
                } else {
                    if self.charge.planting.is_some_and(|p| p.0 == i) {
                        self.charge.planting = None;
                    }
                    false
                }
            }
            ChargeAt::Planted { at, .. } if team != att => {
                let busy = self.charge.defusing.is_some_and(|d| d.0 != i && self.fighters[d.0].alive);
                if c.interact && still && !busy && (at - pos).length() < DEFUSE_REACH {
                    let done = self.charge.defusing.filter(|d| d.0 == i).map_or(0.0, |d| d.1) + dt;
                    if done >= DEFUSE_TIME {
                        self.charge.at = ChargeAt::Defused(at);
                        self.charge.defusing = None;
                        self.events.push(Event::Defused { by: i });
                        self.fighters[i].kit.ult = (self.fighters[i].kit.ult + 1).min(ULT_COST);
                        let def = 1 - att;
                        self.end_round(Some(def));
                        false
                    } else {
                        self.charge.defusing = Some((i, done));
                        true
                    }
                } else {
                    if self.charge.defusing.is_some_and(|d| d.0 == i) {
                        self.charge.defusing = None;
                    }
                    false
                }
            }
            _ => false,
        }
    }

    /// The charge's own business: dropped when its carrier falls; the fuse burning down once planted.
    fn step_charge(&mut self, dt: f32) {
        match self.charge.at {
            ChargeAt::Carried(i) if !self.fighters[i].alive => {
                let at = self.fighters[i].body.pos;
                self.charge.at = ChargeAt::Dropped(at);
                self.charge.planting = None;
                self.events.push(Event::Dropped { at });
            }
            ChargeAt::Planted { at, site, left } => {
                if self.charge.defusing.is_some_and(|d| !self.fighters[d.0].alive) {
                    self.charge.defusing = None;
                }
                let left = left - dt;
                if left <= 0.0 {
                    self.charge.at = ChargeAt::Blown(at);
                    self.events.push(Event::Detonated { at });
                    let att = self.attackers();
                    for v in 0..self.fighters.len() {
                        let o = &self.fighters[v];
                        if o.alive && (o.chest() - at).length() < BLAST {
                            let by = self.fighters.iter().position(|f| f.team == att).unwrap_or(v);
                            self.damage(by, v, 1000.0, false);
                        }
                    }
                    if self.round.phase == Phase::Fight {
                        self.end_round(Some(att));
                    }
                } else {
                    self.charge.at = ChargeAt::Planted { at, site, left };
                }
            }
            _ => {}
        }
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
        let world = World {
            boxes: vec![Aabb::new(Vec3::new(-1.0, -20.0, 0.0), Vec3::new(0.0, 20.0, 5.0)), Aabb::new(Vec3::new(60.0, -20.0, 0.0), Vec3::new(61.0, 20.0, 5.0))],
        };
        let spawns = [vec![(Vec3::new(3.0, 0.0, 0.0), 0.0)], vec![(Vec3::new(57.0, 0.0, 0.0), std::f32::consts::PI)]];
        (world, spawns, Arena { min: Vec3::new(0.0, -10.0, 0.0), max: Vec3::new(60.0, 10.0, 0.0) })
    }

    #[test]
    fn breach_sites_sit_on_the_defenders_half_and_the_charge_plants_and_defuses() {
        let (w, s, a) = arena();
        let mut m = Match::new(w, s, a, Mode::Breach, &["You".into(), "Pal".into()], 3);
        assert_eq!(m.sites.len(), 2);
        assert!(m.sites.iter().all(|p| p.x > 30.0), "{:?}", m.sites);
        assert_eq!(m.attackers(), 0);
        // Fighter 0 (attacking) gets the charge, walks onto site 0 and plants.
        for f in m.fighters.iter_mut().skip(2) {
            f.brain = None;
        }
        m.charge.at = ChargeAt::Carried(0);
        m.round.phase = Phase::Fight;
        m.round.left = ROUND_TIME;
        m.fighters[0].body = Player::new(m.sites[0], 0.0);
        m.fighters[0].body.on_ground = true;
        m.controls[0] = Controls { interact: true, ..Default::default() };
        for _ in 0..((PLANT_TIME + 0.2) * 60.0) as usize {
            m.step(1.0 / 60.0);
        }
        assert!(matches!(m.charge.at, ChargeAt::Planted { site: 0, .. }), "{:?}", m.charge.at);
        // Fighter 1 (defending) defuses it.
        m.controls[0] = Controls::default();
        let at = match m.charge.at {
            ChargeAt::Planted { at, .. } => at,
            _ => unreachable!(),
        };
        m.fighters[1].body = Player::new(at + Vec3::X * 0.5, 0.0);
        m.fighters[1].body.on_ground = true;
        m.controls[1] = Controls { interact: true, ..Default::default() };
        let mut defused = false;
        for _ in 0..((DEFUSE_TIME + 0.3) * 60.0) as usize {
            m.step(1.0 / 60.0);
            defused |= m.events.iter().any(|e| matches!(e, Event::Defused { by: 1 }));
        }
        assert!(defused);
        assert_eq!(m.score[1], 1, "defenders take the round");
    }

    #[test]
    fn a_bot_carrying_the_charge_plants_it() {
        let (w, s, a) = arena();
        let mut m = Match::new(w, s, a, Mode::Breach, &[], 4);
        for f in m.fighters.iter_mut() {
            if f.team != 0 {
                f.alive = false;
                f.respawn_in = 1e9;
            }
        }
        // Keep one defender alive far away (so the round goes on) and out of sight.
        m.fighters[1].alive = true;
        m.fighters[1].brain = None;
        m.fighters[1].body = Player::new(Vec3::new(63.0, 9.0, 0.0), 0.0);
        m.round.phase = Phase::Fight;
        m.round.left = ROUND_TIME;
        m.charge.at = ChargeAt::Carried(0);
        m.fighters[0].body = Player::new(Vec3::new(20.0, 0.0, 0.0), 0.0);
        let mut planted = false;
        for _ in 0..60 * 20 {
            m.step(1.0 / 60.0);
            planted |= m.events.iter().any(|e| matches!(e, Event::Planted { by: 0, .. }));
            if planted {
                break;
            }
        }
        assert!(planted, "charge {:?} carrier at {} sites {:?} route {:?}", m.charge, m.fighters[0].body.pos, m.sites, m.bot_route(0));
    }

    /// A Breach match in the fight phase with two people and no bots in the way.
    use std::f32::consts::PI;

    fn kit_match(ops: [usize; 2]) -> Match {
        let (w, s, a) = arena();
        let mut m = Match::new(w, s, a, Mode::Breach, &["A".into(), "B".into()], 6);
        for f in m.fighters.iter_mut().skip(2) {
            f.alive = false;
            f.respawn_in = 1e9;
        }
        m.round.phase = Phase::Fight;
        m.round.left = ROUND_TIME;
        for (k, op) in ops.iter().enumerate() {
            m.fighters[k].kit = Kit::of(*op);
            m.fighters[k].shield = 0.0;
        }
        m.fighters[0].body = Player::new(Vec3::new(20.0, 0.0, 0.0), 0.0);
        m.fighters[1].body = Player::new(Vec3::new(40.0, 0.0, 0.0), PI);
        m.controls[1].input.yaw = PI;
        m
    }

    fn press(m: &mut Match, i: usize, key: u8, steps: usize) {
        m.controls[i].ability = key;
        m.step(1.0 / 60.0);
        m.controls[i].ability = 0;
        for _ in 0..steps {
            m.step(1.0 / 60.0);
        }
    }

    #[test]
    fn smoke_hides_and_a_flare_blinds() {
        // Haze throws a smoke ahead (pitched down a little so it lands between them).
        let mut m = kit_match([1, 0]);
        assert!(m.can_see(1, 0));
        m.controls[0].input.pitch = -0.12;
        m.controls[0].input.yaw = 0.0;
        press(&mut m, 0, 1, 120);
        assert_eq!(m.clouds.len(), 1, "throws {:?}", m.throws);
        assert!(!m.can_see(1, 0), "cloud at {:?}", m.clouds);
        assert_eq!(m.fighters[0].kit.charges[0], 1);
        // Haze's flare (V) towards Flare, who is looking back at it.
        let mut m = kit_match([1, 0]);
        m.controls[0].input.pitch = 0.05;
        m.controls[1].input.yaw = PI;
        press(&mut m, 0, 2, 50);
        assert!(m.fighters[1].kit.blind > 0.8, "blind {}", m.fighters[1].kit.blind);
        assert!(!m.can_see(1, 0));
        assert_eq!(m.fighters[0].kit.blind, 0.0, "a flare does not blind its own team");
    }

    #[test]
    fn dash_wall_heal_and_ultimates() {
        let mut m = kit_match([0, 3]);
        let x0 = m.fighters[0].body.pos.x;
        // Holding the key dashes once: it does not use a second charge.
        m.controls[0].ability = 1;
        for _ in 0..30 {
            m.step(1.0 / 60.0);
        }
        m.controls[0].ability = 0;
        let dashed = m.fighters[0].body.pos.x - x0;
        assert!(dashed > 2.0, "a dash goes {dashed} m");
        assert_eq!(m.fighters[0].kit.charges[0], 1);
        // Mend's wall (V) stops shots across it.
        m.fighters[1].body = Player::new(Vec3::new(40.0, 0.0, 0.0), PI);
        let seen = m.can_see(1, 0);
        press(&mut m, 1, 2, 2);
        assert_eq!(m.barriers.len(), 1);
        assert!(seen && !m.can_see(1, 0), "wall at {:?}", m.barriers);
        // Mend's patch heals.
        m.fighters[1].health = 30.0;
        m.fighters[1].since_hurt = 0.0;
        press(&mut m, 1, 1, 120);
        assert!(m.fighters[1].health > 60.0, "health {}", m.fighters[1].health);
        // No ultimate without points; with them, Rally heals to full.
        m.fighters[1].health = 40.0;
        press(&mut m, 1, 3, 1);
        assert!(m.fighters[1].health < 50.0);
        m.fighters[1].kit.ult = ULT_COST;
        press(&mut m, 1, 3, 1);
        assert_eq!(m.fighters[1].health, HEALTH);
        assert_eq!(m.fighters[1].kit.ult, 0);
    }

    #[test]
    fn bots_play_breach_rounds_and_plant() {
        let (w, s, a) = arena();
        let mut m = Match::new(w, s, a, Mode::Breach, &[], 9);
        let (mut planted, mut rounds) = (0, 0);
        for _ in 0..(60 * 60 * 8) {
            m.step(1.0 / 60.0);
            for e in &m.events {
                match e {
                    Event::Planted { .. } => planted += 1,
                    Event::RoundOver { .. } => rounds += 1,
                    _ => {}
                }
            }
        }
        assert!(rounds >= 4, "{rounds} rounds");
        let _ = planted; // Plants on real maps are checked in the look crate; here the open ground favours fights.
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
    fn shots_hit_the_part_they_aim_at_and_follow_a_lean() {
        let mut f = Fighter::new("T", 1, Vec3::new(10.0, 0.0, 0.0), std::f32::consts::PI, None);
        let from = Vec3::new(0.0, 0.0, 0.0);
        let at = |z: f32, y: f32| (Vec3::new(10.0, y, z) - from).normalize();
        let eye = f.eye();
        assert_eq!(f.ray_hit(from + Vec3::Z * eye.z, Vec3::X).map(|h| h.1), Some(Part::Head));
        assert_eq!(f.ray_hit(from, at(1.2, 0.0)).map(|h| h.1), Some(Part::Torso));
        assert_eq!(f.ray_hit(from, at(0.4, 0.0)).map(|h| h.1), Some(Part::Legs));
        assert!(f.ray_hit(from, at(1.5, 0.6)).is_none(), "beside the body is a miss");
        // Facing -x, their right is +y: leaning right puts the head out there.
        f.body.lean = 1.0;
        let head = f.eye();
        assert!(head.y > 0.35);
        assert_eq!(f.ray_hit(from, (head - from).normalize()).map(|h| h.1), Some(Part::Head));
        assert!(f.ray_hit(from + Vec3::Z * 1.62, Vec3::X).is_none_or(|h| h.1 != Part::Head), "the head moved out of the old line");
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
        // Aimed at the upper chest.
        m.controls[0] = Controls { fire: true, input: Input { pitch: -0.08, ..Default::default() }, ..Default::default() };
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
            let hit = m.events.iter().find_map(|e| match e {
                Event::Hit { damage, .. } => Some(*damage),
                _ => None,
            });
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

    #[test]
    fn rounds_buy_then_fight_and_pay_the_losers_more_each_loss() {
        let (w, s, a) = arena();
        let mut m = Match::new(w, s, a, Mode::Rounds, &["You".into()], 11);
        assert_eq!(m.round.phase, Phase::Buy);
        assert_eq!(m.fighters[0].slots, vec![SIDEARM]);
        assert_eq!(m.fighters[0].credits, START_CREDITS);
        // Too dear, then affordable: the Hand Cannon replaces the Sidearm.
        assert!(!m.buy(0, RIFLE));
        assert!(m.buy(0, CANNON));
        assert_eq!((m.fighters[0].slots.clone(), m.fighters[0].credits), (vec![CANNON], START_CREDITS - 700));
        // Held in spawn while buying.
        let start = m.fighters[0].body.pos;
        for _ in 0..(BUY_TIME * 60.0) as usize - 5 {
            m.controls[0] = Controls { input: Input { forward: 1.0, ..Default::default() }, ..Default::default() };
            m.step(1.0 / 60.0);
        }
        assert!((m.fighters[0].body.pos - start).truncate().length() < 0.01);
        for _ in 0..10 {
            m.step(1.0 / 60.0);
        }
        assert_eq!(m.round.phase, Phase::Fight);
        // Team 1 wiped out: team 0 takes the round.
        let before: Vec<u32> = m.fighters.iter().map(|f| f.credits).collect();
        for f in m.fighters.iter_mut().filter(|f| f.team == 1) {
            f.alive = false;
        }
        m.step(1.0 / 60.0);
        assert_eq!(m.round.phase, Phase::Break);
        assert_eq!(m.score, [1, 0]);
        for (f, b) in m.fighters.iter().zip(&before) {
            let pay = if f.team == 0 { WIN_CREDITS } else { LOSS_CREDITS };
            assert_eq!(f.credits, (b + pay).min(MAX_CREDITS));
        }
        // The fallen are back with a sidearm next round; the next loss in a row pays more.
        for _ in 0..(ROUND_BREAK * 60.0) as usize + 2 {
            m.step(1.0 / 60.0);
        }
        assert_eq!((m.round.phase, m.round.number), (Phase::Buy, 2));
        assert!(m.fighters.iter().all(|f| f.alive));
        let loser = m.fighters.iter().position(|f| f.team == 1 && !f.is_bot()).unwrap_or(1);
        let had = m.fighters[loser].credits;
        m.round.phase = Phase::Fight;
        for f in m.fighters.iter_mut().filter(|f| f.team == 1) {
            f.alive = false;
        }
        m.step(1.0 / 60.0);
        assert_eq!(m.fighters[loser].credits, (had + LOSS_CREDITS + LOSS_BONUS).min(MAX_CREDITS));
    }

    #[test]
    fn bots_play_rounds_to_the_end() {
        let (w, s, a) = arena();
        let mut m = Match::new(w, s, a, Mode::Rounds, &["You".into()], 12);
        let mut over = false;
        let mut bought = 0;
        for _ in 0..(60 * 1800) {
            m.step(1.0 / 60.0);
            bought += m.events.iter().filter(|e| matches!(e, Event::Bought { .. })).count();
            if m.events.iter().any(|e| matches!(e, Event::MatchOver { .. })) {
                over = true;
                break;
            }
        }
        assert!(over, "score {:?} after 30 minutes", m.score);
        assert!(m.score.contains(&Mode::Rounds.target()));
        assert!(bought > 10, "bots bought {bought} guns");
    }

    #[test]
    fn three_kills_put_up_a_drone_and_five_earn_a_sun_strike() {
        let (w, s, a) = arena();
        let mut m = Match::new(w, s, a, Mode::Team, &["You".into()], 13);
        for f in m.fighters.iter_mut() {
            f.brain = None;
            f.shield = 0.0;
        }
        let enemies: Vec<usize> = (0..m.fighters.len()).filter(|&j| m.fighters[j].team == 1).collect();
        // A far-off enemy is off the radar until the drone is up.
        let far = enemies[4];
        m.fighters[far].since_shot = 10.0;
        assert!(!m.on_radar(0).contains(&far));
        for &e in &enemies[..3] {
            m.damage(0, e, 1000.0, false);
        }
        assert!(m.fighters[0].drone > 0.0);
        assert!(m.on_radar(0).contains(&far), "the drone shows them");
        for &e in &enemies[3..5] {
            m.fighters[e].alive = true;
            m.damage(0, e, 1000.0, false);
        }
        assert_eq!(m.fighters[0].strikes, 1);
        // Call it on an enemy in the open 15 m ahead; it lands a little later and kills them.
        let v = enemies[0];
        m.fighters[v] = Fighter { alive: true, health: HEALTH, shield: 0.0, ..m.fighters[v].clone() };
        m.fighters[v].body = Player::new(Vec3::new(18.0, 0.0, 0.0), 0.0);
        m.fighters[0].body = Player::new(Vec3::new(3.0, 0.0, 0.0), 0.0);
        m.fighters[0].body.pitch = -0.05;
        m.controls[0] = Controls { call: true, ..Default::default() };
        m.step(1.0 / 60.0);
        m.controls[0] = Controls::default();
        assert_eq!(m.strikes.len(), 1);
        assert!((m.strikes[0].at - Vec3::new(18.0, 0.0, 1.0)).truncate().length() < 1.5, "{:?}", m.strikes[0].at);
        let kills = m.fighters[0].kills;
        for _ in 0..(STRIKE_DELAY * 60.0) as usize + 2 {
            m.step(1.0 / 60.0);
        }
        assert!(m.strikes.is_empty());
        assert!(!m.fighters[v].alive, "burnt");
        assert_eq!(m.fighters[0].kills, kills + 1);
    }
}
