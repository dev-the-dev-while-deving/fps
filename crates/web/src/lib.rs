//! Afterglow in the browser: the game drawing into a canvas with apex-render (WebGPU, or WebGL2 where the
//! browser has no WebGPU). The page sends input each frame; the match runs at a fixed 60 steps a second. Until
//! the match server exists, every other fighter is a bot.

#![cfg_attr(not(target_arch = "wasm32"), allow(unused))]

use afterglow_game::combat::{Arena, Controls, Event, Match, MAG, RELOAD_TIME, SCORE_TO_WIN};
use afterglow_game::Input;
use afterglow_look::{map, Effect, Figure, Look, View, FLASH_LIFE, IMPACT_LIFE, TRACER_LIFE};
use apex_render::StyleDials;
#[cfg(target_arch = "wasm32")]
use apex_render::Renderer;
use glam::Vec3;
use wasm_bindgen::prelude::*;

/// Fixed simulation step, s (the match server will run at the same rate).
const TICK: f32 = 1.0 / 60.0;

/// The game, bound to a canvas.
#[wasm_bindgen]
pub struct Game {
    #[cfg(target_arch = "wasm32")]
    gpu: Gpu,
    look: Look,
    style: StyleDials,
    atmo: apex_render::Atmosphere,
    game: Match,
    input: Input,
    fire: bool,
    reload: bool,
    effects: Vec<Effect>,
    /// Seconds since the player's last shot landed, killed, and since they were hurt.
    since_hit: f32,
    since_kill: f32,
    hit_head: bool,
    since_hurt: f32,
    /// The kill feed since the page last read it: "killer|victim|killer team|victim team|head" lines.
    feed: Vec<String>,
    /// Unspent simulation time, s.
    carry: f32,
    time: f32,
    stride: f32,
    backend: String,
}

#[cfg(target_arch = "wasm32")]
struct Gpu {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
}

#[wasm_bindgen]
impl Game {
    /// Set up WebGPU (or WebGL2) on `canvas` and load the map and models.
    #[cfg(target_arch = "wasm32")]
    pub async fn create(canvas: web_sys::HtmlCanvasElement) -> Result<Game, JsError> {
        console_error_panic_hook::set_once();
        let (width, height) = (canvas.width().max(1), canvas.height().max(1));
        let instance = wgpu::util::new_instance_with_webgpu_detection(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::BROWSER_WEBGPU | wgpu::Backends::GL,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        })
        .await;
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
            .map_err(|e| JsError::new(&format!("canvas: {e}")))?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(|e| JsError::new(&format!("no graphics adapter: {e}")))?;
        let backend = match adapter.get_info().backend {
            wgpu::Backend::BrowserWebGpu => "WebGPU",
            _ => "WebGL2",
        }
        .to_string();
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("afterglow"),
                required_limits: wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
                ..Default::default()
            })
            .await
            .map_err(|e| JsError::new(&format!("graphics device: {e}")))?;
        let caps = surface.get_capabilities(&adapter);
        // A plain (non-sRGB) format; the renderer converts when the target is sRGB.
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .ok_or_else(|| JsError::new("canvas surface has no supported texture formats"))?;
        let alpha_mode = caps
            .alpha_modes
            .first()
            .copied()
            .ok_or_else(|| JsError::new("canvas surface has no supported alpha modes"))?;
        let scene_format = if Renderer::hdr_supported(&adapter) {
            apex_render::renderer::HDR_FORMAT
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: Default::default(),
            width,
            height,
            desired_maximum_frame_latency: 2,
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode,
            view_formats: vec![],
        };
        surface.configure(&device, &config);
        let mut renderer = Renderer::with_scene_format(&device, format, scene_format);
        let look = Look::new(&mut renderer, &device).map_err(|e| JsError::new(&e))?;
        let gpu = Gpu { surface, config, device, queue, renderer };
        Ok(Self::with_look(gpu, look, backend))
    }

    /// "WebGPU" or "WebGL2".
    pub fn backend(&self) -> String {
        self.backend.clone()
    }

    /// This frame's controls: movement keys as -1..1 axes, the buttons held, and how far the mouse turned the
    /// view since the last frame (radians, right and up positive).
    #[allow(clippy::too_many_arguments)]
    pub fn set_input(
        &mut self,
        forward: f32,
        right: f32,
        jump: bool,
        sprint: bool,
        crouch: bool,
        turn_right: f32,
        turn_up: f32,
        fire: bool,
        reload: bool,
    ) {
        self.fire = fire;
        self.reload = reload;
        self.input.forward = forward.clamp(-1.0, 1.0);
        self.input.right = right.clamp(-1.0, 1.0);
        self.input.jump = jump;
        self.input.sprint = sprint;
        self.input.crouch = crouch;
        self.input.yaw -= turn_right;
        self.input.pitch = (self.input.pitch + turn_up).clamp(-1.5, 1.5);
    }

    /// The numbers for the page's HUD: [health, ammo, magazine, reload progress 0..1 (0 = not reloading),
    /// our score, their score, score to win, kills, deaths, s since our shot last hit (and 1 if it was a head),
    /// s since we last killed, s since we were hurt, s until we respawn (0 when alive), winner (0, 1, or -1 while
    /// playing), s until the next match, horizontal speed].
    pub fn hud(&self) -> Vec<f32> {
        let me = &self.game.fighters[0];
        let reload = if me.gun.reloading > 0.0 { 1.0 - me.gun.reloading / RELOAD_TIME } else { 0.0 };
        vec![
            me.health,
            me.gun.ammo as f32,
            MAG as f32,
            reload,
            self.game.score[0] as f32,
            self.game.score[1] as f32,
            SCORE_TO_WIN as f32,
            me.kills as f32,
            me.deaths as f32,
            self.since_hit,
            if self.hit_head { 1.0 } else { 0.0 },
            self.since_kill,
            self.since_hurt,
            if me.alive { 0.0 } else { me.respawn_in.max(0.0) },
            self.game.winner.map_or(-1.0, |w| w as f32),
            self.game.over_in.unwrap_or(0.0),
            me.body.speed(),
        ]
    }

    /// The kill feed since the last call, one "killer|victim|killer team|victim team|head (0/1)" line each.
    pub fn take_feed(&mut self) -> String {
        let s = self.feed.join("\n");
        self.feed.clear();
        s
    }

    /// Where the player is: [x, y, z, speed m/s].
    pub fn status(&self) -> Vec<f32> {
        let b = &self.game.fighters[0].body;
        vec![b.pos.x, b.pos.y, b.pos.z, b.speed()]
    }

    /// The scoreboard: one "name|team|kills|deaths|alive" line per fighter.
    pub fn scoreboard(&self) -> String {
        self.game
            .fighters
            .iter()
            .map(|f| format!("{}|{}|{}|{}|{}", f.name, f.team, f.kills, f.deaths, f.alive as u8))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Advance by `dt` seconds and draw a `width` x `height` frame.
    #[cfg(target_arch = "wasm32")]
    pub fn frame(&mut self, width: u32, height: u32, dt: f32) {
        let (width, height) = (width.max(1), height.max(1));
        self.advance(dt);
        let scene = self.look.scene(&self.view(), self.atmo);
        let g = &mut self.gpu;
        if width != g.config.width || height != g.config.height {
            g.config.width = width;
            g.config.height = height;
            g.surface.configure(&g.device, &g.config);
        }
        g.renderer.set_frame_dt(dt.clamp(1e-3, 0.1));
        let texture = match g.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                g.surface.configure(&g.device, &g.config);
                return;
            }
            _ => return,
        };
        let view = texture.texture.create_view(&Default::default());
        g.renderer.render(&g.device, &g.queue, &view, width, height, &scene, &self.style);
        g.queue.present(texture);
    }
}

impl Game {
    #[cfg(target_arch = "wasm32")]
    fn with_look(gpu: Gpu, look: Look, backend: String) -> Game {
        let seed = (js_sys_now() as u64) ^ 0x5EED;
        Self::new(gpu, look, backend, seed)
    }

    #[cfg(target_arch = "wasm32")]
    fn new(gpu: Gpu, look: Look, backend: String, seed: u64) -> Game {
        let (style, atmo) = Look::style();
        let arena = Arena {
            min: Vec3::new(4.0, -map::HALF_WIDTH + 1.0, 0.0),
            max: Vec3::new(map::LENGTH - 4.0, map::HALF_WIDTH - 1.0, 0.0),
        };
        let game = Match::new(look.map.world.clone(), look.map.spawns.clone(), arena, seed);
        let me = &game.fighters[0].body;
        let input = Input { yaw: me.yaw, pitch: 0.0, ..Default::default() };
        Game {
            #[cfg(target_arch = "wasm32")]
            gpu,
            look,
            style,
            atmo,
            game,
            input,
            fire: false,
            reload: false,
            effects: vec![],
            since_hit: 10.0,
            since_kill: 10.0,
            hit_head: false,
            since_hurt: 10.0,
            feed: vec![],
            carry: 0.0,
            time: 0.0,
            stride: 0.0,
            backend,
        }
    }

    /// Run the fixed-rate match for `dt` seconds of real time.
    pub fn advance(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 0.25);
        self.time += dt;
        self.carry += dt;
        for e in &mut self.effects {
            match e {
                Effect::Tracer { age, .. } | Effect::Impact { age, .. } | Effect::Flash { age, .. } => *age += dt,
            }
        }
        self.effects.retain(|e| match *e {
            Effect::Tracer { age, .. } => age < TRACER_LIFE,
            Effect::Impact { age, .. } => age < IMPACT_LIFE,
            Effect::Flash { age, .. } => age < FLASH_LIFE,
        });
        self.since_hit += dt;
        self.since_kill += dt;
        self.since_hurt += dt;
        while self.carry >= TICK {
            self.carry -= TICK;
            let controls = Controls { input: self.input, fire: self.fire, reload: self.reload };
            self.game.step(&controls, TICK);
            self.react();
            let me = &self.game.fighters[0];
            if me.alive && me.body.on_ground {
                self.stride += me.body.speed() * TICK;
            }
        }
    }

    /// Turn this step's events into effects, recoil and the HUD's flashes.
    fn react(&mut self) {
        let events = std::mem::take(&mut self.game.events);
        for e in &events {
            match *e {
                Event::Shot { by, from, to, hit } => {
                    let team = self.game.fighters[by].team;
                    if by == 0 {
                        // Recoil: the view climbs and wanders a little with each shot.
                        let r = (self.game.time * 91.7).sin();
                        self.input.pitch = (self.input.pitch + 0.012).min(1.5);
                        self.input.yaw += 0.004 * r;
                        // The tracer leaves the held gun, below and right of the eye.
                        let b = &self.game.fighters[0].body;
                        let fwd = b.look_dir();
                        let right = fwd.cross(Vec3::Z).normalize_or_zero();
                        let muzzle = from + fwd * 0.7 + right * 0.15 - Vec3::Z * 0.15;
                        self.effects.push(Effect::Tracer { from: muzzle, to, team, age: 0.0 });
                    } else {
                        let f = &self.game.fighters[by];
                        let fwd = f.body.look_dir();
                        let right = fwd.cross(Vec3::Z).normalize_or_zero();
                        let muzzle = f.body.pos + Vec3::Z * (f.body.height * 0.72) + fwd * 0.75 + right * 0.12;
                        self.effects.push(Effect::Flash { at: muzzle, age: 0.0 });
                        self.effects.push(Effect::Tracer { from: muzzle, to, team, age: 0.0 });
                    }
                    self.effects.push(Effect::Impact { at: to, blood: hit.is_some(), age: 0.0 });
                }
                Event::Hit { by, victim, head, .. } => {
                    if by == 0 {
                        self.since_hit = 0.0;
                        self.hit_head = head;
                    }
                    if victim == 0 {
                        self.since_hurt = 0.0;
                    }
                }
                Event::Kill { by, victim, head } => {
                    if by == 0 {
                        self.since_kill = 0.0;
                    }
                    let (k, v) = (&self.game.fighters[by], &self.game.fighters[victim]);
                    self.feed.push(format!("{}|{}|{}|{}|{}", k.name, v.name, k.team, v.team, head as u8));
                }
                Event::Spawn { who: 0 } => {
                    let b = &self.game.fighters[0].body;
                    self.input.yaw = b.yaw;
                    self.input.pitch = 0.0;
                }
                _ => {}
            }
        }
        self.game.events = events;
    }

    /// What the camera sees this frame.
    pub fn view(&self) -> View {
        let me = &self.game.fighters[0];
        let p = &me.body;
        // Dead: the camera lifts up and back to look down on where we fell.
        let (eye, pitch) = if me.alive {
            (p.eye(), p.pitch)
        } else {
            let k = (me.dead_for / 1.2).min(1.0);
            let k = k * k * (3.0 - 2.0 * k);
            let back = Vec3::new(p.yaw.cos(), p.yaw.sin(), 0.0) * (3.5 * k);
            let lift = Vec3::Z * (p.eye().z + 2.5 * k);
            let eye = Vec3::new(p.pos.x, p.pos.y, 0.0) - back + lift;
            let wall = self.game.world.raycast(p.eye(), (eye - p.eye()).normalize_or_zero(), (eye - p.eye()).length());
            let eye = match wall {
                Some(t) => p.eye() + (eye - p.eye()).normalize_or_zero() * (t - 0.3).max(0.0),
                None => eye,
            };
            (eye, p.pitch * (1.0 - k) - 0.55 * k)
        };
        let figures = self
            .game
            .fighters
            .iter()
            .skip(1)
            .map(|f| {
                let (clip, time, hold) = if !f.alive {
                    ("Death", f.dead_for, true)
                } else {
                    let v = f.body.vel.truncate();
                    let fwd = Vec3::new(f.body.yaw.cos(), f.body.yaw.sin(), 0.0).truncate();
                    let along = v.dot(fwd);
                    let across = v.perp_dot(fwd);
                    let firing = f.since_shot < 0.25;
                    let clip = if v.length() < 0.6 {
                        if firing { "Idle_Gun_Shoot" } else { "Idle_Gun_Pointing" }
                    } else if along.abs() >= across.abs() {
                        if along > 0.0 {
                            if firing { "Run_Shoot" } else { "Run" }
                        } else {
                            "Run_Back"
                        }
                    } else if across > 0.0 {
                        "Run_Right"
                    } else {
                        "Run_Left"
                    };
                    (clip, self.time, false)
                };
                Figure { team: f.team, at: f.body.pos, yaw: f.body.yaw, clip, time, hold }
            })
            .collect();
        let g = &me.gun;
        View {
            eye,
            yaw: p.yaw,
            pitch,
            time: self.time,
            stride: self.stride,
            pace: if p.on_ground && me.alive { (p.speed() / afterglow_game::SPRINT_SPEED).min(1.0) } else { 0.0 },
            figures,
            effects: self.effects.clone(),
            kick: (1.0 - me.since_shot / 0.12).max(0.0),
            flash: me.since_shot < 0.04,
            reload: if g.reloading > 0.0 { 1.0 - g.reloading / RELOAD_TIME } else { 0.0 },
            no_gun: !me.alive,
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn js_sys_now() -> f64 {
    now_ms()
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = Date, js_name = now)]
    fn now_ms() -> f64;
}

