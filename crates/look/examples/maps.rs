//! A still of each map from its first spawn, and one from above, for checking the layouts.
//!
//! cargo run --release -p afterglow-look --example maps -- <out-dir>

use afterglow_look::{map, Look, View};
use apex_render::headless::Headless;
use apex_render::Camera;
use glam::Vec3;

fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "target/maps".into()));
    std::fs::create_dir_all(&out).unwrap();
    let mut gpu = Headless::new().expect("no GPU adapter found");
    let mut look = Look::new(&mut gpu.renderer, &gpu.device, "neon").unwrap();
    let (style, atmo) = Look::style();
    for (id, _) in map::MAPS {
        look.set_map(id);
        let (at, yaw) = look.map.spawns[0][2];
        let v = View { eye: at + Vec3::Z * 1.62, yaw, pitch: -0.03, time: 2.0, ..Default::default() };
        let scene = look.scene(&v, atmo);
        gpu.render(960, 540, &scene, &style);
        let (px, _) = gpu.render(960, 540, &scene, &style);
        image::save_buffer(out.join(format!("{id}.png")), &px, 960, 540, image::ExtendedColorType::Rgba8).unwrap();
        let a = look.map.arena;
        let mid = (a.min + a.max) * 0.5;
        let mut scene = look.scene(&View { no_gun: true, ..v }, atmo);
        scene.camera = Camera { eye: mid + Vec3::new(-a.max.x * 0.55, -45.0, 45.0), target: mid, near: 0.5, far: 900.0, fov_scale: 1.0, roll: 0.0 };
        gpu.render(960, 540, &scene, &style);
        let (px, _) = gpu.render(960, 540, &scene, &style);
        image::save_buffer(out.join(format!("{id}-above.png")), &px, 960, 540, image::ExtendedColorType::Rgba8).unwrap();
        println!("{id}: {} solids", look.map.world.boxes.len());
    }
}
