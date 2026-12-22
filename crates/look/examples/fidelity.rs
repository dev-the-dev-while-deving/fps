//! Side-by-side stills of the current look and a higher-fidelity one, for tuning the style.
//!
//! cargo run --release -p afterglow-look --example fidelity -- <out-dir> [map]
use afterglow_look::{Effect, Figure, Look, View};
use apex_render::headless::Headless;
use glam::Vec3;

fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "target/fidelity".into()));
    let map = std::env::args().nth(2).unwrap_or_else(|| "neon".into());
    std::fs::create_dir_all(&out).unwrap();
    let mut gpu = Headless::new().expect("no GPU adapter found");
    let look = Look::new(&mut gpu.renderer, &gpu.device, &map).unwrap();
    let (old, atmo) = Look::style();
    let hd = Look::style_hd();
    let eye = Vec3::new(20.0, -1.0, 1.62);
    let v = View {
        eye,
        yaw: 0.0,
        pitch: -0.01,
        time: 7.0,
        kick: 0.3,
        flash: true,
        figures: vec![
            Figure {
                team: 1,
                at: Vec3::new(30.0, 3.0, 0.0),
                yaw: 3.3,
                body: 3,
                clip: "Idle_Gun_Shoot",
                time: 0.1,
                hold: false,
                weapon: 0,
                lean: 0.0,
                ..Default::default()
            },
            Figure {
                team: 1,
                at: Vec3::new(27.0, -2.5, 0.0),
                yaw: 2.9,
                body: 0,
                clip: "Run",
                time: 0.5,
                hold: false,
                weapon: 1,
                lean: 0.0,
                ..Default::default()
            },
            Figure {
                team: 0,
                at: Vec3::new(24.0, 5.0, 0.0),
                yaw: 0.2,
                body: 1,
                clip: "Run_Shoot",
                time: 0.4,
                hold: false,
                weapon: 0,
                lean: 0.0,
                ..Default::default()
            },
        ],
        effects: vec![
            Effect::Tracer { from: Vec3::new(29.4, 2.9, 1.35), to: Vec3::new(20.5, -0.6, 1.2), team: 1, age: 0.03 },
            Effect::Flash { at: Vec3::new(29.4, 2.9, 1.35), age: 0.0 },
            Effect::Impact { at: Vec3::new(29.0, 2.0, 1.0), blood: false, age: 0.05 },
        ],
        ..Default::default()
    };
    let scene = look.scene(&v, atmo);
    let mut wet = hd.clone();
    wet.wet = 0.55;
    wet.ambient = 0.7;
    let mut sun = wet.clone();
    sun.sun_elevation_deg = 20.0;
    sun.ambient = 0.62;
    sun.fog_density = 0.006;
    let guns_only = std::env::var("GUNS_ONLY").is_ok();
    for (name, style) in [("old", &old), ("hd", &hd), ("wet", &wet), ("sun", &sun)] {
        if guns_only {
            continue;
        }
        gpu.render(1280, 720, &scene, style);
        let (px, _) = gpu.render(1280, 720, &scene, style);
        image::save_buffer(out.join(format!("{map}-{name}.png")), &px, 1280, 720, image::ExtendedColorType::Rgba8).unwrap();
        eprintln!("wrote {map}-{name}");
    }
    for w in 0..8 {
        // The gun in the player's own hands, at the hip and aimed.
        for (tag, aim) in [("hip", 0.0), ("aim", 1.0)] {
            let v = View { eye: Vec3::new(8.0, 0.0, 1.62), yaw: 0.05, time: 1.0, weapon: w, aim, arms: Some((w % 4, w % 2)), ..Default::default() };
            let scene = look.scene(&v, atmo);
            gpu.render(640, 360, &scene, &sun);
            let (px, _) = gpu.render(640, 360, &scene, &sun);
            image::save_buffer(out.join(format!("gun-{w}-{tag}.png")), &px, 640, 360, image::ExtendedColorType::Rgba8).unwrap();
        }
    }
}
