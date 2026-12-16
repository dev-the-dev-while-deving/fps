//! The game rules. For now: a first-person player moving through a world of solid boxes.
//!
//! Coordinates are metres with z up, as in apex-render. The player is an upright box around their feet
//! position. Everything here is deterministic for a given sequence of inputs and steps, so the same code can
//! run in the browser (to predict) and on the server (to decide).

pub mod combat;
pub mod net;

use glam::Vec3;

/// A solid axis-aligned box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    pub fn new(min: Vec3, max: Vec3) -> Self {
        Self { min: min.min(max), max: min.max(max) }
    }

    pub fn overlaps(&self, o: &Aabb) -> bool {
        self.min.x < o.max.x
            && self.max.x > o.min.x
            && self.min.y < o.max.y
            && self.max.y > o.min.y
            && self.min.z < o.max.z
            && self.max.z > o.min.z
    }
}

/// The solid parts of a map: the ground at z = 0 and a set of boxes.
#[derive(Clone, Debug, Default)]
pub struct World {
    pub boxes: Vec<Aabb>,
}

/// What the player asks for in one step.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Input {
    /// -1 back to 1 forward.
    pub forward: f32,
    /// -1 left to 1 right.
    pub right: f32,
    pub jump: bool,
    pub sprint: bool,
    pub crouch: bool,
    /// Where the player looks: yaw from +x towards +y and pitch up, radians.
    pub yaw: f32,
    pub pitch: f32,
}

pub const RADIUS: f32 = 0.35;
pub const STAND_HEIGHT: f32 = 1.8;
pub const CROUCH_HEIGHT: f32 = 1.2;
/// Eye height above the feet when standing.
pub const EYE: f32 = 1.62;
pub const WALK_SPEED: f32 = 5.0;
pub const SPRINT_SPEED: f32 = 7.6;
pub const CROUCH_SPEED: f32 = 2.6;
pub const GRAVITY: f32 = 19.0;
/// Take-off speed of a jump: a jump clears about 1.1 m.
pub const JUMP_SPEED: f32 = 6.4;
/// Highest ledge walked up without jumping (kerbs, steps).
pub const STEP: f32 = 0.45;
const GROUND_ACCEL: f32 = 12.0;
const AIR_ACCEL: f32 = 2.0;
const FRICTION: f32 = 8.0;
const MAX_PITCH: f32 = 1.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Player {
    /// Middle of the feet.
    pub pos: Vec3,
    pub vel: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
    /// Current height of the body (between crouching and standing).
    pub height: f32,
}

impl Player {
    pub fn new(pos: Vec3, yaw: f32) -> Self {
        Self { pos, vel: Vec3::ZERO, yaw, pitch: 0.0, on_ground: false, height: STAND_HEIGHT }
    }

    /// Where the eyes are.
    pub fn eye(&self) -> Vec3 {
        self.pos + Vec3::Z * (self.height - (STAND_HEIGHT - EYE))
    }

    /// Unit vector the player looks along.
    pub fn look_dir(&self) -> Vec3 {
        let (cp, sp) = (self.pitch.cos(), self.pitch.sin());
        Vec3::new(self.yaw.cos() * cp, self.yaw.sin() * cp, sp)
    }

    fn bounds_at(&self, pos: Vec3, height: f32) -> Aabb {
        Aabb::new(
            pos - Vec3::new(RADIUS, RADIUS, 0.0),
            pos + Vec3::new(RADIUS, RADIUS, height),
        )
    }

    pub fn bounds(&self) -> Aabb {
        self.bounds_at(self.pos, self.height)
    }

    /// Horizontal speed, m/s.
    pub fn speed(&self) -> f32 {
        self.vel.truncate().length()
    }

    /// Advance by `dt` seconds.
    pub fn step(&mut self, world: &World, input: &Input, dt: f32) {
        self.yaw = input.yaw;
        self.pitch = input.pitch.clamp(-MAX_PITCH, MAX_PITCH);

        // Crouch, and stand back up only where there is head room.
        let want = if input.crouch { CROUCH_HEIGHT } else { STAND_HEIGHT };
        let next = if want > self.height {
            (self.height + 6.0 * dt).min(want)
        } else {
            (self.height - 6.0 * dt).max(want)
        };
        if next <= self.height || !blocked(world, &self.bounds_at(self.pos, next)) {
            self.height = next;
        }
        let crouched = self.height < STAND_HEIGHT - 0.1;

        // Wished direction on the ground plane.
        let fwd = Vec3::new(self.yaw.cos(), self.yaw.sin(), 0.0);
        let right = Vec3::new(fwd.y, -fwd.x, 0.0);
        let wish = (fwd * input.forward + right * input.right).clamp_length_max(1.0);
        let max_speed = if crouched {
            CROUCH_SPEED
        } else if input.sprint && input.forward > 0.3 {
            SPRINT_SPEED
        } else {
            WALK_SPEED
        };
        let target = wish * max_speed;
        let mut flat = self.vel.truncate().extend(0.0);
        if self.on_ground {
            // Friction then acceleration towards the wished velocity.
            let speed = flat.length();
            if speed > 0.0 {
                let drop = speed.max(1.0) * FRICTION * dt;
                flat *= ((speed - drop).max(0.0)) / speed;
            }
            flat += (target - flat).clamp_length_max(GROUND_ACCEL * max_speed * dt);
        } else {
            // Some air control, never past the wished speed.
            let add = (target - flat).clamp_length_max(AIR_ACCEL * max_speed * dt);
            if wish.length_squared() > 0.0 {
                flat += add;
            }
        }
        self.vel.x = flat.x;
        self.vel.y = flat.y;

        if self.on_ground && input.jump && !crouched {
            self.vel.z = JUMP_SPEED;
            self.on_ground = false;
        }
        self.vel.z -= GRAVITY * dt;

        let was_on_ground = self.on_ground;
        self.slide(world, self.vel * dt, was_on_ground);
    }

    /// Move by `d`, one axis at a time, stopping at boxes and stepping up low ledges.
    fn slide(&mut self, world: &World, d: Vec3, can_step: bool) {
        for axis in 0..2 {
            let mut delta = Vec3::ZERO;
            delta[axis] = d[axis];
            if delta[axis] == 0.0 {
                continue;
            }
            let moved = self.pos + delta;
            if !blocked(world, &self.bounds_at(moved, self.height)) {
                self.pos = moved;
                continue;
            }
            // Step up: lift, move, then settle back down onto whatever is there.
            if can_step {
                let lifted = moved + Vec3::Z * STEP;
                if !blocked(world, &self.bounds_at(self.pos + Vec3::Z * STEP, self.height))
                    && !blocked(world, &self.bounds_at(lifted, self.height))
                {
                    let floor = floor_under(world, &self.bounds_at(lifted, self.height), STEP);
                    self.pos = Vec3::new(lifted.x, lifted.y, floor);
                    continue;
                }
            }
            self.vel[axis] = 0.0;
        }

        // Vertical.
        let moved = self.pos + Vec3::Z * d.z;
        let b = self.bounds_at(moved, self.height);
        if d.z <= 0.0 {
            let floor = floor_under(world, &self.bounds_at(self.pos, self.height), self.pos.z - moved.z + 0.05);
            if moved.z <= floor {
                self.pos.z = floor;
                self.vel.z = 0.0;
                self.on_ground = true;
            } else {
                self.pos.z = moved.z;
                self.on_ground = false;
            }
        } else if blocked(world, &b) {
            // Head hit a ceiling.
            self.vel.z = 0.0;
            self.on_ground = false;
        } else {
            self.pos.z = moved.z;
            self.on_ground = false;
        }
    }
}

fn blocked(world: &World, b: &Aabb) -> bool {
    b.min.z < -1e-4 || world.boxes.iter().any(|w| w.overlaps(b))
}

/// The highest surface under the footprint of `b` within `reach` below its bottom (the ground is z = 0).
fn floor_under(world: &World, b: &Aabb, reach: f32) -> f32 {
    let bottom = b.min.z;
    let mut floor = 0.0f32;
    for w in &world.boxes {
        let over = w.min.x < b.max.x && w.max.x > b.min.x && w.min.y < b.max.y && w.max.y > b.min.y;
        if over && w.max.z <= bottom + 1e-3 && w.max.z >= bottom - reach {
            floor = floor.max(w.max.z);
        }
    }
    floor
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn run(p: &mut Player, w: &World, i: Input, secs: f32) {
        for _ in 0..(secs / DT) as usize {
            p.step(w, &i, DT);
        }
    }

    fn walk(yaw: f32) -> Input {
        Input { forward: 1.0, yaw, ..Default::default() }
    }

    #[test]
    fn falls_to_the_ground_and_stands() {
        let mut p = Player::new(Vec3::new(0.0, 0.0, 3.0), 0.0);
        run(&mut p, &World::default(), Input::default(), 2.0);
        assert!(p.on_ground);
        assert!(p.pos.z.abs() < 1e-4);
        assert!((p.eye().z - EYE).abs() < 1e-3);
    }

    #[test]
    fn walks_and_sprints_at_their_speeds() {
        let w = World::default();
        let mut p = Player::new(Vec3::ZERO, 0.0);
        run(&mut p, &w, walk(0.0), 2.0);
        assert!((p.speed() - WALK_SPEED).abs() < 0.05, "{}", p.speed());
        run(&mut p, &w, Input { sprint: true, ..walk(0.0) }, 2.0);
        assert!((p.speed() - SPRINT_SPEED).abs() < 0.05, "{}", p.speed());
        assert!(p.pos.x > 20.0 && p.pos.y.abs() < 1e-3);
        // Letting go stops within half a second.
        run(&mut p, &w, Input::default(), 0.5);
        assert!(p.speed() < 0.01);
    }

    #[test]
    fn walls_stop_the_player_and_they_slide_along_them() {
        let w = World { boxes: vec![Aabb::new(Vec3::new(3.0, -10.0, 0.0), Vec3::new(4.0, 10.0, 3.0))] };
        let mut p = Player::new(Vec3::ZERO, 0.0);
        run(&mut p, &w, walk(0.0), 3.0);
        assert!(p.pos.x <= 3.0 - RADIUS + 1e-3 && p.pos.x > 2.5, "{}", p.pos.x);
        // Diagonally into the wall: the sideways part keeps going.
        run(&mut p, &w, walk(0.6), 1.0);
        assert!(p.pos.y > 1.5, "{:?}", p.pos);
        assert!(p.pos.x <= 3.0 - RADIUS + 1e-3);
    }

    #[test]
    fn kerbs_are_stepped_up_but_walls_are_not() {
        let kerb = Aabb::new(Vec3::new(2.0, -5.0, 0.0), Vec3::new(10.0, 5.0, 0.2));
        let w = World { boxes: vec![kerb] };
        let mut p = Player::new(Vec3::ZERO, 0.0);
        run(&mut p, &w, walk(0.0), 1.5);
        assert!(p.pos.x > 3.0 && (p.pos.z - 0.2).abs() < 1e-3, "{:?}", p.pos);
        let wall = Aabb::new(Vec3::new(2.0, -5.0, 0.0), Vec3::new(10.0, 5.0, 1.2));
        let mut p = Player::new(Vec3::ZERO, 0.0);
        run(&mut p, &World { boxes: vec![wall] }, walk(0.0), 1.5);
        assert!(p.pos.x < 2.0);
    }

    #[test]
    fn jumps_onto_a_crate() {
        let crate_box = Aabb::new(Vec3::new(1.5, -1.0, 0.0), Vec3::new(3.0, 1.0, 0.9));
        let w = World { boxes: vec![crate_box] };
        let mut p = Player::new(Vec3::ZERO, 0.0);
        run(&mut p, &w, Input::default(), 0.2);
        p.step(&w, &Input { jump: true, ..walk(0.0) }, DT);
        run(&mut p, &w, walk(0.0), 0.5);
        run(&mut p, &w, Input::default(), 0.5);
        assert!(p.on_ground && (p.pos.z - 0.9).abs() < 1e-3, "{:?}", p.pos);
    }

    #[test]
    fn crouching_is_slower_and_needs_head_room_to_stand() {
        let roof = Aabb::new(Vec3::new(2.0, -3.0, 1.4), Vec3::new(6.0, 3.0, 2.0));
        let w = World { boxes: vec![roof] };
        let mut p = Player::new(Vec3::ZERO, 0.0);
        run(&mut p, &w, Input { crouch: true, ..walk(0.0) }, 1.0);
        assert!((p.speed() - CROUCH_SPEED).abs() < 0.05);
        assert!(p.pos.x > 2.0, "crawled under the roof: {:?}", p.pos);
        // Let go of crouch under the roof: stays low.
        run(&mut p, &w, Input::default(), 0.5);
        assert!(p.height < 1.4);
        run(&mut p, &w, Input { crouch: true, ..walk(0.0) }, 2.0);
        run(&mut p, &w, Input::default(), 0.5);
        assert!((p.height - STAND_HEIGHT).abs() < 1e-3);
    }
}
