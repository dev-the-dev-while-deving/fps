//! What the host sends the other players: the whole match, a few times a second, as JSON. The host's browser runs
//! the match (`combat::Match`); everyone else draws these snapshots and predicts only their own movement.

use crate::combat::{Event, Match, Mode};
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
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum EventSnap {
    Shot { by: u16, from: [f32; 3], to: [f32; 3], hit: bool },
    Hit { by: u16, victim: u16, head: bool },
    Kill { by: u16, victim: u16, head: bool },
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
                    }
                })
                .collect(),
            events: events
                .iter()
                .filter_map(|e| match *e {
                    Event::Shot { by, from, to, hit } => Some(EventSnap::Shot { by: by as u16, from: v(from), to: v(to), hit: hit.is_some() }),
                    Event::Hit { by, victim, head, .. } => Some(EventSnap::Hit { by: by as u16, victim: victim as u16, head }),
                    Event::Kill { by, victim, head } => Some(EventSnap::Kill { by: by as u16, victim: victim as u16, head }),
                    _ => None,
                })
                .collect(),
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
            f.body = Player { pos: host, vel: Vec3::from(n.vel), yaw: n.yaw, pitch: n.pitch, on_ground: n.on_ground, height: n.height, moves: f.body.moves };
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
            })
            .collect()
    }

    /// Move only our own fighter (between snapshots, on a guest's screen).
    pub fn predict(&mut self, me: usize, controls: &crate::combat::Controls, dt: f32) {
        let world = &self.world;
        if let Some(f) = self.fighters.get_mut(me) {
            if f.alive {
                f.body.step(world, &controls.input, dt);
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
