//! What the host sends the other players: the whole match, a few times a second, as JSON. The host's browser runs
//! the match (`combat::Match`); everyone else draws these snapshots and predicts only their own movement.

use crate::combat::{Barrier, Charge, ChargeAt, Cloud, Dart, Event, Match, Mode, Phase, Strike, Throw, SKILLS};
use crate::Player;
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct FighterSnap {
    pub name: String,
    pub team: u16,
    pub bot: bool,
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub height: f32,
    #[serde(default)]
    pub lean: f32,
    pub on_ground: bool,
    pub health: f32,
    pub alive: bool,
    pub respawn_in: f32,
    pub dead_for: f32,
    pub weapon: u8,
    pub ammo: u32,
    pub reloading: f32,
    pub switching: f32,
    pub aiming: bool,
    pub since_shot: f32,
    pub kills: u32,
    pub deaths: u32,
    #[serde(default)]
    pub slots: Vec<u8>,
    #[serde(default)]
    pub credits: u32,
    #[serde(default)]
    pub streak: u32,
    #[serde(default)]
    pub drone: f32,
    #[serde(default)]
    pub strikes: u32,
    /// Breach: operative, Z and V charges, ultimate points, seconds blinded and seconds shown on radar.
    #[serde(default)]
    pub kit: (u8, [u8; 2], u8, f32, f32),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum EventSnap {
    Shot { by: u16, from: [f32; 3], to: [f32; 3], hit: bool },
    Hit { by: u16, victim: u16, head: bool },
    Kill { by: u16, victim: u16, head: bool },
    RoundOver { winner: i32 },
    Streak { by: u16, kills: u32 },
    StrikeCalled { by: u16, at: [f32; 3] },
    StrikeHit { by: u16, at: [f32; 3] },
    Bought { by: u16, weapon: u8 },
    PickedUp { by: u16 },
    Dropped { at: [f32; 3] },
    Planted { by: u16, site: u8, at: [f32; 3] },
    Defused { by: u16 },
    Detonated { at: [f32; 3] },
    Ability { by: u16, key: u8 },
    Flare { at: [f32; 3] },
}

/// Breach kits in the world: things thrown (kind, where), smoke clouds (where, seconds left), light walls (where,
/// along x, team, seconds left) and darts (where, team, seconds left).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct KitSnap {
    pub throws: Vec<(u8, [f32; 3])>,
    pub clouds: Vec<([f32; 3], f32)>,
    pub walls: Vec<([f32; 3], bool, u16, f32)>,
    pub darts: Vec<([f32; 3], u16, f32)>,
}

/// Breach: the charge. `state` 0 none, 1 carried (by `who`), 2 dropped, 3 planted (on `site`, `left` seconds of
/// fuse), 4 defused, 5 blown; `at` where it is when not carried. Planting and defusing: who and how far along.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ChargeSnap {
    pub state: u8,
    pub who: i32,
    pub at: [f32; 3],
    pub site: u8,
    pub left: f32,
    pub planting: Option<(u16, f32)>,
    pub defusing: Option<(u16, f32)>,
}

impl ChargeSnap {
    fn of(c: &Charge) -> Self {
        let mut s = ChargeSnap { who: -1, planting: c.planting.map(|p| (p.0 as u16, p.1)), defusing: c.defusing.map(|d| (d.0 as u16, d.1)), ..Default::default() };
        match c.at {
            ChargeAt::None => {}
            ChargeAt::Carried(i) => (s.state, s.who) = (1, i as i32),
            ChargeAt::Dropped(at) => (s.state, s.at) = (2, v(at)),
            ChargeAt::Planted { at, site, left } => (s.state, s.at, s.site, s.left) = (3, v(at), site as u8, left),
            ChargeAt::Defused(at) => (s.state, s.at) = (4, v(at)),
            ChargeAt::Blown(at) => (s.state, s.at) = (5, v(at)),
        }
        s
    }

    fn charge(&self) -> Charge {
        let at = Vec3::from(self.at);
        Charge {
            at: match self.state {
                1 if self.who >= 0 => ChargeAt::Carried(self.who as usize),
                2 => ChargeAt::Dropped(at),
                3 => ChargeAt::Planted { at, site: self.site as usize, left: self.left },
                4 => ChargeAt::Defused(at),
                5 => ChargeAt::Blown(at),
                _ => ChargeAt::None,
            },
            planting: self.planting.map(|p| (p.0 as usize, p.1)),
            defusing: self.defusing.map(|d| (d.0 as usize, d.1)),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Snapshot {
    pub time: f32,
    pub mode: String,
    pub score: [u32; 2],
    pub winner: i32,
    pub over_in: f32,
    pub fighters: Vec<FighterSnap>,
    pub events: Vec<EventSnap>,
    /// Rounds: 0 buying, 1 fighting, 2 between rounds; seconds left of it; which round.
    #[serde(default)]
    pub phase: u8,
    #[serde(default)]
    pub phase_left: f32,
    #[serde(default)]
    pub round: u32,
    /// Sun-strikes on their way down: who called each, where, and how long until it lands.
    #[serde(default)]
    pub strikes: Vec<(u16, [f32; 3], f32)>,
    #[serde(default)]
    pub charge: ChargeSnap,
    #[serde(default)]
    pub kit: KitSnap,
}

fn v(a: Vec3) -> [f32; 3] {
    [a.x, a.y, a.z]
}

impl Match {
    /// The match as it stands, with `events` (those since the last snapshot).
    pub fn snapshot(&self, events: &[Event]) -> Snapshot {
        Snapshot {
            time: self.time,
            mode: self.mode.name().into(),
            score: self.score,
            winner: self.winner.map_or(-1, |w| w as i32),
            over_in: self.over_in.unwrap_or(0.0),
            fighters: self
                .fighters
                .iter()
                .map(|f| {
                    let g = f.gun();
                    FighterSnap {
                        name: f.name.clone(),
                        team: f.team as u16,
                        bot: f.is_bot(),
                        pos: v(f.body.pos),
                        vel: v(f.body.vel),
                        yaw: f.body.yaw,
                        pitch: f.body.pitch,
                        height: f.body.height,
                        lean: f.body.lean,
                        on_ground: f.body.on_ground,
                        health: f.health,
                        alive: f.alive,
                        respawn_in: f.respawn_in,
                        dead_for: f.dead_for,
                        weapon: f.weapon as u8,
                        ammo: g.ammo,
                        reloading: g.reloading,
                        switching: f.switching,
                        aiming: f.aiming,
                        since_shot: f.since_shot,
                        kills: f.kills,
                        deaths: f.deaths,
                        slots: f.slots.iter().map(|&k| k as u8).collect(),
                        credits: f.credits,
                        streak: f.streak,
                        drone: f.drone,
                        strikes: f.strikes,
                        kit: (f.kit.op as u8, f.kit.charges, f.kit.ult, f.kit.blind, f.kit.shown),
                    }
                })
                .collect(),
            events: events
                .iter()
                .filter_map(|e| match *e {
                    Event::Shot { by, from, to, hit } => Some(EventSnap::Shot { by: by as u16, from: v(from), to: v(to), hit: hit.is_some() }),
                    Event::Hit { by, victim, head, .. } => Some(EventSnap::Hit { by: by as u16, victim: victim as u16, head }),
                    Event::Kill { by, victim, head } => Some(EventSnap::Kill { by: by as u16, victim: victim as u16, head }),
                    Event::RoundOver { winner } => Some(EventSnap::RoundOver { winner: winner.map_or(-1, |w| w as i32) }),
                    Event::Streak { by, kills } => Some(EventSnap::Streak { by: by as u16, kills }),
                    Event::StrikeCalled { by, at } => Some(EventSnap::StrikeCalled { by: by as u16, at: v(at) }),
                    Event::StrikeHit { by, at } => Some(EventSnap::StrikeHit { by: by as u16, at: v(at) }),
                    Event::Bought { by, weapon } => Some(EventSnap::Bought { by: by as u16, weapon: weapon as u8 }),
                    Event::PickedUp { by } => Some(EventSnap::PickedUp { by: by as u16 }),
                    Event::Dropped { at } => Some(EventSnap::Dropped { at: v(at) }),
                    Event::Planted { by, site, at } => Some(EventSnap::Planted { by: by as u16, site: site as u8, at: v(at) }),
                    Event::Defused { by } => Some(EventSnap::Defused { by: by as u16 }),
                    Event::Detonated { at } => Some(EventSnap::Detonated { at: v(at) }),
                    Event::Ability { by, key } => Some(EventSnap::Ability { by: by as u16, key }),
                    Event::Flare { at } => Some(EventSnap::Flare { at: v(at) }),
                    _ => None,
                })
                .collect(),
            phase: match self.round.phase {
                Phase::Buy => 0,
                Phase::Fight => 1,
                Phase::Break => 2,
            },
            phase_left: self.round.left,
            round: self.round.number,
            strikes: self.strikes.iter().map(|s| (s.by as u16, v(s.at), s.left)).collect(),
            charge: ChargeSnap::of(&self.charge),
            kit: KitSnap {
                throws: self.throws.iter().map(|t| (SKILLS.iter().position(|&k| k == t.kind).unwrap_or(0) as u8, v(t.pos))).collect(),
                clouds: self.clouds.iter().map(|c| (v(c.at), c.left)).collect(),
                walls: self.barriers.iter().map(|b| (v(b.at), b.along_x, b.team as u16, b.left)).collect(),
                darts: self.darts.iter().map(|d| (v(d.at), d.team as u16, d.left)).collect(),
            },
        }
    }

    /// Take on the host's snapshot. Our own fighter (`me`) keeps its predicted movement unless it has drifted
    /// more than a metre from the host's; everyone else moves to where the host has them. Returns the
    /// snapshot's events as match events, for effects and the kill feed.
    pub fn apply(&mut self, s: &Snapshot, me: usize) -> Vec<Event> {
        self.mode = Mode::from_name(&s.mode);
        self.time = s.time;
        self.score = s.score;
        self.winner = (s.winner >= 0).then_some(s.winner as usize);
        self.over_in = (s.over_in > 0.0).then_some(s.over_in);
        self.round.phase = match s.phase {
            0 => Phase::Buy,
            2 => Phase::Break,
            _ => Phase::Fight,
        };
        self.round.left = s.phase_left;
        self.round.number = s.round;
        self.strikes = s.strikes.iter().map(|&(by, at, left)| Strike { by: by as usize, at: Vec3::from(at), left }).collect();
        self.charge = s.charge.charge();
        let k = &s.kit;
        self.throws = k.throws.iter().map(|&(kind, at)| Throw { kind: SKILLS[kind as usize % SKILLS.len()], by: 0, pos: Vec3::from(at), vel: Vec3::ZERO, age: 0.0 }).collect();
        self.clouds = k.clouds.iter().map(|&(at, left)| Cloud { at: Vec3::from(at), left }).collect();
        self.darts = k.darts.iter().map(|&(at, team, left)| Dart { at: Vec3::from(at), team: team as usize, left }).collect();
        let walls: Vec<Barrier> = k.walls.iter().map(|&(at, along_x, team, left)| Barrier { at: Vec3::from(at), along_x, team: team as usize, left }).collect();
        if walls.len() != self.barriers.len() || walls.iter().zip(&self.barriers).any(|(a, b)| a.at != b.at) {
            self.barriers = walls;
            self.rebuild_world();
        } else {
            self.barriers = walls;
        }
        while self.fighters.len() < s.fighters.len() {
            let n = self.fighters.len();
            self.fighters.push(self.fighters[n - 1].clone());
            self.controls.push(Default::default());
        }
        self.fighters.truncate(s.fighters.len());
        for (i, (f, n)) in self.fighters.iter_mut().zip(&s.fighters).enumerate() {
            f.name = n.name.clone();
            f.team = n.team as usize;
            f.health = n.health;
            f.respawn_in = n.respawn_in;
            f.dead_for = n.dead_for;
            f.kills = n.kills;
            f.deaths = n.deaths;
            if !n.slots.is_empty() {
                f.slots = n.slots.iter().map(|&k| k as usize).collect();
            }
            f.credits = n.credits;
            f.streak = n.streak;
            f.drone = n.drone;
            f.strikes = n.strikes;
            let (op, charges, ult, blind, shown) = n.kit;
            (f.kit.op, f.kit.charges, f.kit.ult, f.kit.blind, f.kit.shown) = (op as usize, charges, ult, blind, shown);
            f.weapon = n.weapon as usize;
            f.guns[f.weapon].ammo = n.ammo;
            f.guns[f.weapon].reloading = n.reloading;
            f.switching = n.switching;
            f.aiming = n.aiming;
            f.since_shot = n.since_shot;
            // Bots on the other side: no brain here, the host thinks for them.
            f.brain = None;
            let host = Vec3::from(n.pos);
            let respawned = n.alive && !f.alive;
            f.alive = n.alive;
            if i == me {
                if respawned || (f.body.pos - host).length() > 1.0 || !n.alive {
                    f.body.pos = host;
                    f.body.vel = Vec3::from(n.vel);
                }
                if respawned {
                    f.body.yaw = n.yaw;
                }
                continue;
            }
            f.body = Player { pos: host, vel: Vec3::from(n.vel), yaw: n.yaw, pitch: n.pitch, on_ground: n.on_ground, height: n.height, lean: n.lean, moves: f.body.moves };
        }
        s.events
            .iter()
            .map(|e| match *e {
                EventSnap::Shot { by, from, to, hit } => Event::Shot {
                    by: by as usize,
                    from: Vec3::from(from),
                    to: Vec3::from(to),
                    // Only whether it hit matters for drawing.
                    hit: hit.then_some(usize::MAX),
                },
                EventSnap::Hit { by, victim, head } => Event::Hit { by: by as usize, victim: victim as usize, damage: 0.0, head },
                EventSnap::Kill { by, victim, head } => Event::Kill { by: by as usize, victim: victim as usize, head },
                EventSnap::RoundOver { winner } => Event::RoundOver { winner: (winner >= 0).then_some(winner as usize) },
                EventSnap::Streak { by, kills } => Event::Streak { by: by as usize, kills },
                EventSnap::StrikeCalled { by, at } => Event::StrikeCalled { by: by as usize, at: Vec3::from(at) },
                EventSnap::StrikeHit { by, at } => Event::StrikeHit { by: by as usize, at: Vec3::from(at) },
                EventSnap::Bought { by, weapon } => Event::Bought { by: by as usize, weapon: weapon as usize },
                EventSnap::PickedUp { by } => Event::PickedUp { by: by as usize },
                EventSnap::Dropped { at } => Event::Dropped { at: Vec3::from(at) },
                EventSnap::Planted { by, site, at } => Event::Planted { by: by as usize, site: site as usize, at: Vec3::from(at) },
                EventSnap::Defused { by } => Event::Defused { by: by as usize },
                EventSnap::Detonated { at } => Event::Detonated { at: Vec3::from(at) },
                EventSnap::Ability { by, key } => Event::Ability { by: by as usize, key },
                EventSnap::Flare { at } => Event::Flare { at: Vec3::from(at) },
            })
            .collect()
    }

    /// Move only our own fighter (between snapshots, on a guest's screen).
    pub fn predict(&mut self, me: usize, controls: &crate::combat::Controls, dt: f32) {
        let world = &self.world;
        if let Some(f) = self.fighters.get_mut(me) {
            if f.alive {
                let mut input = controls.input;
                if self.round.phase == Phase::Buy && self.over_in.is_none() {
                    // Held in spawn while buying, as on the host.
                    (input.forward, input.right, input.jump, input.sprint) = (0.0, 0.0, false, false);
                }
                f.body.step(world, &input, dt);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::{Arena, Controls};
    use crate::World;

    fn game(people: &[&str], seed: u64) -> Match {
        let spawns = [vec![(Vec3::new(3.0, 0.0, 0.0), 0.0)], vec![(Vec3::new(57.0, 0.0, 0.0), 3.14)]];
        let arena = Arena { min: Vec3::new(0.0, -10.0, 0.0), max: Vec3::new(60.0, 10.0, 0.0) };
        let people: Vec<String> = people.iter().map(|s| s.to_string()).collect();
        Match::new(World::default(), spawns, arena, Mode::Team, &people, seed)
    }

    #[test]
    fn a_guest_sees_what_the_host_sees() {
        let mut host = game(&["Host", "Guest"], 1);
        let mut guest = game(&["Host", "Guest"], 99);
        for _ in 0..200 {
            host.controls[0] = Controls { fire: true, ..Default::default() };
            host.step(1.0 / 60.0);
        }
        let json = serde_json::to_string(&host.snapshot(&host.events.clone())).unwrap();
        let snap: Snapshot = serde_json::from_str(&json).unwrap();
        guest.apply(&snap, 1);
        for (i, (a, b)) in host.fighters.iter().zip(&guest.fighters).enumerate() {
            assert_eq!(a.name, b.name);
            assert_eq!(a.alive, b.alive);
            assert_eq!(a.kills, b.kills);
            // The guest's own fighter keeps its predicted place unless it is more than a metre out.
            let tolerance = if i == 1 { 1.0 } else { 1e-4 };
            assert!((a.body.pos - b.body.pos).length() <= tolerance);
        }
        assert_eq!(guest.score, host.score);
        assert!(json.len() < 6000, "{} bytes", json.len());
    }
}
