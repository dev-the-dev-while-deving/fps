//! Prints how far each locomotion clip's feet travel, to set stride lengths.
use afterglow_look::{character, operative, CHARACTERS};
fn main() {
    let anim = operative(0).unwrap();
    for c in &CHARACTERS[..2] {
        let m = character(c, 0, &anim).unwrap();
        let feet = [m.node("Foot.L").unwrap(), m.node("Foot.R").unwrap()];
        for name in
            ["Slide_Loop", "ClimbUp_1m", "Walk_Loop", "Jog_Fwd_Loop", "Sprint_Loop", "Crouch_Fwd_Loop", "Run", "Run_Back", "Run_Left", "Run_Right", "Walk"]
        {
            let Some(k) = m.clip(name) else {
                println!("{name}: missing");
                continue;
            };
            let d = m.clips[k].duration;
            let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
            let mut minz = f32::MAX;
            for s in 0..120 {
                let (_, f) = m.pose_with(Some(k), d * s as f32 / 120.0, &feet);
                for (j, fr) in f.iter().enumerate() {
                    let p = fr.w_axis;
                    lo[0] = lo[0].min(p.x);
                    hi[0] = hi[0].max(p.x);
                    lo[1] = lo[1].min(p.y);
                    hi[1] = hi[1].max(p.y);
                    let _ = j;
                    minz = minz.min(p.z);
                }
            }
            // While a foot is down (within 3 cm of the lowest), how fast it slides back: the clip's ground speed.
            let n = 240;
            let pos: Vec<Vec<glam::Vec3>> =
                (0..=n).map(|s| m.pose_with(Some(k), d * s as f32 / n as f32, &feet).1.iter().map(|f| f.w_axis.truncate()).collect()).collect();
            let (mut v, mut cnt) = (glam::Vec2::ZERO, 0);
            let low: Vec<f32> = (0..2).map(|j| pos.iter().map(|p| p[j].z).fold(f32::MAX, f32::min)).collect();
            for s in 0..n {
                for j in 0..2 {
                    if pos[s][j].z < low[j] + 0.04 && pos[s + 1][j].z < low[j] + 0.04 {
                        v += (pos[s + 1][j] - pos[s][j]).truncate() / (d / n as f32);
                        cnt += 1;
                    }
                }
            }
            let v = v / cnt.max(1) as f32;
            let at_low = |j: usize| (0..n).min_by(|&a, &b| pos[a][j].z.partial_cmp(&pos[b][j].z).unwrap()).unwrap() as f32 / n as f32;
            println!("  {name} low L {:.2} R {:.2}", at_low(0), at_low(1));
            println!("  {name} ground velocity {:.2} {:.2} ({:.2} m/s), down {:.0}%", v.x, v.y, v.length(), 50.0 * cnt as f32 / n as f32);
            if false {
                println!("{} {name}: dur {d:.2} x {:.2}..{:.2} y {:.2}..{:.2} minz {minz:.2}", c.name, lo[0], hi[0], lo[1], hi[1]);
            }
        }
    }
}
