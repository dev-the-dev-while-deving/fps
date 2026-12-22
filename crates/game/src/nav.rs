//! Finding a way around: a grid over the arena, cells blocked where a box stands in the way of a body, and A*
//! over it, so bots walk around cover instead of into it.

use crate::{Aabb, World, RADIUS, STEP};
use glam::{IVec2, Vec3};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Grid cell size, metres.
pub const CELL: f32 = 1.0;

#[derive(Clone, Debug, Default)]
pub struct Nav {
    origin: Vec3,
    w: i32,
    h: i32,
    blocked: Vec<bool>,
    /// Cells only blocked by something low enough to jump or climb over (barriers, crates): passable, dearly.
    low: Vec<bool>,
}

/// Obstacles no taller than this are jumped or climbed rather than walked around.
pub const CLIMB: f32 = 1.25;

impl Nav {
    /// A grid over `min`..`max` (the ground plane) for `world`.
    pub fn new(world: &World, min: Vec3, max: Vec3) -> Nav {
        let origin = Vec3::new(min.x, min.y, 0.0);
        let w = ((max.x - min.x) / CELL).ceil().max(1.0) as i32;
        let h = ((max.y - min.y) / CELL).ceil().max(1.0) as i32;
        let mut blocked = vec![false; (w * h) as usize];
        let mut tall = vec![false; (w * h) as usize];
        let pad = RADIUS + 0.1;
        for b in &world.boxes {
            // Only what stands between the step height and head height is in the way.
            if b.max.z <= STEP || b.min.z >= 1.9 {
                continue;
            }
            let is_tall = b.max.z > CLIMB || b.min.z > STEP;
            let lo = ((b.min.truncate() - origin.truncate() - pad) / CELL).floor().as_ivec2().max(IVec2::ZERO);
            let hi = ((b.max.truncate() - origin.truncate() + pad) / CELL).ceil().as_ivec2().min(IVec2::new(w, h));
            for y in lo.y..hi.y {
                for x in lo.x..hi.x {
                    blocked[(y * w + x) as usize] = true;
                    tall[(y * w + x) as usize] |= is_tall;
                }
            }
        }
        let low = blocked.iter().zip(&tall).map(|(&b, &t)| b && !t).collect();
        let blocked = tall;
        Nav { origin, w, h, blocked, low }
    }

    fn cell(&self, p: Vec3) -> IVec2 {
        ((p.truncate() - self.origin.truncate()) / CELL).floor().as_ivec2().clamp(IVec2::ZERO, IVec2::new(self.w - 1, self.h - 1))
    }

    fn centre(&self, c: IVec2) -> Vec3 {
        self.origin + Vec3::new((c.x as f32 + 0.5) * CELL, (c.y as f32 + 0.5) * CELL, 0.0)
    }

    fn open(&self, c: IVec2) -> bool {
        c.x >= 0 && c.y >= 0 && c.x < self.w && c.y < self.h && !self.blocked[(c.y * self.w + c.x) as usize]
    }

    /// Whether a point stands on a free cell (not even a low obstacle there).
    pub fn free(&self, p: Vec3) -> bool {
        let c = self.cell(p);
        self.open(c) && !self.low[(c.y * self.w + c.x) as usize]
    }

    /// Whether a low obstacle (to jump or climb) is at `p`.
    pub fn low_at(&self, p: Vec3) -> bool {
        let c = self.cell(p);
        self.low[(c.y * self.w + c.x) as usize]
    }

    /// The nearest free cell's middle to `p` (searching outwards a little).
    pub fn nearest_free(&self, p: Vec3) -> Vec3 {
        let c = self.cell(p);
        for r in 0..8 {
            for dy in -r..=r {
                for dx in -r..=r {
                    let k = c + IVec2::new(dx, dy);
                    if (dx.abs() == r || dy.abs() == r) && self.open(k) && !self.low[(k.y * self.w + k.x) as usize] {
                        return self.centre(k);
                    }
                }
            }
        }
        p
    }

    /// Whether a body could walk straight from `a` to `b` without meeting a blocked cell.
    pub fn clear_line(&self, a: Vec3, b: Vec3) -> bool {
        let d = (b - a).truncate();
        let n = (d.length() / (CELL * 0.4)).ceil().max(1.0) as i32;
        (0..=n).all(|k| self.open(self.cell(a + (d * (k as f32 / n as f32)).extend(0.0))))
    }

    /// Waypoints from `from` to `to` (the last one `to` itself, or the nearest free spot), smoothed so they turn
    /// only where they must. Empty when there is no way.
    pub fn path(&self, from: Vec3, to: Vec3) -> Vec<Vec3> {
        let goal_p = if self.free(to) { to } else { self.nearest_free(to) };
        let (start, goal) = (self.cell(from), self.cell(goal_p));
        if start == goal || self.clear_line(from, goal_p) {
            return vec![goal_p];
        }
        let idx = |c: IVec2| (c.y * self.w + c.x) as usize;
        let n = (self.w * self.h) as usize;
        let mut cost = vec![u32::MAX; n];
        let mut came = vec![u32::MAX; n];
        let mut open = BinaryHeap::new();
        let guess = |c: IVec2| {
            let d = (c - goal).abs();
            (d.x.max(d.y) * 10 + d.x.min(d.y) * 4) as u32
        };
        cost[idx(start)] = 0;
        open.push(Reverse((guess(start), idx(start) as u32)));
        let mut found = false;
        while let Some(Reverse((_, k))) = open.pop() {
            let c = IVec2::new(k as i32 % self.w, k as i32 / self.w);
            if c == goal {
                found = true;
                break;
            }
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
                let nb = c + IVec2::new(dx, dy);
                if !self.open(nb) {
                    continue;
                }
                // No cutting corners past a blocked cell.
                if dx != 0 && dy != 0 && (!self.open(c + IVec2::new(dx, 0)) || !self.open(c + IVec2::new(0, dy))) {
                    continue;
                }
                let step = if dx != 0 && dy != 0 { 14 } else { 10 } * if self.low[idx(nb)] { 4 } else { 1 };
                let nc = cost[k as usize] + step;
                if nc < cost[idx(nb)] {
                    cost[idx(nb)] = nc;
                    came[idx(nb)] = k;
                    open.push(Reverse((nc + guess(nb), idx(nb) as u32)));
                }
            }
        }
        if !found {
            return vec![];
        }
        let mut cells = vec![goal];
        let mut k = idx(goal);
        while came[k] != u32::MAX {
            k = came[k] as usize;
            cells.push(IVec2::new(k as i32 % self.w, k as i32 / self.w));
        }
        cells.reverse();
        // String-pull: from each kept point, skip ahead to the furthest point still in a straight clear line.
        let pts: Vec<Vec3> = cells.iter().map(|&c| self.centre(c)).collect();
        let mut out = vec![];
        let mut at = from;
        let mut i = 0;
        while i < pts.len() {
            let mut j = pts.len() - 1;
            while j > i && !self.clear_line(at, pts[j]) {
                j -= 1;
            }
            at = pts[j];
            out.push(at);
            i = j + 1;
        }
        if let Some(last) = out.last_mut() {
            *last = goal_p;
        }
        out
    }

    /// Whether a box is solid where a body would stand (for checks).
    pub fn box_blocks(b: &Aabb) -> bool {
        b.max.z > STEP && b.min.z < 1.9
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_goes_around_a_wall() {
        let world = World { boxes: vec![Aabb::new(Vec3::new(9.0, -6.0, 0.0), Vec3::new(10.0, 6.0, 3.0))] };
        let nav = Nav::new(&world, Vec3::new(0.0, -10.0, 0.0), Vec3::new(20.0, 10.0, 0.0));
        let p = nav.path(Vec3::new(2.0, 0.0, 0.0), Vec3::new(18.0, 0.0, 0.0));
        assert!(p.len() >= 2, "{p:?}");
        assert!((p.last().unwrap().x - 18.0).abs() < 0.01);
        let mut at = Vec3::new(2.0, 0.0, 0.0);
        for &q in &p {
            assert!(nav.clear_line(at, q), "{at} to {q}");
            at = q;
        }
        // Straight across open ground is one step.
        assert_eq!(nav.path(Vec3::new(2.0, 8.0, 0.0), Vec3::new(18.0, 8.0, 0.0)).len(), 1);
    }
}
