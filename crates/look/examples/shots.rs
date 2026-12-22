//! Stills of Neon Avenue in first person, with players from both teams, for checking the look.
//!
//! cargo run --release -p afterglow-look --example shots -- <out-dir>
//!
//! Needs a GPU, or a software Vulkan driver such as lavapipe (`apt install mesa-vulkan-drivers`).

use afterglow_look::{Figure, Look, View};
use apex_render::headless::Headless;
use apex_render::Camera;
use glam::Vec3;

fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "target/shots".into()));
    std::fs::create_dir_all(&out).unwrap();
    let mut gpu = Headless::new().expect("no GPU adapter found");
    let look = Look::new(&mut gpu.renderer, &gpu.device, "neon").unwrap();
    let (style, atmo) = Look::style();

    let sides = std::env::var("SIDES").is_ok();
    // Only the characters.
    let chars = std::env::var("CHARS").is_ok() || std::env::var("RUN").is_ok() || std::env::var("HERO").is_ok();
    let enemies = vec![
        Figure { team: 1, at: Vec3::new(30.0, -2.0, 0.0), yaw: 3.0, body: 1, clip: "Run", time: 0.2, hold: false, weapon: 0, lean: 0.0, ..Default::default() },
        Figure {
            team: 1,
            at: Vec3::new(38.0, 4.0, 0.0),
            yaw: 3.4,
            body: 2,
            clip: "Run_Shoot",
            time: 0.5,
            hold: false,
            weapon: 0,
            lean: 0.0,
            ..Default::default()
        },
        Figure {
            team: 1,
            at: Vec3::new(44.5, 0.5, 0.0),
            yaw: 3.14,
            body: 3,
            clip: "Idle_Gun_Pointing",
            time: 0.0,
            hold: false,
            weapon: 0,
            lean: 0.0,
            ..Default::default()
        },
        Figure {
            team: 0,
            at: Vec3::new(14.0, 3.0, 0.0),
            yaw: 0.1,
            body: 0,
            clip: "Idle_Gun_Shoot",
            time: 0.1,
            hold: false,
            weapon: 0,
            lean: 0.0,
            ..Default::default()
        },
        Figure { team: 0, at: Vec3::new(15.0, -5.0, 0.0), yaw: -0.2, body: 1, clip: "Run", time: 0.6, hold: false, weapon: 0, lean: 0.0, ..Default::default() },
    ];
    let mut shots: Vec<(&str, View)> = vec![
        (
            "first-person",
            View {
                eye: Vec3::new(6.0, -0.5, 1.62),
                yaw: 0.02,
                pitch: -0.02,
                time: 3.0,
                stride: 0.0,
                pace: 0.0,
                figures: enemies.clone(),
                ..Default::default()
            },
        ),
        (
            "first-person-bus",
            View {
                eye: Vec3::new(48.0, 3.0, 1.62),
                yaw: -0.15,
                pitch: -0.03,
                time: 5.0,
                stride: 0.5,
                pace: 0.6,
                figures: enemies.clone(),
                ..Default::default()
            },
        ),
    ];
    // Each gun, held in first person and carried by someone a few metres ahead.
    for (w, name) in ["gun-rifle", "gun-smg", "gun-scattergun", "gun-sniper", "gun-sidearm", "gun-breach", "gun-dmr", "gun-cannon"].into_iter().enumerate() {
        let figure = Figure {
            team: 1,
            at: Vec3::new(12.0, 1.2, 0.0),
            yaw: 2.6,
            body: 2,
            clip: "Idle_Gun_Pointing",
            time: 0.3,
            hold: false,
            weapon: w,
            lean: 0.0,
            ..Default::default()
        };
        shots.push((name, View { eye: Vec3::new(8.0, 0.0, 1.62), yaw: 0.05, time: 1.0, figures: vec![figure], weapon: w, ..Default::default() }));
    }
    // A firefight: our rifle firing down the street, an enemy firing back, another going down.
    if !sides && !chars {
        use afterglow_look::Effect;
        let eye = Vec3::new(20.0, -1.0, 1.62);
        let v = View {
            eye,
            yaw: 0.0,
            pitch: -0.01,
            time: 7.0,
            kick: 0.8,
            flash: true,
            figures: vec![
                Figure {
                    team: 1,
                    at: Vec3::new(36.0, 3.0, 0.0),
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
                    at: Vec3::new(31.0, -2.5, 0.0),
                    yaw: 2.9,
                    body: 0,
                    clip: "Death",
                    time: 0.5,
                    hold: true,
                    weapon: 0,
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
                Effect::Tracer { from: eye + Vec3::new(0.6, -0.15, -0.2), to: Vec3::new(31.0, -2.4, 1.4), team: 0, age: 0.02 },
                Effect::Tracer { from: Vec3::new(35.4, 2.9, 1.35), to: Vec3::new(20.5, -0.6, 1.2), team: 1, age: 0.03 },
                Effect::Flash { at: Vec3::new(35.4, 2.9, 1.35), age: 0.0 },
                Effect::Impact { at: Vec3::new(31.0, -2.4, 1.4), blood: true, age: 0.03 },
                Effect::Impact { at: Vec3::new(29.0, 2.0, 1.0), blood: false, age: 0.05 },
            ],
            ..Default::default()
        };
        let scene = look.scene(&v, atmo);
        gpu.render(1280, 720, &scene, &style);
        let (px, _) = gpu.render(1280, 720, &scene, &style);
        image::save_buffer(out.join("firefight.png"), &px, 1280, 720, image::ExtendedColorType::Rgba8).unwrap();
        eprintln!("wrote firefight");
    }

    let shots: Vec<_> = if chars {
        vec![]
    } else if sides {
        shots.into_iter().filter(|(_, v)| v.weapon >= 5).collect()
    } else {
        shots
    };
    // The same shots by day too, where shapes are easier to check.
    let (day_style, day_atmo) = Look::style_at(12.0);
    // AIM=1: first person aiming down each optic's sights, and the same guns at the hip.
    if std::env::var("AIM").is_ok() {
        for (w, optic) in [(0usize, 1u8), (1, 2), (5, 2), (4, 0), (2, 0)] {
            for aim in [0.0f32, 1.0] {
                let v = View {
                    eye: Vec3::new(10.0, 0.0, 1.62),
                    yaw: 0.0,
                    pitch: 0.0,
                    time: 1.0,
                    weapon: w,
                    optic,
                    aim,
                    fov: 1.0,
                    zoom: 1.0 + 0.3 * aim,
                    ..Default::default()
                };
                let scene = look.scene(&v, day_atmo);
                gpu.render(960, 540, &scene, &day_style);
                let (px, _) = gpu.render(960, 540, &scene, &day_style);
                image::save_buffer(out.join(format!("aim-{w}-{}.png", aim as u8)), &px, 960, 540, image::ExtendedColorType::Rgba8).unwrap();
            }
        }
        return;
    }
    // RAGDOLL=n: n frames of two fighters shot down (one in the head) falling as ragdolls, with props and cases.
    if let Some(n) = std::env::var("RAGDOLL").ok().and_then(|n| n.parse::<usize>().ok()) {
        use afterglow_look::physics::{Physics, CHEST, HEAD};
        let mut phys = Physics::new(&look.map.world.boxes);
        let standing = [
            Figure {
                team: 1,
                at: Vec3::new(21.0, -0.8, 0.0),
                yaw: 3.14,
                body: 0,
                clip: "Jog_Fwd_Loop",
                time: 0.3,
                hold: false,
                weapon: 0,
                lean: 0.0,
                ..Default::default()
            },
            Figure {
                team: 1,
                at: Vec3::new(22.0, 1.2, 0.0),
                yaw: 3.14 - 0.6,
                body: 2,
                clip: "Idle_Gun_Pointing",
                time: 0.4,
                hold: false,
                weapon: 3,
                lean: 0.0,
                ..Default::default()
            },
        ];
        for (i, f) in standing.iter().enumerate() {
            let parts = look.ragdoll_start(f).expect("ragdoll parts");
            let (hit, at) = if i == 0 { (CHEST, (parts[CHEST].a + parts[CHEST].b) * 0.5) } else { (HEAD, parts[HEAD].b) };
            phys.ragdoll(i, &parts, Vec3::new(-2.5 * (1 - i) as f32, 0.0, 0.0), hit, at, Vec3::new(60.0, 0.0, 10.0));
        }
        for k in 0..12 {
            phys.shell(Vec3::new(16.0, 0.2, 1.4), Vec3::Y, Vec3::ZERO, k % 2 == 0);
        }
        phys.shot(Vec3::new(16.0, 0.0, 1.5), Vec3::new(28.0, 3.0, 2.0), true, 30.0);
        for f in 0..n {
            if f > 0 {
                for _ in 0..2 {
                    phys.step(1.0 / 50.0);
                }
            }
            let ragdolls = standing.iter().enumerate().map(|(i, s)| (*s, phys.ragdoll_moves(i).unwrap())).collect();
            let v = View { eye: Vec3::ZERO, time: 2.0, ragdolls, loose: phys.boxes(), no_gun: true, ..Default::default() };
            let mut scene = look.scene(&v, day_atmo);
            scene.camera = Camera { eye: Vec3::new(16.0, -3.5, 1.7), target: Vec3::new(22.0, 0.3, 0.6), near: 0.1, far: 700.0, fov_scale: 0.8, roll: 0.0 };
            gpu.render(960, 540, &scene, &day_style);
            let (px, _) = gpu.render(960, 540, &scene, &day_style);
            image::save_buffer(out.join(format!("ragdoll-{f:03}.png")), &px, 960, 540, image::ExtendedColorType::Rgba8).unwrap();
        }
        return;
    }
    for (name, v) in &shots {
        for (tag, style, atmo) in [("", &style, atmo), ("-day", &day_style, day_atmo)] {
            let scene = look.scene(v, atmo);
            gpu.render(1280, 720, &scene, style);
            let (px, _) = gpu.render(1280, 720, &scene, style);
            image::save_buffer(out.join(format!("{name}{tag}.png")), &px, 1280, 720, image::ExtendedColorType::Rgba8).unwrap();
            eprintln!("wrote {name}{tag}");
        }
    }

    // Each held gun seen from its left side, to check which way it points (barrel should be to the right).
    for w in 0..if chars { 0 } else { afterglow_look::GUNS.len() } {
        let v = View { eye: Vec3::new(10.0, 0.0, 1.62), weapon: w, figures: vec![], ..Default::default() };
        let mut scene = look.scene(&v, day_atmo);
        scene.camera = Camera { eye: Vec3::new(10.4, 1.4, 1.5), target: Vec3::new(10.4, -0.17, 1.42), near: 0.05, far: 700.0, fov_scale: 0.6, roll: 0.0 };
        gpu.render(640, 360, &scene, &day_style);
        let (px, _) = gpu.render(640, 360, &scene, &day_style);
        image::save_buffer(out.join(format!("gun-side-{w}.png")), &px, 640, 360, image::ExtendedColorType::Rgba8).unwrap();
    }

    if sides {
        return;
    }
    // HERO: one operative centre stage for the home screen, two squadmates behind, at dawn.
    if std::env::var("HERO").is_ok() {
        let figures = vec![
            Figure {
                team: 0,
                at: Vec3::new(20.0, 0.0, 0.0),
                yaw: 3.14 - 0.35,
                body: 0,
                clip: "Idle_Gun_Pointing",
                time: 0.4,
                hold: false,
                weapon: 0,
                lean: 0.0,
                ..Default::default()
            },
            Figure {
                team: 0,
                at: Vec3::new(22.6, -2.2, 0.0),
                yaw: 3.14 - 0.15,
                body: 3,
                clip: "Idle_Gun_Pointing",
                time: 1.1,
                hold: false,
                weapon: 3,
                lean: 0.0,
                ..Default::default()
            },
            Figure {
                team: 0,
                at: Vec3::new(23.0, 2.3, 0.0),
                yaw: 3.14 + 0.25,
                body: 2,
                clip: "Idle_Gun_Pointing",
                time: 0.7,
                hold: false,
                weapon: 1,
                lean: 0.0,
                ..Default::default()
            },
        ];
        // HERO_TEAMS=1: the side figures on the other team, to see both colours. HD=1: the game's high look.
        let mut figures = figures;
        if std::env::var("HERO_TEAMS").is_ok() {
            figures[1].team = 1;
            figures[2].team = 1;
        }
        let v = View { eye: Vec3::ZERO, time: 2.0, figures, no_gun: true, ..Default::default() };
        let (style, atmo) = if std::env::var("HD").is_ok() {
            let mut hd = Look::style_hd();
            hd.sun_elevation_deg = 20.0;
            hd.ambient = 0.62;
            hd.fog_density = 0.006;
            (hd, Look::style().1)
        } else {
            (day_style.clone(), day_atmo)
        };
        let mut scene = look.scene(&v, atmo);
        scene.camera = Camera { eye: Vec3::new(15.2, 0.6, 1.25), target: Vec3::new(20.0, 0.25, 1.05), near: 0.1, far: 700.0, fov_scale: 0.62, roll: 0.0 };
        gpu.render(1440, 900, &scene, &style);
        let (px, _) = gpu.render(1440, 900, &scene, &style);
        image::save_buffer(out.join("hero.png"), &px, 1440, 900, image::ExtendedColorType::Rgba8).unwrap();
        return;
    }
    // RUN: the run cycle side on, four moments each, for each clip named in RUN (comma separated).
    if let Ok(clips) = std::env::var("RUN") {
        // RUNFRAMES=n: n frames 1/25 s apart (all four in step), for a moving picture.
        if let Some(n) = std::env::var("RUNFRAMES").ok().and_then(|n| n.parse::<usize>().ok()) {
            for clip in clips.split(',') {
                let clip: &'static str = Box::leak(clip.to_string().into_boxed_str());
                for f in 0..n {
                    let figures = (0..4)
                        .map(|k| Figure {
                            team: k % 2,
                            at: Vec3::new(20.0 + k as f32 * 1.6, k as f32 * 0.9 - 1.35, 0.0),
                            yaw: 0.0,
                            body: k,
                            clip,
                            time: f as f32 * 0.04 + k as f32 * 0.11,
                            hold: false,
                            weapon: [0, 3, 1, 5][k],
                            lean: 0.0,
                            ..Default::default()
                        })
                        .collect();
                    let v = View { eye: Vec3::ZERO, time: 2.0, figures, no_gun: true, ..Default::default() };
                    let mut scene = look.scene(&v, day_atmo);
                    scene.camera =
                        Camera { eye: Vec3::new(28.5, -4.5, 1.6), target: Vec3::new(22.4, 0.0, 0.9), near: 0.1, far: 700.0, fov_scale: 0.62, roll: 0.0 };
                    gpu.render(960, 540, &scene, &day_style);
                    let (px, _) = gpu.render(960, 540, &scene, &day_style);
                    image::save_buffer(out.join(format!("frame-{clip}-{f:03}.png")), &px, 960, 540, image::ExtendedColorType::Rgba8).unwrap();
                }
            }
            return;
        }
        for clip in clips.split(',') {
            let clip: &'static str = Box::leak(clip.to_string().into_boxed_str());
            let figures = (0..4)
                .map(|k| Figure {
                    team: k % 2,
                    at: Vec3::new(20.0 + k as f32 * 1.5, 0.0, 0.0),
                    yaw: 0.0,
                    body: k,
                    clip,
                    time: std::env::var("RUNT").ok().and_then(|t| t.parse().ok()).unwrap_or(k as f32 * 0.17),
                    hold: false,
                    weapon: 0,
                    lean: 0.0,
                    ..Default::default()
                })
                .collect();
            let v = View { eye: Vec3::ZERO, time: 2.0, figures, no_gun: true, ..Default::default() };
            let mut scene = look.scene(&v, day_atmo);
            scene.camera = Camera { eye: Vec3::new(22.25, -7.5, 1.2), target: Vec3::new(22.25, 0.0, 0.95), near: 0.1, far: 700.0, fov_scale: 0.6, roll: 0.0 };
            gpu.render(1280, 720, &scene, &day_style);
            let (px, _) = gpu.render(1280, 720, &scene, &day_style);
            image::save_buffer(out.join(format!("run-{clip}.png")), &px, 1280, 720, image::ExtendedColorType::Rgba8).unwrap();
        }
        return;
    }
    // One operative told to face +x, seen from +x by day: its front should face the camera.
    if !chars {
        let v = View {
            eye: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            time: 0.0,
            stride: 0.0,
            pace: 0.0,
            figures: vec![Figure {
                team: 0,
                at: Vec3::new(20.0, 0.0, 0.0),
                yaw: 0.0,
                body: 2,
                clip: "Idle_Gun_Pointing",
                time: 0.3,
                hold: false,
                weapon: 0,
                lean: 0.0,
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut scene = look.scene(&v, day_atmo);
        scene.camera = Camera { eye: Vec3::new(23.5, 0.8, 1.6), target: Vec3::new(20.0, 0.0, 1.1), near: 0.1, far: 700.0, fov_scale: 0.4, roll: 0.0 };
        gpu.render(1280, 720, &scene, &day_style);
        let (px, _) = gpu.render(1280, 720, &scene, &day_style);
        image::save_buffer(out.join("facing.png"), &px, 1280, 720, image::ExtendedColorType::Rgba8).unwrap();
    }

    // The characters: each of the four in both team colours, holding different guns.
    let mut figures = vec![];
    for k in 0..8 {
        let (team, body) = (k / 4, k % 4);
        let y = (k as f32 - 3.5) * 1.05;
        let clip = if k % 2 == 0 { "Idle_Gun_Pointing" } else { "Idle_Gun_Shoot" };
        figures.push(Figure {
            team,
            at: Vec3::new(20.0, y, 0.0),
            yaw: 3.14 - 0.9,
            body,
            clip,
            time: 0.4,
            hold: false,
            weapon: k % 5,
            lean: 0.0,
            ..Default::default()
        });
    }
    let v = View { eye: Vec3::ZERO, time: 2.0, figures, no_gun: true, ..Default::default() };
    for (tag, a, st) in [("characters", atmo, &style), ("characters-day", day_atmo, &day_style)] {
        let mut scene = look.scene(&v, a);
        scene.camera = Camera { eye: Vec3::new(13.0, 0.0, 1.5), target: Vec3::new(20.0, 0.0, 1.0), near: 0.1, far: 700.0, fov_scale: 0.85, roll: 0.0 };
        gpu.render(1280, 720, &scene, st);
        let (px, _) = gpu.render(1280, 720, &scene, st);
        image::save_buffer(out.join(format!("{tag}.png")), &px, 1280, 720, image::ExtendedColorType::Rgba8).unwrap();
    }
    // Close up: both hands on the gun, from the front-left and the side, with a rifle, a sniper, an SMG and a pistol.
    for (tag, cam) in [("hands-front", Vec3::new(23.2, -1.8, 1.6)), ("hands-side", Vec3::new(20.0, -4.2, 1.4))] {
        let figures = [(0usize, 0usize), (1, 3), (2, 1), (3, 7)]
            .iter()
            .enumerate()
            .map(|(k, &(body, weapon))| Figure {
                team: k % 2,
                at: Vec3::new(20.0, k as f32 * 1.3 - 2.0, 0.0),
                yaw: 0.0,
                body,
                clip: "Idle_Gun_Pointing",
                time: 0.4,
                hold: false,
                weapon,
                lean: 0.0,
                ..Default::default()
            })
            .collect();
        let v = View { eye: Vec3::ZERO, time: 2.0, figures, no_gun: true, ..Default::default() };
        let mut scene = look.scene(&v, day_atmo);
        scene.camera = Camera { eye: cam, target: Vec3::new(20.3, 0.0, 1.2), near: 0.1, far: 700.0, fov_scale: 0.75, roll: 0.0 };
        gpu.render(1280, 720, &scene, &day_style);
        let (px, _) = gpu.render(1280, 720, &scene, &day_style);
        image::save_buffer(out.join(format!("{tag}.png")), &px, 1280, 720, image::ExtendedColorType::Rgba8).unwrap();
    }
    // Running, shooting and falling.
    let mut figures = vec![];
    for (k, clip) in ["Run", "Run_Shoot", "Run_Left", "Death"].into_iter().enumerate() {
        let y = (k as f32 - 1.5) * 1.6;
        figures.push(Figure {
            team: k % 2,
            at: Vec3::new(20.0, y, 0.0),
            yaw: 3.14 - 0.5,
            body: k,
            clip,
            time: 0.35 + 0.2 * k as f32,
            hold: clip == "Death",
            weapon: 0,
            lean: 0.0,
            ..Default::default()
        });
    }
    let v = View { eye: Vec3::ZERO, time: 2.0, figures, no_gun: true, ..Default::default() };
    let mut scene = look.scene(&v, day_atmo);
    scene.camera = Camera { eye: Vec3::new(13.0, 0.0, 1.5), target: Vec3::new(20.0, 0.0, 1.0), near: 0.1, far: 700.0, fov_scale: 0.85, roll: 0.0 };
    gpu.render(1280, 720, &scene, &day_style);
    let (px, _) = gpu.render(1280, 720, &scene, &day_style);
    image::save_buffer(out.join("moves.png"), &px, 1280, 720, image::ExtendedColorType::Rgba8).unwrap();
    eprintln!("wrote characters");
}
