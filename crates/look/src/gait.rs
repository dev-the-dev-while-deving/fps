//! How the other players' bodies move: a blend of locomotion clips picked by which way and how fast each one
//! goes, with the feet kept on the ground speed and every change faded in rather than switched.

use crate::Figure;
use afterglow_game::{Player, CROUCH_SPEED};
use glam::Vec2;

/// A looping step clip: its name, length (seconds) and where in its cycle the left foot comes down (0 to 1),
/// so that clips mixed together put their feet down together. Measured with `examples/strides.rs`.
struct Step {
    clip: &'static str,
    duration: f32,
    left_down: f32,
}

const FORWARD: Step = Step { clip: "Jog_Fwd_Loop", duration: 0.93, left_down: 0.02 };
const SPRINT: Step = Step { clip: "Sprint_Loop", duration: 0.67, left_down: 0.02 };
const BACK: Step = Step { clip: "Run_Back", duration: 0.83, left_down: 0.39 };
const LEFT: Step = Step { clip: "Run_Left", duration: 0.79, left_down: 0.17 };
const RIGHT: Step = Step { clip: "Run_Right", duration: 0.79, left_down: 0.67 };
const CROUCH: Step = Step { clip: "Crouch_Fwd_Loop", duration: 2.0, left_down: 0.14 };

/// The clips' weights, each eased towards where it is going.
#[derive(Clone, Copy, Debug, Default)]
struct Weights {
    idle: f32,
    forward: f32,
    sprint: f32,
    back: f32,
    left: f32,
    right: f32,
    crouch_idle: f32,
    crouch: f32,
    air: f32,
    slide: f32,
}

impl Weights {
    fn ease(&mut self, to: &Weights, k: f32) {
        let e = |a: &mut f32, b: f32| *a += (b - *a) * k;
        e(&mut self.idle, to.idle);
        e(&mut self.forward, to.forward);
        e(&mut self.sprint, to.sprint);
        e(&mut self.back, to.back);
        e(&mut self.left, to.left);
        e(&mut self.right, to.right);
        e(&mut self.crouch_idle, to.crouch_idle);
        e(&mut self.crouch, to.crouch);
        e(&mut self.air, to.air);
        e(&mut self.slide, to.slide);
    }
}

/// One player's body motion.
#[derive(Clone, Copy, Debug, Default)]
pub struct Gait {
    /// Where in the step cycle they are, 0 to 1.
    phase: f32,
    /// Their velocity in their own frame (x ahead, y to the left), eased so turns blend.
    local: Vec2,
    w: Weights,
    hips_yaw: f32,
    /// Seconds in the air and sliding (for those clips' times).
    air: f32,
    slid: f32,
    /// A hit's knock (0 to 1) and a shot's kick, both fading.
    pub flinch: f32,
    pub kick: f32,
    started: bool,
}

/// How far one whole step cycle (two steps) carries a runner at `speed`: longer strides as they go faster, as
/// people run.
fn cycle_length(speed: f32, low: bool) -> f32 {
    if low {
        (0.9 + 0.75 * speed).clamp(1.2, 3.4)
    } else {
        (1.3 + 0.52 * speed).clamp(1.6, 5.4)
    }
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Gait {
    /// Move the gait on by `dt` for a body.
    pub fn step(&mut self, body: &Player, dt: f32) {
        let fwd = Vec2::new(body.yaw.cos(), body.yaw.sin());
        let v = body.vel.truncate();
        let local = Vec2::new(v.dot(fwd), fwd.perp_dot(v));
        let k = |rate: f32| 1.0 - (-rate * dt).exp();
        if !self.started {
            self.started = true;
            self.local = local;
        }
        self.local += (local - self.local) * k(12.0);
        let speed = self.local.length();
        let low = body.height < 1.5;
        let air = !body.on_ground && body.moves.wall.is_none();
        let sliding = low && body.on_ground && v.length() > CROUCH_SPEED + 2.0;

        // The feet go round once per cycle length travelled.
        self.phase = (self.phase + speed * dt / cycle_length(speed, low)).fract();
        self.air = if air { self.air + dt } else { 0.0 };
        self.slid = if sliding { self.slid + dt } else { 0.0 };

        // Which way they go, as shares of ahead, back, left and right.
        let dir = if speed > 0.05 { self.local / speed } else { Vec2::X };
        let (ahead, back, left, right) = (dir.x.max(0.0), (-dir.x).max(0.0), dir.y.max(0.0), (-dir.y).max(0.0));
        let sum = (ahead + back + left + right).max(1e-4);
        let moving = smooth(0.15, 1.4, speed);
        let mut to = Weights::default();
        if air {
            to.air = 1.0;
        } else if sliding {
            // The library's slide lies well back: sat up a little, gun forward, it reads as a slide into a fight.
            to.slide = 0.6;
            to.crouch_idle = 0.4;
        } else if low {
            to.crouch = moving;
            to.crouch_idle = 1.0 - moving;
        } else {
            let fast = smooth(5.8, 7.2, speed) * (ahead / sum);
            to.forward = moving * ahead / sum * (1.0 - fast);
            to.sprint = moving * fast;
            to.back = moving * back / sum;
            to.left = moving * left / sum;
            to.right = moving * right / sum;
            to.idle = 1.0 - moving;
        }
        self.w.ease(&to, k(10.0));

        // Running on a diagonal the legs turn a little towards it, and the chest stays on the aim. Crouched there
        // are no side steps: the legs turn all the way round instead.
        let angle = dir.y.atan2(dir.x);
        let want = if speed < 0.4 || air {
            0.0
        } else if low {
            if dir.x >= -0.2 {
                angle.clamp(-1.4, 1.4)
            } else {
                (angle - std::f32::consts::PI.copysign(angle)).clamp(-1.0, 1.0)
            }
        } else if dir.x > 0.0 {
            angle * 0.35
        } else {
            (angle - std::f32::consts::PI.copysign(angle)) * 0.25
        };
        self.hips_yaw += (want - self.hips_yaw) * k(8.0);
        self.flinch *= (-7.0 * dt).exp();
        self.kick *= (-14.0 * dt).exp();
    }

    /// The clips as (name, time, weight), heaviest first, at `time` seconds of the match (for idles), and
    /// whether a crouched walk goes backwards.
    pub fn layers(&self, idle: &'static str, time: f32) -> Vec<(&'static str, f32, f32)> {
        let at = |s: &Step, reverse: bool| {
            let p = if reverse { 1.0 - self.phase } else { self.phase };
            (s.left_down + p).fract() * s.duration
        };
        let w = &self.w;
        let backwards = self.local.x < -0.3 && self.hips_yaw.abs() < 0.9;
        let mut v = vec![
            (idle, time, w.idle),
            (FORWARD.clip, at(&FORWARD, false), w.forward),
            (SPRINT.clip, at(&SPRINT, false), w.sprint),
            (BACK.clip, at(&BACK, false), w.back),
            (LEFT.clip, at(&LEFT, false), w.left),
            (RIGHT.clip, at(&RIGHT, false), w.right),
            ("Crouch_Idle_Loop", time, w.crouch_idle),
            (CROUCH.clip, at(&CROUCH, backwards), w.crouch),
            ("Jump_Loop", self.air, w.air),
            ("Slide_Loop", self.slid, w.slide),
        ];
        v.retain(|l| l.2 > 0.01);
        let total: f32 = v.iter().map(|l| l.2).sum();
        for l in &mut v {
            l.2 /= total.max(1e-4);
        }
        v.sort_by(|a, b| b.2.total_cmp(&a.2));
        v
    }

    /// `figure` posed in this gait: `idle` is the standing clip, `time` the match's clock (for idles), `pitch`
    /// where they aim, up positive.
    pub fn pose(&self, figure: Figure, idle: &'static str, time: f32, pitch: f32) -> Figure {
        let layers = self.layers(idle, time);
        let Some(&(clip, time, _)) = layers.first() else {
            return Figure { clip: idle, ..figure };
        };
        let mut blend = [("", 0.0, 0.0); 8];
        for (slot, l) in blend.iter_mut().zip(layers.iter().skip(1)) {
            *slot = *l;
        }
        // The chest follows the aim up and down, kicks with each shot and is knocked back by hits.
        let pitch = pitch.clamp(-0.9, 0.9) * 0.75 + self.kick * 0.07;
        Figure { clip, time, blend, hips_yaw: self.hips_yaw, pitch, flinch: self.flinch, ..figure }
    }

    /// The legs' turn towards where they run, radians to the left of the aim.
    pub fn hips_yaw(&self) -> f32 {
        self.hips_yaw
    }

    /// A body knocked by a hit from `from` (strength by damage).
    pub fn hit(&mut self, damage: f32) {
        self.flinch = (self.flinch + 0.35 + damage / 60.0).min(1.0);
    }

    /// A shot fired.
    pub fn shot(&mut self, heavy: bool) {
        self.kick = (self.kick + if heavy { 1.0 } else { 0.5 }).min(1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    fn runner(vel: Vec3) -> Player {
        let mut p = Player::new(Vec3::ZERO, 0.0);
        p.on_ground = true;
        p.vel = vel;
        p
    }

    #[test]
    fn running_left_blends_into_the_left_step_and_feet_follow_speed() {
        let mut g = Gait::default();
        let p = runner(Vec3::new(0.0, 5.0, 0.0));
        for _ in 0..60 {
            g.step(&p, 1.0 / 60.0);
        }
        let l = g.layers("Idle_Gun_Pointing", 0.0);
        assert_eq!(l[0].0, "Run_Left", "{l:?}");
        assert!(l[0].2 > 0.85);
        // A second at 5 m/s goes about 5 / 3.9 of a cycle.
        let before = g.phase;
        for _ in 0..30 {
            g.step(&p, 1.0 / 60.0);
        }
        let turned = (g.phase - before).rem_euclid(1.0);
        assert!((turned - 0.5 * 5.0 / cycle_length(5.0, false)).abs() < 0.05, "{turned}");
    }

    #[test]
    fn a_diagonal_mixes_two_steps_and_turns_the_hips() {
        let mut g = Gait::default();
        let p = runner(Vec3::new(3.5, -3.5, 0.0));
        for _ in 0..90 {
            g.step(&p, 1.0 / 60.0);
        }
        let l = g.layers("Idle_Gun_Pointing", 0.0);
        let names: Vec<&str> = l.iter().take(2).map(|l| l.0).collect();
        assert!(names.contains(&"Jog_Fwd_Loop") && names.contains(&"Run_Right"), "{l:?}");
        assert!(g.hips_yaw() < -0.15, "{}", g.hips_yaw());
    }
}
