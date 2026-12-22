//! A still of the Breach kits on Sun Terminal: smoke, a light wall, a recon dart and a site.
//!
//! cargo run --release -p afterglow-look --example kit -- <out.png>
use afterglow_game::Aabb;
use afterglow_look::{Figure, Look, View};
use apex_render::headless::Headless;
use glam::Vec3;

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "target/kit.png".into());
    let mut gpu = Headless::new().expect("no GPU adapter found");
    let look = Look::new(&mut gpu.renderer, &gpu.device, "terminal").unwrap();
    let (_, atmo) = Look::style();
    let hd = Look::style_hd();
    let v = View {
        eye: Vec3::new(52.0, -20.0, 1.62),
        yaw: 0.05,
        pitch: -0.04,
        time: 7.0,
        weapon: 0,
        sites: vec![Vec3::new(69.0, -19.0, 0.0), Vec3::new(69.0, 20.0, 0.0)],
        site_radius: 4.5,
        clouds: vec![(Vec3::new(64.0, -15.5, 1.4), 12.0)],
        walls: vec![(Aabb::new(Vec3::new(59.8, -26.0, 0.0), Vec3::new(60.2, -21.0, 3.2)), 0, 10.0)],
        darts: vec![(Vec3::new(70.0, -21.0, 0.05), 0)],
        figures: vec![Figure { team: 1, at: Vec3::new(70.0, -22.5, 0.0), yaw: 3.0, body: 2, clip: "Idle_Gun_Shoot", time: 0.1, hold: false, weapon: 1, lean: 0.0, ..Default::default() }],
        ..Default::default()
    };
    let scene = look.scene(&v, atmo);
    gpu.render(1280, 720, &scene, &hd);
    let (px, _) = gpu.render(1280, 720, &scene, &hd);
    image::save_buffer(&out, &px, 1280, 720, image::ExtendedColorType::Rgba8).unwrap();
}
