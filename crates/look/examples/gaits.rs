//! Frames of the blended running, side on, for checking the feet and the turns.
//!
//! cargo run --release -p afterglow-look --example gaits -- <out-dir> [frames]
use afterglow_game::Player;
use afterglow_look::gait::Gait;
use afterglow_look::{Figure, Look, View};
use apex_render::headless::Headless;
use apex_render::Camera;
use glam::Vec3;

fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "target/gaits".into()));
    let frames: usize = std::env::args().nth(2).and_then(|n| n.parse().ok()).unwrap_or(1);
    std::fs::create_dir_all(&out).unwrap();
    let mut gpu = Headless::new().expect("no GPU adapter found");
    let look = Look::new(&mut gpu.renderer, &gpu.device, "neon").unwrap();
    let (style, atmo) = Look::style();
    // Each runner faces +x (towards the camera's right) and goes its own way: ahead, a diagonal, sideways,
    // back, crouched, sprinting, sliding.
    let runs: [(Vec3, f32, bool); 7] = [
        (Vec3::new(5.0, 0.0, 0.0), 0.0, false),
        (Vec3::new(3.5, 3.5, 0.0), 0.0, false),
        (Vec3::new(0.0, -5.0, 0.0), 0.0, false),
        (Vec3::new(-4.0, 0.0, 0.0), 0.3, false),
        (Vec3::new(2.0, 1.6, 0.0), 0.0, true),
        (Vec3::new(7.6, 0.0, 0.0), -0.2, false),
        (Vec3::new(10.0, 0.0, 0.0), 0.0, true),
    ];
    let dt = 1.0 / 30.0;
    let mut gaits = [Gait::default(); 7];
    let bodies: Vec<Player> = runs
        .iter()
        .map(|&(v, pitch, low)| {
            let mut p = Player::new(Vec3::ZERO, 0.0);
            p.on_ground = true;
            p.vel = v;
            p.pitch = pitch;
            if low {
                p.height = 1.2;
            }
            p
        })
        .collect();
    for _ in 0..45 {
        for (g, b) in gaits.iter_mut().zip(&bodies) {
            g.step(b, dt);
        }
    }
    for f in 0..frames {
        let figures = gaits
            .iter()
            .zip(&bodies)
            .enumerate()
            .map(|(k, (g, b))| {
                let base = Figure {
                    team: k % 2,
                    at: Vec3::new(20.0 + k as f32 * 1.6, 0.0, 0.0),
                    yaw: 0.0,
                    body: k % 4,
                    weapon: [0, 3, 1, 5, 0, 1, 0][k],
                    ..Default::default()
                };
                g.pose(base, "Idle_Gun_Pointing", f as f32 * dt, b.pitch)
            })
            .collect();
        let v = View { eye: Vec3::ZERO, time: 2.0, figures, no_gun: true, ..Default::default() };
        let mut scene = look.scene(&v, atmo);
        scene.camera = Camera { eye: Vec3::new(24.8, -9.5, 1.3), target: Vec3::new(24.8, 0.0, 0.9), near: 0.1, far: 700.0, fov_scale: 0.62, roll: 0.0 };
        gpu.render(1280, 560, &scene, &style);
        let (px, _) = gpu.render(1280, 560, &scene, &style);
        image::save_buffer(out.join(format!("gait-{f:03}.png")), &px, 1280, 560, image::ExtendedColorType::Rgba8).unwrap();
        for (g, b) in gaits.iter_mut().zip(&bodies) {
            g.step(b, dt);
        }
    }
}
