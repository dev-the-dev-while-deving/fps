//! The game rules. For now: a first-person player moving through a world of solid boxes.
//!
//! Coordinates are metres with z up, as in apex-render. The player is an upright box around their feet
//! position. Everything here is deterministic for a given sequence of inputs and steps, so the same code can
//! run in the browser (to predict) and on the server (to decide).

pub mod combat;
pub mod nav;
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
    /// Lean around a corner: -1 left to 1 right (0 upright).
    #[serde(default)]
    pub lean: f32,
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
const GROUND_ACCEL: f32 = 14.0;
const AIR_ACCEL: f32 = 3.0;
const FRICTION: f32 = 9.0;
/// Seconds after running off an edge that a jump still works, and before landing that a jump press is kept.
pub const COYOTE_TIME: f32 = 0.12;
pub const JUMP_BUFFER: f32 = 0.12;
const MAX_PITCH: f32 = 1.5;
/// Sliding: entered by crouching at a sprint, at least this fast, for this long, with this little friction.
pub const SLIDE_SPEED: f32 = 11.0;
const SLIDE_TIME: f32 = 0.8;
const SLIDE_FRICTION: f32 = 0.8;
const SLIDE_COOLDOWN: f32 = 0.6;
/// Mantling: ledges up to this high above the feet are climbed by jumping into them, rising this fast.
pub const MANTLE_REACH: f32 = 2.1;
const MANTLE_SPEED: f32 = 5.0;
/// Wall-running: most seconds per jump, and how much of gravity still pulls meanwhile.
pub const WALL_RUN_TIME: f32 = 1.1;
const WALL_GRAVITY: f32 = 0.2;
const WALL_KICK: f32 = 5.5;
/// Leaning: how far the head and shoulders move out at a full lean, how fast a lean comes on, and the most
/// speed while leaning (a careful walk).
pub const LEAN_REACH: f32 = 0.42;
const LEAN_RATE: f32 = 7.0;
pub const LEAN_SPEED: f32 = 3.2;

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
    /// How far over they lean, -1 (left) to 1 (right).
    pub lean: f32,
    pub moves: Moves,
}

/// The state of the fancier moves: slide, mantle and wall-run.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moves {
    /// Seconds of slide left (negative: cooling down before the next).
    pub slide: f32,
    /// The ledge being climbed onto (its height), while mantling.
    pub mantle: Option<f32>,
    /// While wall-running: the wall's outward normal. And the wall-run time left before landing again.
    pub wall: Option<Vec3>,
    pub wall_left: f32,
    crouch_was: bool,
    jump_was: bool,
    /// Seconds since last on the ground (0 on it), and seconds left on a buffered jump press.
    air: f32,
    jump_buf: f32,
}

impl Player {
    pub fn new(pos: Vec3, yaw: f32) -> Self {
        Self { pos, vel: Vec3::ZERO, yaw, pitch: 0.0, on_ground: false, height: STAND_HEIGHT, lean: 0.0, moves: Moves { wall_left: WALL_RUN_TIME, ..Default::default() } }
    }

    /// Sliding, mantling or wall-running (for animation and the HUD).
    pub fn sliding(&self) -> bool {
        self.moves.slide > 0.0
    }
    pub fn wall_running(&self) -> bool {
        self.moves.wall.is_some()
    }

    /// Unit vector to the player's right, on the ground plane.
    pub fn right(&self) -> Vec3 {
        Vec3::new(self.yaw.sin(), -self.yaw.cos(), 0.0)
    }

    /// How far the head and shoulders are moved sideways (and down) by the lean.
    pub fn lean_offset(&self) -> Vec3 {
        self.right() * (self.lean * LEAN_REACH) - Vec3::Z * (0.07 * self.lean.abs())
    }

    /// Where the eyes are (out to the side when leaning).
    pub fn eye(&self) -> Vec3 {
        self.pos + Vec3::Z * (self.height - (STAND_HEIGHT - EYE)) + self.lean_offset()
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

        // Lean: only standing or crouched on the ground, and never into a wall.
        let busy = self.moves.slide > 0.0 || self.moves.mantle.is_some() || self.moves.wall.is_some() || !self.on_ground;
        let want = if busy { 0.0 } else { input.lean.clamp(-1.0, 1.0) };
        let step = LEAN_RATE * dt;
        let mut lean = self.lean + (want - self.lean).clamp(-step, step);
        if lean != 0.0 {
            // The head's box at that lean must be clear; ease off until it is.
            let head = |l: f32| {
                let c = self.pos + Vec3::Z * (self.height - 0.25) + self.right() * (l * LEAN_REACH);
                Aabb::new(c - Vec3::splat(0.14), c + Vec3::splat(0.14))
            };
            while lean.abs() > 0.02 && blocked(world, &head(lean)) {
                lean -= 0.1 * lean.signum();
            }
            if lean.abs() <= 0.02 {
                lean = 0.0;
            }
        }
        self.lean = lean;
        let leaning = self.lean.abs() > 0.15;

        // Wished direction on the ground plane.
        let fwd = Vec3::new(self.yaw.cos(), self.yaw.sin(), 0.0);
        let right = Vec3::new(fwd.y, -fwd.x, 0.0);
        let wish = (fwd * input.forward + right * input.right).clamp_length_max(1.0);
        let max_speed = if crouched {
            CROUCH_SPEED
        } else if leaning {
            LEAN_SPEED
        } else if input.sprint && input.forward > 0.3 {
            SPRINT_SPEED
        } else {
            WALK_SPEED
        };
        let target = wish * max_speed;
        let mut flat = self.vel.truncate().extend(0.0);
        let crouch_pressed = input.crouch && !self.moves.crouch_was;
        let jump_pressed = input.jump && !self.moves.jump_was;
        self.moves.crouch_was = input.crouch;
        self.moves.jump_was = input.jump;
        self.moves.air = if self.on_ground { 0.0 } else { self.moves.air + dt };
        self.moves.jump_buf = if jump_pressed { JUMP_BUFFER } else { (self.moves.jump_buf - dt).max(0.0) };

        // Mantle: climbing onto a ledge, straight up then over.
        if let Some(top) = self.moves.mantle {
            self.vel = Vec3::ZERO;
            let up = (top + 0.02 - self.pos.z).min(MANTLE_SPEED * dt);
            if up > 0.0 && !blocked(world, &self.bounds_at(self.pos + Vec3::Z * up, self.height)) {
                self.pos.z += up;
            }
            if self.pos.z >= top {
                self.moves.mantle = None;
                self.vel = fwd * 3.0;
                self.slide(world, fwd * 0.05, true);
            } else if up <= 0.0 {
                self.moves.mantle = None;
            }
            return;
        }
        if input.jump && input.forward > 0.3 && !crouched {
            if let Some(top) = self.ledge(world, fwd) {
                self.moves.mantle = Some(top);
                self.moves.slide = 0.0;
                self.moves.wall = None;
                return;
            }
        }

        // Slide: crouch at a sprint for a burst of speed that bleeds away.
        self.moves.slide += if self.moves.slide < 0.0 { dt } else { 0.0 };
        if self.on_ground && crouch_pressed && self.moves.slide >= 0.0 && flat.length() > WALK_SPEED + 0.5 {
            let along = flat.normalize_or(fwd);
            flat = along * flat.length().max(SLIDE_SPEED);
            self.moves.slide = SLIDE_TIME;
        }
        if self.moves.slide > 0.0 {
            self.moves.slide -= dt;
            if !input.crouch || !self.on_ground && self.vel.z > 0.0 {
                self.moves.slide = self.moves.slide.min(0.0);
            }
            if self.moves.slide <= 0.0 {
                self.moves.slide = -SLIDE_COOLDOWN;
            }
        }
        let sliding = self.moves.slide > 0.0;

        // Wall-run: in the air at speed beside a wall, running along it.
        if self.on_ground {
            self.moves.wall_left = WALL_RUN_TIME;
            self.moves.wall = None;
        } else if self.moves.wall.is_none() && self.moves.wall_left > 0.0 && input.forward > 0.3 && flat.length() > WALK_SPEED {
            self.moves.wall = self.wall_beside(world, flat);
        }
        if let Some(n) = self.moves.wall {
            self.moves.wall_left -= dt;
            let still = self.wall_beside(world, flat) == Some(n);
            if jump_pressed {
                // Kick off the wall: up and away.
                flat += n * WALL_KICK;
                self.vel.z = JUMP_SPEED * 0.9;
                self.moves.wall = None;
                self.moves.wall_left = 0.0;
            } else if !still || self.moves.wall_left <= 0.0 || input.forward <= 0.3 {
                self.moves.wall = None;
            } else {
                // Along the wall, at least a brisk run.
                let along = (flat - n * flat.dot(n)).normalize_or(fwd);
                flat = along * flat.length().max(SPRINT_SPEED);
                self.vel.z = self.vel.z.max(-1.0);
            }
        }

        if sliding {
            let speed = flat.length();
            if speed > 0.0 {
                flat *= (speed - SLIDE_FRICTION * speed.max(1.0) * dt).max(0.0) / speed;
            }
            // A little steering.
            flat += (wish * flat.length() - flat).clamp_length_max(1.5 * dt);
        } else if self.on_ground {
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

        // A jump: held on the ground, pressed a moment before landing, or a moment after running off an edge.
        let grounded = self.on_ground || (self.moves.air < COYOTE_TIME && self.vel.z <= 0.0);
        let wants = (self.on_ground && input.jump) || self.moves.jump_buf > 0.0;
        if grounded && wants && (!crouched || sliding) && self.moves.wall.is_none() {
            // Jumping out of a slide keeps its speed.
            self.vel.z = JUMP_SPEED;
            self.on_ground = false;
            self.moves.air = COYOTE_TIME;
            self.moves.jump_buf = 0.0;
            self.moves.slide = self.moves.slide.min(0.0);
        }
        self.vel.z -= GRAVITY * dt * if self.moves.wall.is_some() { WALL_GRAVITY } else { 1.0 };

        let was_on_ground = self.on_ground;
        self.slide(world, self.vel * dt, was_on_ground);
    }

    /// A ledge ahead within reach that there is room to stand on: its height.
    fn ledge(&self, world: &World, fwd: Vec3) -> Option<f32> {
        let ahead = self.bounds_at(self.pos + fwd * 0.3, self.height);
        if !blocked(world, &ahead) {
            return None;
        }
        let top = world
            .boxes
            .iter()
            .filter(|w| w.overlaps(&ahead))
            .map(|w| w.max.z)
            .fold(f32::MIN, f32::max);
        let rise = top - self.pos.z;
        if rise <= STEP || rise > MANTLE_REACH {
            return None;
        }
        let on = self.bounds_at(Vec3::new(self.pos.x, self.pos.y, top + 0.01) + fwd * 0.45, self.height);
        let up = self.bounds_at(Vec3::new(self.pos.x, self.pos.y, top + 0.01), self.height);
        (!blocked(world, &on) && !blocked(world, &up)).then_some(top)
    }

    /// The outward normal of a wall right beside the player (left or right of `flat`, the way they move).
    fn wall_beside(&self, world: &World, flat: Vec3) -> Option<Vec3> {
        let along = flat.normalize_or_zero();
        let side = Vec3::new(-along.y, along.x, 0.0);
        for s in [side, -side] {
            let probe = self.bounds_at(self.pos + s * 0.25 + Vec3::Z * 0.3, self.height - 0.6);
            if blocked(world, &probe) {
                // Axis-aligned walls: the normal is the axis the probe went along, pointing back.
                let n = if s.x.abs() > s.y.abs() { Vec3::new(-s.x.signum(), 0.0, 0.0) } else { Vec3::new(0.0, -s.y.signum(), 0.0) };
                return Some(n);
            }
        }
        None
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
    fn a_jump_just_after_running_off_an_edge_still_works() {
        let w = World { boxes: vec![Aabb::new(Vec3::new(-5.0, -5.0, 0.0), Vec3::new(0.0, 5.0, 2.0))] };
        let mut p = Player::new(Vec3::new(-0.5, 0.0, 2.0), 0.0);
        run(&mut p, &w, Input::default(), 0.2);
        assert!(p.on_ground);
        // Walk off the edge, then press jump a few frames later.
        let mut steps = 0;
        while p.on_ground || p.pos.x - RADIUS < 0.0 {
            p.step(&w, &walk(0.0), DT);
            steps += 1;
            assert!(steps < 200);
        }
        for _ in 0..4 {
            p.step(&w, &walk(0.0), DT);
        }
        p.step(&w, &Input { jump: true, ..walk(0.0) }, DT);
        assert!(p.vel.z > JUMP_SPEED * 0.8, "coyote jump, vz {}", p.vel.z);
    }

    #[test]
    fn a_jump_pressed_just_before_landing_happens_on_landing() {
        let mut p = Player::new(Vec3::new(0.0, 0.0, 0.3), 0.0);
        // Fall until just above the ground, tap jump, let go.
        while p.pos.z > 0.08 {
            p.step(&World::default(), &Input::default(), DT);
        }
        p.step(&World::default(), &Input { jump: true, ..Default::default() }, DT);
        let mut jumped = false;
        for _ in 0..8 {
            p.step(&World::default(), &Input::default(), DT);
            jumped |= p.vel.z > JUMP_SPEED * 0.8;
        }
        assert!(jumped, "buffered jump");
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

    #[test]
    fn a_slide_out_of_a_sprint_goes_further_than_running() {
        let w = World::default();
        let sprint = Input { sprint: true, ..walk(0.0) };
        let mut a = Player::new(Vec3::ZERO, 0.0);
        run(&mut a, &w, sprint, 1.5);
        let mut b = a.clone();
        let start = a.pos.x;
        // Crouch while sprinting: a burst that bleeds away.
        run(&mut a, &w, Input { crouch: true, ..sprint }, 0.4);
        assert!(a.sliding(), "sliding");
        let slid = a.pos.x - start;
        run(&mut b, &w, sprint, 0.4);
        assert!(slid > b.pos.x - start + 0.5, "slid {slid}, ran {}", b.pos.x - start);
        // It ends, then you are crouched at crouch speed.
        run(&mut a, &w, Input { crouch: true, ..sprint }, 1.5);
        assert!(!a.sliding() && (a.speed() - CROUCH_SPEED).abs() < 0.1, "{}", a.speed());
        // Crouching from a walk is no slide.
        let mut c = Player::new(Vec3::ZERO, 0.0);
        run(&mut c, &w, walk(0.0), 1.0);
        run(&mut c, &w, Input { crouch: true, ..walk(0.0) }, 0.1);
        assert!(!c.sliding());
    }

    #[test]
    fn holding_jump_at_a_chest_high_wall_climbs_onto_it() {
        let wall = Aabb::new(Vec3::new(1.0, -3.0, 0.0), Vec3::new(4.0, 3.0, 1.6));
        let w = World { boxes: vec![wall] };
        let mut p = Player::new(Vec3::ZERO, 0.0);
        run(&mut p, &w, Input::default(), 0.2);
        run(&mut p, &w, Input { jump: true, ..walk(0.0) }, 1.5);
        run(&mut p, &w, walk(0.0), 0.3);
        assert!(p.pos.z > 1.59 && p.pos.x > 1.0, "{:?}", p.pos);
        // Too tall to reach: stays below.
        let tall = Aabb::new(Vec3::new(1.0, -3.0, 0.0), Vec3::new(4.0, 3.0, 3.5));
        let w = World { boxes: vec![tall] };
        let mut p = Player::new(Vec3::ZERO, 0.0);
        run(&mut p, &w, Input::default(), 0.2);
        run(&mut p, &w, Input { jump: true, ..walk(0.0) }, 1.5);
        assert!(p.pos.x < 1.0, "{:?}", p.pos);
    }

    #[test]
    fn running_along_a_wall_in_the_air_keeps_you_up() {
        // A long wall on the left (+y side) of a run along +x.
        let wall = Aabb::new(Vec3::new(-5.0, 0.5, 0.0), Vec3::new(60.0, 1.5, 6.0));
        let w = World { boxes: vec![wall] };
        let sprint = Input { sprint: true, ..walk(0.0) };
        let air_time = |wall_run: bool| {
            let mut p = Player::new(Vec3::new(0.0, if wall_run { 0.5 - RADIUS - 0.05 } else { -4.0 }, 0.0), 0.0);
            run(&mut p, &w, sprint, 1.0);
            p.step(&w, &Input { jump: true, ..sprint }, DT);
            let mut t = DT;
            let mut ran = false;
            while !p.on_ground && t < 4.0 {
                p.step(&w, &sprint, DT);
                ran |= p.wall_running();
                t += DT;
            }
            (t, ran)
        };
        let (plain, ran0) = air_time(false);
        let (along, ran1) = air_time(true);
        assert!(!ran0 && ran1);
        assert!(along > plain + 0.3, "wall {along}, plain {plain}");
        // Jumping off the wall pushes away from it.
        let mut p = Player::new(Vec3::new(0.0, 0.5 - RADIUS - 0.05, 0.0), 0.0);
        run(&mut p, &w, sprint, 1.0);
        p.step(&w, &Input { jump: true, ..sprint }, DT);
        run(&mut p, &w, sprint, 0.3);
        assert!(p.wall_running());
        p.step(&w, &Input { jump: true, ..sprint }, DT);
        assert!(!p.wall_running() && p.vel.y < -3.0, "{:?}", p.vel);
    }
}
