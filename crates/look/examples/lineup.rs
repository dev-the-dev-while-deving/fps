//! A line-up of candidate character models wearing the operative's animations, for comparing them.
//!
//! cargo run --release -p afterglow-look --example lineup -- <out.png> <clip> <time> <a.glb> [b.glb ...]
use afterglow_look::{operative, Look, Model, Rig, View};
use apex_render::headless::Headless;
use apex_render::Camera;
use glam::Vec3;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (out, clip, time) = (&args[1], &args[2], args[3].parse::<f32>().unwrap());
    let mut gpu = Headless::new().expect("no GPU");
    let look = Look::new(&mut gpu.renderer, &gpu.device, "neon").unwrap();
    let anim = operative(0).unwrap();
    let mut rigs = vec![];
    for p in &args[4..] {
        let mut m = if p == "operative" { operative(0).unwrap() } else { Model::from_glb(&std::fs::read(p).unwrap()).unwrap() };
        m.borrow_clips(&anim);
        rigs.push(Rig::upload(&mut gpu.renderer, &gpu.device, m));
    }
    for (tag, hour) in [("dawn", afterglow_look::DAWN_HOUR), ("day", 12.0)] {
        let (style, atmo) = Look::style_at(hour);
        let mut scene = look.scene(&View { eye: Vec3::new(0.0, 0.0, -50.0), no_gun: true, ..Default::default() }, atmo);
        let n = rigs.len() as f32;
        for (i, r) in rigs.iter().enumerate() {
            let y = (i as f32 - (n - 1.0) / 2.0) * 1.1;
            let yaw: f32 = std::env::var("YAW").ok().and_then(|v| v.parse().ok()).unwrap_or(std::f32::consts::PI - 0.35);
            r.items(Vec3::new(20.0, y, 0.0), yaw, r.model.clip(clip), time, false, None, &mut scene.items);
        }
        scene.camera = Camera { eye: Vec3::new(14.5, 0.0, 1.5), target: Vec3::new(20.0, 0.0, 1.0), near: 0.1, far: 700.0, fov_scale: 0.42 + 0.06 * n, roll: 0.0 };
        gpu.render(1280, 720, &scene, &style);
        let (px, _) = gpu.render(1280, 720, &scene, &style);
        image::save_buffer(out.replace(".png", &format!("-{tag}.png")), &px, 1280, 720, image::ExtendedColorType::Rgba8).unwrap();
    }
}
