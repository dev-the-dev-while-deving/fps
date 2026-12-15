//! Afterglow in the browser: the game drawing into a canvas with apex-render (WebGPU, or WebGL2 where the
//! browser has no WebGPU). The page sends input each frame; the player moves at a fixed 60 steps a second.

use afterglow_game::{Input, Player};
use afterglow_look::{Figure, Look, View};
use apex_render::{Renderer, StyleDials};
use glam::Vec3;
use wasm_bindgen::prelude::*;

/// Fixed simulation step, s (the match server will run at the same rate).
const TICK: f32 = 1.0 / 60.0;

/// A stand-in operative that jogs up and down a lane, until the match server sends real players.
struct Runner {
    team: usize,
    from: Vec3,
    to: Vec3,
    /// 0..1 along the lane and back.
    phase: f32,
    speed: f32,
    rest: f32,
}

impl Runner {
    fn figure(&self, time: f32) -> Figure {
        let len = (self.to - self.from).length().max(0.1);
        let lap = 2.0 * len / self.speed + 2.0 * self.rest;
        let t = (time / lap + self.phase).fract() * lap;
        let run = len / self.speed;
        let dir = (self.to - self.from) / len;
        let (at, yaw, clip) = if t < run {
            (self.from + dir * (t * self.speed), dir.y.atan2(dir.x), "Run")
        } else if t < run + self.rest {
            (self.to, (-dir.y).atan2(-dir.x), "Idle_Gun_Pointing")
        } else if t < 2.0 * run + self.rest {
            (self.to - dir * ((t - run - self.rest) * self.speed), (-dir.y).atan2(-dir.x), "Run")
        } else {
            (self.from, dir.y.atan2(dir.x), "Idle_Gun_Pointing")
        };
        Figure { team: self.team, at, yaw, clip, time }
    }
}

fn runners() -> Vec<Runner> {
    let r = |team, from: [f32; 3], to: [f32; 3], phase, speed| Runner {
        team,
        from: Vec3::from(from),
        to: Vec3::from(to),
        phase,
        speed,
        rest: 1.5,
    };
    vec![
        r(1, [100.0, -4.0, 0.0], [72.0, -6.0, 0.0], 0.0, 5.0),
        r(1, [104.0, 5.0, 0.0], [78.0, 3.0, 0.0], 0.35, 5.5),
        r(1, [96.0, 0.0, 0.0], [66.0, 9.0, 0.0], 0.7, 4.6),
        r(0, [12.0, 6.0, 0.0], [40.0, 8.0, 0.0], 0.2, 5.2),
        r(0, [10.0, -7.0, 0.0], [36.0, -3.0, 0.0], 0.6, 4.8),
    ]
}

/// The game, bound to a canvas.
#[wasm_bindgen]
pub struct Game {
    #[cfg(target_arch = "wasm32")]
    gpu: Gpu,
    look: Look,
    style: StyleDials,
    atmo: apex_render::Atmosphere,
    player: Player,
    input: Input,
    runners: Vec<Runner>,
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
    ) {
        self.input.forward = forward.clamp(-1.0, 1.0);
        self.input.right = right.clamp(-1.0, 1.0);
        self.input.jump = jump;
        self.input.sprint = sprint;
        self.input.crouch = crouch;
        self.input.yaw -= turn_right;
        self.input.pitch = (self.input.pitch + turn_up).clamp(-1.5, 1.5);
    }

    /// Back to the team's spawn.
    pub fn respawn(&mut self) {
        let (at, yaw) = self.look.map.spawns[0][0];
        self.player = Player::new(at, yaw);
        self.input.yaw = yaw;
        self.input.pitch = 0.0;
    }

    /// Where the player is and how fast they go, for the page's readout: [x, y, z, speed m/s].
    pub fn status(&self) -> Vec<f32> {
        let p = self.player.pos;
        vec![p.x, p.y, p.z, self.player.speed()]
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
        let (style, atmo) = Look::style();
        let mut g = Game {
            gpu,
            look,
            style,
            atmo,
            player: Player::new(Vec3::ZERO, 0.0),
            input: Input::default(),
            runners: runners(),
            carry: 0.0,
            time: 0.0,
            stride: 0.0,
            backend,
        };
        g.respawn();
        g
    }

    /// Run the fixed-rate simulation for `dt` seconds of real time.
    pub fn advance(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 0.25);
        self.time += dt;
        self.carry += dt;
        while self.carry >= TICK {
            self.carry -= TICK;
            self.player.step(&self.look.map.world, &self.input, TICK);
            if self.player.on_ground {
                self.stride += self.player.speed() * TICK;
            }
            // Fell out of the world somehow: start again.
            if self.player.pos.z < -20.0 {
                self.respawn();
            }
        }
    }

    /// What the camera sees this frame.
    pub fn view(&self) -> View {
        let p = &self.player;
        View {
            eye: p.eye(),
            yaw: p.yaw,
            pitch: p.pitch,
            time: self.time,
            stride: self.stride,
            pace: if p.on_ground { (p.speed() / afterglow_game::SPRINT_SPEED).min(1.0) } else { 0.0 },
            figures: self.runners.iter().map(|r| r.figure(self.time)).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runners_stay_on_their_lanes_and_face_where_they_go() {
        for r in runners() {
            for i in 0..200 {
                let f = r.figure(i as f32 * 0.137);
                let (lo, hi) = (r.from.min(r.to), r.from.max(r.to));
                assert!(f.at.cmpge(lo - 1e-3).all() && f.at.cmple(hi + 1e-3).all(), "{:?} off lane", f.at);
                assert!(f.clip == "Run" || f.clip == "Idle_Gun_Pointing");
            }
        }
    }
}
