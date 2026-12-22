//! Afterglow in the browser: the game drawing into a canvas with apex-render (WebGPU, or WebGL2 where the
//! browser has no WebGPU). The page sends input each frame; the match runs at a fixed 60 steps a second.
//!
//! A browser plays one of three parts. Alone, it runs the match with bots. As a room's host it runs the match
//! for everyone: friends' controls come in with [`Game::set_remote`] and the state goes out with
//! [`Game::snapshot`]. As a guest it runs nothing but its own movement, and takes on the host's snapshots with
//! [`Game::apply`]. The page carries the messages between browsers (WebRTC).

#![cfg_attr(not(target_arch = "wasm32"), allow(unused))]

use afterglow_game::combat::{is_pistol, recoil, ChargeAt, Controls, Event, Match, Mode, Phase, PRICES, WEAPONS};
use afterglow_game::net::Snapshot;
use afterglow_game::Input;
use afterglow_look::gait::Gait;
use afterglow_look::physics::{Physics, CHEST, HEAD};
use afterglow_look::{map, Effect, Figure, Look, View, BLAST_LIFE, FLASH_LIFE, IMPACT_LIFE, MARK_LIFE, SHELL_LIFE, STRIKE_RING, TRACER_LIFE};
#[cfg(target_arch = "wasm32")]
use apex_render::Renderer;
use apex_render::StyleDials;
use glam::Vec3;
use wasm_bindgen::prelude::*;

/// Fixed simulation step, s.
const TICK: f32 = 1.0 / 60.0;
/// The share of a gun's recoil pattern that moves the view itself (the shots go the rest of the way).
const VIEW_KICK: f32 = 0.4;
/// Most bullet marks kept at once.
const MARKS: usize = 80;
/// The sights on each gun: 0 iron sights, 1 red dot, 2 holographic ring, 3 a marksman's scope, 4 a sniper's.
pub const OPTICS: [u8; 8] = [1, 2, 0, 4, 0, 2, 3, 0];

/// How the camera and gun feel, smoothed frame to frame. None of it changes the match.
#[derive(Default)]
struct Feel {
    /// The eye's height, eased (crouching, stepping up), and the dip after a landing (m) and how fast it moves.
    eye_z: Option<f32>,
    dip: f32,
    dip_vel: f32,
    /// Fastest fall since leaving the ground, m/s.
    fall: f32,
    was_ground: bool,
    roll: f32,
    fov: f32,
    /// How far into aiming down the sights, 0 to 1.
    aim: f32,
    /// The gun trailing the view (yaw, pitch), and the view last frame.
    lag: (f32, f32),
    last_look: Option<(f32, f32)>,
    /// A kick of the camera alone (radians up) that settles, and shake (0 to 1, felt squared).
    punch: f32,
    shake: f32,
    /// View climb from recoil still to win back once the spray stops.
    owed: f32,
    /// Metres walked since the last footstep: ours, and everyone's.
    step: f32,
    steps: Vec<f32>,
    /// Who hurt us last.
    hurt_by: Option<usize>,
    hurt_at: Vec3,
    weapon: usize,
    reloading: bool,
    last_empty: f32,
    /// The sniper's sway applied so far (yaw, pitch), so each frame adds only the change.
    sway: (f32, f32),
}

/// Most events kept for the next snapshot (a host with nobody to send to still collects them).
const OUTBOX: usize = 256;

/// A friend's controls as the host last heard them, with presses kept until a step has used them.
#[derive(Clone, Copy, Default)]
struct Remote {
    latest: Controls,
    fired: bool,
    reload: bool,
    switch: u8,
    buy: u8,
    call: bool,
}

/// How long a damage number shows, seconds.
const NUMBER_LIFE: f32 = 0.9;

/// The game, bound to a canvas.
#[wasm_bindgen]
pub struct Game {
    #[cfg(target_arch = "wasm32")]
    gpu: Gpu,
    look: Look,
    style: StyleDials,
    atmo: apex_render::Atmosphere,
    game: Match,
    /// Our fighter.
    me: usize,
    /// Whether this browser runs the match (alone or hosting), or follows a host's.
    host: bool,
    map: String,
    remote: Vec<Remote>,
    outbox: Vec<Event>,
    input: Input,
    fire: bool,
    reload: bool,
    aim: bool,
    switch: u8,
    buy: u8,
    call: bool,
    /// Announcements since the page last read them (see [`Game::take_banners`]).
    banners: Vec<String>,
    /// Breach: the plant/defuse key is held; and when the planted charge last beeped.
    interact: bool,
    ability: u8,
    op: u8,
    beep: f32,
    effects: Vec<Effect>,
    /// Seconds since our last shot landed, since we last killed, and since we were hurt.
    since_hit: f32,
    since_kill: f32,
    hit_head: bool,
    since_hurt: f32,
    /// The kill feed since the page last read it: "killer|victim|killer side|victim side|head" lines.
    feed: Vec<String>,
    was_alive: bool,
    /// Our shots into the current spray, and when we last fired (for the view's share of the recoil).
    my_spray: f32,
    my_last_shot: f32,
    /// Unspent simulation time, s.
    carry: f32,
    time: f32,
    stride: f32,
    backend: String,
    phys: Physics,
    feel: Feel,
    /// Sounds since the page last read them (see [`Game::take_sounds`]).
    sounds: Vec<String>,
    /// How each fallen fighter stood when they fell, for their ragdoll.
    fallen: Vec<Option<Figure>>,
    /// How each player's body moves (blended locomotion), by fighter.
    gaits: Vec<Gait>,
    /// Damage numbers over whoever I hit: victim, where, how much, whether a headshot, seconds old.
    numbers: Vec<(usize, Vec3, f32, bool, f32)>,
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
        let surface = instance.create_surface(wgpu::SurfaceTarget::Canvas(canvas)).map_err(|e| JsError::new(&format!("canvas: {e}")))?;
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
        let alpha_mode = caps.alpha_modes.first().copied().ok_or_else(|| JsError::new("canvas surface has no supported alpha modes"))?;
        let scene_format = if Renderer::hdr_supported(&adapter) { apex_render::renderer::HDR_FORMAT } else { wgpu::TextureFormat::Rgba8Unorm };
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
        let look = Look::new(&mut renderer, &device, "neon").map_err(|e| JsError::new(&e))?;
        let gpu = Gpu { surface, config, device, queue, renderer };
        Ok(Self::with_look(gpu, look, backend))
    }

    /// Graphics quality: 0 Performance (the half-resolution pixel look, light tracing off), 1 Balanced (full
    /// resolution, light tracing), 2 High (full resolution, full tracing: reflections, occlusion, bounce light).
    pub fn set_quality(&mut self, q: u32) {
        self.style = if q == 0 { Look::style().0 } else { Look::style_hd() };
        #[cfg(target_arch = "wasm32")]
        self.gpu.renderer.set_trace_level(match q {
            0 => 0,
            1 => 1,
            _ => 2,
        });
    }

    /// "WebGPU" or "WebGL2".
    pub fn backend(&self) -> String {
        self.backend.clone()
    }

    /// The maps, one "id|name" line each.
    pub fn maps() -> String {
        map::MAPS.iter().map(|(id, name)| format!("{id}|{name}")).collect::<Vec<_>>().join("\n")
    }

    /// The guns, one "name|magazine|auto (0/1)|zoom|price|pistol (0/1)" line each, by index.
    pub fn weapons() -> String {
        WEAPONS
            .iter()
            .enumerate()
            .map(|(i, w)| format!("{}|{}|{}|{}|{}|{}", w.name, w.mag, w.auto as u8, w.zoom, PRICES[i], is_pistol(i) as u8))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Presses this frame: buy gun `buy` (its index + 1, Rounds while buying; 0 for none), and call in a sun-strike.
    pub fn press(&mut self, buy: u8, call: bool) {
        if buy != 0 {
            self.buy = buy;
        }
        self.call |= call;
    }

    /// The guns we carry, by slot: their indices (see [`Game::weapons`]).
    pub fn slots(&self) -> Vec<u8> {
        self.game.fighters[self.me].slots.iter().map(|&k| k as u8).collect()
    }

    /// Who is on our radar, three numbers each: metres ahead, metres to the right, and 0 (our side), 1 (theirs)
    /// or 2 (a sun-strike coming down).
    pub fn radar(&self) -> Vec<f32> {
        let me = &self.game.fighters[self.me];
        let (c, s) = (me.body.yaw.cos(), me.body.yaw.sin());
        let rel = |p: Vec3| {
            let d = p - me.body.pos;
            (d.x * c + d.y * s, d.x * s - d.y * c)
        };
        let mut out = vec![];
        for j in self.game.on_radar(self.me) {
            let (a, r) = rel(self.game.fighters[j].body.pos);
            out.extend([a, r, self.side(j) as f32]);
        }
        for st in &self.game.strikes {
            let (a, r) = rel(st.at);
            out.extend([a, r, 2.0]);
        }
        out
    }

    /// Announcements since the last call, one a line: "buy" (a round's buying began), "fight", "round|won" (or
    /// lost, draw), "streak|name|kills|side|me (0/1)", "strike|side" (one landed), "bought|gun name".
    pub fn take_banners(&mut self) -> String {
        let s = self.banners.join("\n");
        self.banners.clear();
        s
    }

    /// Start a match on `map` ("neon", ...) in `mode` ("tdm" or "ffa") for `people` (names, one a line, in
    /// fighter order; bots fill the rest), playing as fighter `me`. `host`: this browser runs the match; a guest
    /// passes false and follows the host's snapshots instead.
    pub fn start(&mut self, map: &str, mode: &str, people: &str, seed: f64, me: usize, host: bool) {
        if map != self.map {
            self.look.set_map(map);
            self.map = map.to_string();
        }
        let people: Vec<String> = people.lines().map(|l| l.trim().chars().take(16).collect()).filter(|s: &String| !s.is_empty()).collect();
        let m = &self.look.map;
        self.game = Match::new(m.world.clone(), m.spawns.clone(), m.arena, Mode::from_name(mode), &people, seed as u64).with_sites(m.sites);
        self.me = me.min(self.game.fighters.len() - 1);
        self.host = host;
        self.remote = vec![Remote::default(); self.game.fighters.len()];
        self.outbox.clear();
        self.effects.clear();
        self.feed.clear();
        self.phys = Physics::new(&self.look.map.world.boxes);
        self.feel = Feel::default();
        self.fallen = vec![None; self.game.fighters.len()];
        let b = &self.game.fighters[self.me].body;
        self.input = Input { yaw: b.yaw, ..Default::default() };
        self.was_alive = true;
    }

    /// This frame's controls: movement keys as -1..1 axes, the buttons held, how far the mouse turned the view
    /// since the last frame (radians, right and up positive), and the gun slot asked for (1 to 5, 0 for none).
    #[allow(clippy::too_many_arguments)]
    /// Breach: the plant / defuse key (held).
    pub fn set_interact(&mut self, on: bool) {
        self.interact = on;
    }

    /// Breach: the ability key held now (1 Z, 2 V, 3 X; 0 none).
    pub fn set_ability(&mut self, key: u8) {
        self.ability = key;
    }

    /// Breach: the operative to play (an index into [`Game::operatives`]), taken in the next buy phase.
    pub fn set_operative(&mut self, op: u8) {
        self.op = op.saturating_add(1);
    }

    /// The operatives, one a line: "name|role|Z ability|its charges|V ability|its charges|ultimate".
    pub fn operatives() -> String {
        use afterglow_game::combat::{skill_name, ultimate_name, OPERATIVES};
        OPERATIVES
            .iter()
            .map(|o| format!("{}|{}|{}|{}|{}|{}|{}", o.name, o.role, skill_name(o.z.0), o.z.1, skill_name(o.v.0), o.v.1, ultimate_name(o.x)))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Breach, our kit for the HUD: [operative, Z charges, V charges, ultimate points, points needed, seconds
    /// blinded].
    pub fn kit(&self) -> Vec<f32> {
        use afterglow_game::combat::ULT_COST;
        let k = &self.game.fighters[self.me].kit;
        vec![k.op as f32, k.charges[0] as f32, k.charges[1] as f32, k.ult as f32, ULT_COST as f32, k.blind]
    }

    /// Breach, for the HUD: [is Breach, we attack, charge state (0 none, 1 carried, 2 dropped, 3 planted, 4 defused,
    /// 5 blown), charge x, y, z, fuse left, our plant/defuse progress 0..1, 1 planting / 2 defusing, we carry it,
    /// the site we stand on (-1 none), we can defuse here, site A x, y, site B x, y, round seconds left, the site
    /// it is planted on (-1)].
    pub fn breach(&self) -> Vec<f32> {
        use afterglow_game::combat::{DEFUSE_TIME, PLANT_TIME};
        let g = &self.game;
        if g.mode != Mode::Breach {
            return vec![0.0];
        }
        let me = &g.fighters[self.me];
        let attacking = me.team == g.attackers();
        let (state, at, left, site) = match g.charge.at {
            ChargeAt::None => (0.0, Vec3::ZERO, 0.0, -1.0),
            ChargeAt::Carried(i) => (1.0, g.fighters[i].body.pos, 0.0, -1.0),
            ChargeAt::Dropped(at) => (2.0, at, 0.0, -1.0),
            ChargeAt::Planted { at, left, site } => (3.0, at, left, site as f32),
            ChargeAt::Defused(at) => (4.0, at, 0.0, -1.0),
            ChargeAt::Blown(at) => (5.0, at, 0.0, -1.0),
        };
        let (progress, kind) = match (g.charge.planting, g.charge.defusing) {
            (Some((i, t)), _) if i == self.me => (t / PLANT_TIME, 1.0),
            (_, Some((i, t))) if i == self.me => (t / DEFUSE_TIME, 2.0),
            _ => (0.0, 0.0),
        };
        let carrying = g.charge.at == ChargeAt::Carried(self.me);
        let on = g.site_at(me.body.pos).map_or(-1.0, |s| s as f32);
        let can_defuse = !attacking && state == 3.0 && me.alive && (at - me.body.pos).length() < 1.6;
        let s = |k: usize| g.sites.get(k).copied().unwrap_or(Vec3::ZERO);
        vec![
            1.0,
            attacking as u8 as f32,
            state,
            at.x,
            at.y,
            at.z,
            left,
            progress,
            kind,
            carrying as u8 as f32,
            on,
            can_defuse as u8 as f32,
            s(0).x,
            s(0).y,
            s(1).x,
            s(1).y,
            g.round.left,
            site,
        ]
    }

    /// The camera, for placing markers on the screen: [x, y, z, yaw, pitch, vertical field of view in degrees].
    pub fn camera(&self) -> Vec<f32> {
        let v = self.view();
        let fov = self.style.fov_deg * if v.fov > 0.0 { v.fov } else { 1.0 } / v.zoom.max(1.0);
        vec![v.eye.x, v.eye.y, v.eye.z, v.yaw, v.pitch, fov]
    }

    /// Damage numbers to draw: "x|y|z|amount|head|age" a line, in the world (project with [`Game::camera`]).
    pub fn numbers(&self) -> String {
        self.numbers
            .iter()
            .map(|n| format!("{:.2}|{:.2}|{:.2}|{}|{}|{:.2}", n.1.x, n.1.y, n.1.z + n.4 * 0.6, n.2.round(), n.3 as u8, n.4))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Lean: -1 left, 1 right, 0 upright (Q and E).
    pub fn set_lean(&mut self, lean: f32) {
        self.input.lean = lean.clamp(-1.0, 1.0);
    }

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
        aim: bool,
        switch: u8,
    ) {
        self.fire = fire;
        self.reload |= reload;
        self.aim = aim;
        if switch != 0 {
            self.switch = switch;
        }
        self.input.forward = forward.clamp(-1.0, 1.0);
        self.input.right = right.clamp(-1.0, 1.0);
        self.input.jump = jump;
        self.input.sprint = sprint;
        self.input.crouch = crouch;
        self.input.yaw -= turn_right;
        self.input.pitch = (self.input.pitch + turn_up).clamp(-1.5, 1.5);
        // Pulling down against the recoil wins it back already.
        if turn_up < 0.0 {
            self.feel.owed = (self.feel.owed + turn_up).max(0.0);
        }
    }

    /// Sounds since the last call, one a line: "kind|..." (see the page's audio for the kinds).
    pub fn take_sounds(&mut self) -> String {
        let s = self.sounds.join("\n");
        self.sounds.clear();
        s
    }

    /// Where we hear from: [x, y, z, yaw, pitch].
    pub fn listener(&self) -> Vec<f32> {
        let p = &self.game.fighters[self.me].body;
        let e = p.eye();
        vec![e.x, e.y, e.z, p.yaw, p.pitch]
    }

    /// Feel for the page: [how far into aiming 0..1, the sights (see [`OPTICS`]), where the last hit on us
    /// came from (radians from straight ahead, left positive), screen shake 0..1].
    pub fn feel(&self) -> Vec<f32> {
        let me = &self.game.fighters[self.me];
        let p = &me.body;
        let from = self.feel.hurt_by.and_then(|i| self.game.fighters.get(i)).map_or(self.feel.hurt_at, |f| f.body.pos);
        let d = from - p.pos;
        let angle = wrap(d.y.atan2(d.x) - p.yaw);
        vec![self.feel.aim, OPTICS[me.weapon.min(7)] as f32, angle, self.feel.shake]
    }

    /// Our controls as JSON, for a guest to send to the host.
    pub fn controls_json(&mut self) -> String {
        let c = self.controls();
        // Presses go out once.
        self.reload = false;
        self.switch = 0;
        self.buy = 0;
        self.call = false;
        serde_json::to_string(&c).unwrap_or_default()
    }

    /// Host: a friend's controls (JSON from their `controls_json`) for fighter `who`.
    pub fn set_remote(&mut self, who: usize, json: &str) {
        let Ok(c) = serde_json::from_str::<Controls>(json) else {
            return;
        };
        if let Some(r) = self.remote.get_mut(who) {
            r.latest = c;
            r.fired |= c.fire;
            r.reload |= c.reload;
            if c.switch != 0 {
                r.switch = c.switch;
            }
            if c.buy != 0 {
                r.buy = c.buy;
            }
            r.call |= c.call;
        }
    }

    /// Host: someone joins mid-match. Returns their fighter, or -1 if there is no room.
    pub fn join(&mut self, name: &str) -> i32 {
        let name: String = name.trim().chars().take(16).collect();
        match self.game.join(if name.is_empty() { "Player" } else { &name }) {
            Some(i) => {
                if let Some(r) = self.remote.get_mut(i) {
                    *r = Remote::default();
                }
                i as i32
            }
            None => -1,
        }
    }

    /// Host: fighter `who` left; a bot takes over.
    pub fn leave(&mut self, who: usize) {
        self.game.leave(who);
    }

    /// Host: the match as JSON, with the events since the last call.
    pub fn snapshot(&mut self) -> String {
        let s = self.game.snapshot(&self.outbox);
        self.outbox.clear();
        serde_json::to_string(&s).unwrap_or_default()
    }

    /// Guest: take on a snapshot from the host.
    pub fn apply(&mut self, json: &str) {
        let Ok(s) = serde_json::from_str::<Snapshot>(json) else {
            return;
        };
        let events = self.game.apply(&s, self.me);
        self.react(&events);
        let me = &self.game.fighters[self.me];
        if me.alive && !self.was_alive {
            self.input.yaw = me.body.yaw;
            self.input.pitch = 0.0;
        }
        self.was_alive = me.alive;
    }

    /// The numbers for the page's HUD: [health, ammo, magazine, reload progress 0..1 (0 = not reloading),
    /// our score, the best other score, score to win, kills, deaths, s since our shot last hit, 1 if it was a
    /// head, s since we last killed, s since we were hurt, s until we respawn (0 when alive), result (-1 playing,
    /// 1 we won, 0 we lost), s until the next match, speed, gun in hand (an index into [`Game::weapons`]), zoom
    /// (1 = none), mode (0 team, 1 free-for-all, 2 rounds), switching (0..1), credits, round phase (0 buying, 1
    /// fighting, 2 between rounds), s left of it, round number, kills this life, s of recon drone left on our side,
    /// sun-strikes ready, our side alive, the other side alive].
    pub fn hud(&self) -> Vec<f32> {
        let me = &self.game.fighters[self.me];
        let w = &WEAPONS[me.weapon];
        let g = me.gun();
        let reload = if g.reloading > 0.0 { 1.0 - g.reloading / w.reload } else { 0.0 };
        let ffa = self.game.mode == Mode::FreeForAll;
        let (us, them) = if ffa {
            let best = self.game.fighters.iter().enumerate().filter(|(i, _)| *i != self.me).map(|(_, f)| f.kills).max().unwrap_or(0);
            (me.kills, best)
        } else {
            (self.game.score[me.team], self.game.score[1 - me.team.min(1)])
        };
        let result = match self.game.winner {
            None => -1.0,
            Some(w) if (ffa && w == self.me) || (!ffa && w == me.team) => 1.0,
            Some(_) => 0.0,
        };
        vec![
            me.health,
            g.ammo as f32,
            w.mag as f32,
            reload,
            us as f32,
            them as f32,
            self.game.mode.target() as f32,
            me.kills as f32,
            me.deaths as f32,
            self.since_hit,
            if self.hit_head { 1.0 } else { 0.0 },
            self.since_kill,
            self.since_hurt,
            if me.alive { 0.0 } else { me.respawn_in.max(0.0) },
            result,
            self.game.over_in.unwrap_or(0.0),
            me.body.speed(),
            me.weapon as f32,
            self.zoom(),
            match self.game.mode {
                Mode::Team => 0.0,
                Mode::FreeForAll => 1.0,
                Mode::Rounds => 2.0,
                Mode::Breach => 3.0,
            },
            (me.switching / afterglow_game::combat::SWITCH_TIME).clamp(0.0, 1.0),
            me.credits as f32,
            match self.game.round.phase {
                Phase::Buy => 0.0,
                Phase::Fight => 1.0,
                Phase::Break => 2.0,
            },
            self.game.round.left.max(0.0),
            self.game.round.number as f32,
            me.streak as f32,
            self.game.fighters.iter().enumerate().filter(|(i, _)| self.side(*i) == 0).map(|(_, f)| f.drone).fold(0.0, f32::max),
            me.strikes as f32,
            self.game.fighters.iter().enumerate().filter(|(i, f)| f.alive && self.side(*i) == 0).count() as f32,
            self.game.fighters.iter().enumerate().filter(|(i, f)| f.alive && self.side(*i) == 1).count() as f32,
        ]
    }

    /// Who won the last match: a team's name or a fighter's, empty while playing.
    pub fn winner_name(&self) -> String {
        match (self.game.winner, self.game.mode) {
            (None, _) => String::new(),
            (Some(t), Mode::Team | Mode::Rounds | Mode::Breach) => {
                if t == self.game.fighters[self.me].team {
                    "Your team".into()
                } else {
                    "The other team".into()
                }
            }
            (Some(i), Mode::FreeForAll) => self.game.fighters.get(i).map(|f| f.name.clone()).unwrap_or_default(),
        }
    }

    /// The kill feed since the last call, one "killer|victim|killer side|victim side|head (0/1)" line each
    /// (side 0 is us or our team, 1 is the others).
    pub fn take_feed(&mut self) -> String {
        let s = self.feed.join("\n");
        self.feed.clear();
        s
    }

    /// Where the player is: [x, y, z, speed m/s].
    pub fn status(&self) -> Vec<f32> {
        let b = &self.game.fighters[self.me].body;
        vec![b.pos.x, b.pos.y, b.pos.z, b.speed()]
    }

    /// The scoreboard: one "name|side|kills|deaths|alive|me|bot|credits" line per fighter.
    pub fn scoreboard(&self) -> String {
        self.game
            .fighters
            .iter()
            .enumerate()
            .map(|(i, f)| {
                format!("{}|{}|{}|{}|{}|{}|{}|{}", f.name, self.side(i), f.kills, f.deaths, f.alive as u8, (i == self.me) as u8, f.is_bot() as u8, f.credits)
            })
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
        let (style, atmo) = Look::style();
        let m = &look.map;
        let game = Match::new(m.world.clone(), m.spawns.clone(), m.arena, Mode::Team, &["You".to_string()], now_ms() as u64 ^ 0x5EED);
        let mut g = Game {
            gpu,
            look,
            style,
            atmo,
            game,
            me: 0,
            host: true,
            map: "neon".into(),
            remote: vec![],
            outbox: vec![],
            input: Input::default(),
            fire: false,
            reload: false,
            aim: false,
            switch: 0,
            buy: 0,
            call: false,
            banners: vec![],
            interact: false,
            ability: 0,
            op: 0,
            beep: 0.0,
            effects: vec![],
            since_hit: 10.0,
            since_kill: 10.0,
            hit_head: false,
            since_hurt: 10.0,
            feed: vec![],
            was_alive: true,
            my_spray: 0.0,
            my_last_shot: -10.0,
            carry: 0.0,
            time: 0.0,
            stride: 0.0,
            backend,
            phys: Physics::new(&[]),
            feel: Feel::default(),
            sounds: vec![],
            fallen: vec![],
            gaits: vec![],
            numbers: vec![],
        };
        g.start("neon", "tdm", "You", now_ms(), 0, true);
        g
    }

    fn controls(&self) -> Controls {
        Controls {
            input: self.input,
            fire: self.fire,
            reload: self.reload,
            aim: self.aim,
            switch: self.switch,
            buy: self.buy,
            call: self.call,
            interact: self.interact,
            ability: self.ability,
            op: self.op,
        }
    }

    /// Whether we are aiming down the sights: as the match has it on a host, at once on a guest (rather than
    /// after the host has heard).
    fn aiming(&self) -> bool {
        let me = &self.game.fighters[self.me];
        me.alive && me.switching <= 0.0 && if self.host { me.aiming } else { self.aim }
    }

    /// Which side fighter `i` is on as we see it: 0 us (or our team), 1 the others.
    fn side(&self, i: usize) -> usize {
        match self.game.mode {
            Mode::Team | Mode::Rounds | Mode::Breach => (self.game.fighters[i].team != self.game.fighters[self.me].team) as usize,
            Mode::FreeForAll => (i != self.me) as usize,
        }
    }

    /// Which side a team is on as we see it: 0 ours, 1 theirs.
    fn side_of_team(&self, team: usize) -> usize {
        (team != self.game.fighters[self.me].team) as usize
    }

    /// Run for `dt` seconds of real time: the whole match on a host, our own movement on a guest.
    pub fn advance(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 0.25);
        self.time += dt;
        self.carry += dt;
        for e in &mut self.effects {
            match e {
                Effect::Tracer { age, .. }
                | Effect::Impact { age, .. }
                | Effect::Flash { age, .. }
                | Effect::Blast { age, .. }
                | Effect::Shell { age, .. }
                | Effect::Mark { age, .. } => *age += dt,
            }
        }
        self.effects.retain(|e| match *e {
            Effect::Tracer { age, .. } => age < TRACER_LIFE,
            Effect::Impact { age, .. } => age < IMPACT_LIFE,
            Effect::Flash { age, .. } => age < FLASH_LIFE,
            Effect::Blast { age, .. } => age < BLAST_LIFE,
            Effect::Shell { age, .. } => age < SHELL_LIFE,
            Effect::Mark { age, .. } => age < MARK_LIFE,
        });
        self.since_hit += dt;
        self.since_kill += dt;
        self.since_hurt += dt;
        for n in &mut self.numbers {
            n.4 += dt;
        }
        self.numbers.retain(|n| n.4 < NUMBER_LIFE);
        self.gaits.resize(self.game.fighters.len(), Gait::default());
        for (g, f) in self.gaits.iter_mut().zip(&self.game.fighters) {
            g.step(&f.body, dt);
        }
        while self.carry >= TICK {
            self.carry -= TICK;
            let mine = self.controls();
            if self.host {
                // A press counts once.
                self.reload = false;
                self.switch = 0;
                self.buy = 0;
                self.call = false;
                for (i, r) in self.remote.iter_mut().enumerate() {
                    if i == self.me || self.game.fighters.get(i).is_none_or(|f| f.is_bot()) {
                        continue;
                    }
                    self.game.controls[i] =
                        Controls { fire: r.latest.fire || r.fired, reload: r.reload, switch: r.switch, buy: r.buy, call: r.call, ..r.latest };
                    r.fired = false;
                    r.reload = false;
                    r.switch = 0;
                    r.buy = 0;
                    r.call = false;
                }
                self.game.controls[self.me] = mine;
                self.game.step(TICK);
                let events = std::mem::take(&mut self.game.events);
                self.react(&events);
                if self.outbox.len() + events.len() <= OUTBOX {
                    self.outbox.extend(events.iter().cloned());
                }
                self.game.events = events;
            } else {
                self.game.predict(self.me, &mine, TICK);
                for f in &mut self.game.fighters {
                    f.since_shot += TICK;
                    if !f.alive {
                        f.dead_for += TICK;
                        f.respawn_in -= TICK;
                    }
                }
                if let Some(t) = &mut self.game.over_in {
                    *t -= TICK;
                }
                self.game.round.left -= TICK;
                for st in &mut self.game.strikes {
                    st.left -= TICK;
                }
                for f in &mut self.game.fighters {
                    f.drone = (f.drone - TICK).max(0.0);
                }
                // Between snapshots, others carry on the way they were going.
                for (i, f) in self.game.fighters.iter_mut().enumerate() {
                    if i != self.me && f.alive {
                        f.body.pos += f.body.vel * TICK * Vec3::new(1.0, 1.0, 0.0);
                    }
                }
            }
            let me = &self.game.fighters[self.me];
            if me.alive && me.body.on_ground {
                self.stride += me.body.speed() * TICK;
            }
            if self.host {
                if me.alive && !self.was_alive {
                    self.input.yaw = me.body.yaw;
                    self.input.pitch = 0.0;
                }
                self.was_alive = me.alive;
            }
        }
        self.feel_step(dt);
    }

    /// The zoom as the camera has it: eased in and out with aiming.
    fn zoom(&self) -> f32 {
        let w = &WEAPONS[self.game.fighters[self.me].weapon];
        1.0 + (w.zoom - 1.0) * self.feel.aim * self.feel.aim * (3.0 - 2.0 * self.feel.aim)
    }

    /// What is under fighter `i`'s feet, for their footsteps: "street", "metal" or "concrete".
    fn surface(&self, i: usize) -> &'static str {
        let p = self.game.fighters[i].body.pos;
        if p.z < 0.05 {
            "street"
        } else if matches!(self.map.as_str(), "freight" | "rooftops") {
            "metal"
        } else {
            "concrete"
        }
    }

    fn sound(&mut self, s: String) {
        if self.sounds.len() < 64 {
            self.sounds.push(s);
        }
    }

    /// Camera feel, footsteps and the rest of a frame's small things, and the physics.
    fn feel_step(&mut self, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        // A planted charge beeps, faster as the fuse runs down.
        if let ChargeAt::Planted { at, left, .. } = self.game.charge.at {
            self.beep -= dt;
            if self.beep <= 0.0 {
                self.beep = 0.12 + 0.9 * (left / afterglow_game::combat::FUSE).clamp(0.0, 1.0);
                self.sound(format!("beep|{:.2}|{:.2}|{:.2}|{:.2}", at.x, at.y, at.z, left));
            }
        }
        let me = self.me;
        let f = &self.game.fighters[me];
        let p = f.body;
        let alive = f.alive;
        let w = &WEAPONS[f.weapon];
        let g = *f.gun();
        let crouched = p.height < afterglow_game::STAND_HEIGHT - 0.1;
        let ease = |rate: f32| 1.0 - (-rate * dt).exp();
        let ground = self.surface_name();
        let fe = &mut self.feel;

        // The eye eases to where the body puts it (but jumps straight there after a respawn).
        let eye = p.eye().z;
        fe.eye_z = Some(match fe.eye_z {
            Some(z) if alive && (eye - z).abs() < 1.0 => z + (eye - z) * ease(18.0),
            _ => eye,
        });
        // A landing dips the view on a spring.
        let mut sounds = vec![];
        if alive {
            if !p.on_ground {
                fe.fall = fe.fall.max(-p.vel.z);
            }
            if p.on_ground && !fe.was_ground {
                let hard = ((fe.fall - 2.0) / 9.0).clamp(0.0, 1.0);
                fe.dip_vel -= 0.6 + hard * 1.8;
                fe.shake = (fe.shake + hard * 0.25).min(1.0);
                sounds.push(format!("land|{}|{:.2}", ground, 0.3 + hard));
                fe.fall = 0.0;
            }
            if !p.on_ground && fe.was_ground && p.vel.z > 3.0 {
                sounds.push("jump".to_string());
            }
        }
        fe.was_ground = p.on_ground;
        let acc = -90.0 * fe.dip - 15.0 * fe.dip_vel;
        fe.dip_vel += acc * dt;
        fe.dip = (fe.dip + fe.dip_vel * dt).clamp(-0.22, 0.06);

        // Lean into a strafe, away from a wall being run along, a little into a slide; widen the view with speed.
        let fwd = Vec3::new(p.yaw.cos(), p.yaw.sin(), 0.0);
        let right = Vec3::new(fwd.y, -fwd.x, 0.0);
        let strafe = p.vel.dot(right) / afterglow_game::SPRINT_SPEED;
        let mut roll = strafe * 0.03;
        if let Some(n) = p.moves.wall {
            roll += n.dot(right) * 0.13;
        }
        if p.sliding() {
            roll += 0.04;
        }
        // Leaning tips the view the same way.
        roll += p.lean * 0.16;
        if !alive {
            roll = 0.0;
        }
        fe.roll += (roll - fe.roll) * ease(9.0);
        let fast = ((p.speed() - afterglow_game::WALK_SPEED) / (afterglow_game::SPRINT_SPEED - afterglow_game::WALK_SPEED)).clamp(0.0, 1.0);
        let fov = 1.0 + 0.07 * fast * (1.0 - fe.aim) + if p.sliding() { 0.06 } else { 0.0 };
        fe.fov += (if fe.fov == 0.0 { 1.0 } else { fov } - fe.fov) * ease(6.0);
        if fe.fov == 0.0 {
            fe.fov = 1.0;
        }

        // Aiming eases in and out.
        let aiming = alive && f.switching <= 0.0 && if self.host { f.aiming } else { self.aim };
        let target = if aiming { 1.0 } else { 0.0 };
        fe.aim += (target - fe.aim) * ease(if aiming { 13.0 } else { 16.0 });
        if (fe.aim - target).abs() < 0.002 {
            fe.aim = target;
        }

        // The gun trails a turn and swings back.
        let look = (self.input.yaw, self.input.pitch);
        if let Some(last) = fe.last_look {
            let (dy, dp) = (wrap(look.0 - last.0), look.1 - last.1);
            let k = 1.0 - 0.7 * fe.aim;
            fe.lag.0 = (fe.lag.0 - dy * k).clamp(-0.2, 0.2);
            fe.lag.1 = (fe.lag.1 - dp * k).clamp(-0.2, 0.2);
        }
        fe.last_look = Some(look);
        let back = (-dt * 11.0).exp();
        fe.lag = (fe.lag.0 * back, fe.lag.1 * back);
        fe.punch *= (-dt * 13.0).exp();
        fe.shake = (fe.shake - dt * 1.4).max(0.0);

        // Once a spray stops, the view settles back down the way recoil pushed it up.
        if self.time - self.my_last_shot > w.interval + 0.12 && fe.owed > 0.0 {
            let back = (fe.owed * 9.0 + 0.02) * dt;
            let back = back.min(fe.owed);
            fe.owed -= back;
            self.input.pitch -= back;
        }

        // A sniper's scope drifts with breathing (less crouched and still); the drift moves the aim itself.
        let scoped = w.zoom > 1.8 && fe.aim > 0.5;
        let sway = if scoped && alive {
            let k = if crouched { 0.4 } else { 1.0 } * if p.speed() > 1.0 { 2.2 } else { 1.0 } * if w.zoom > 3.0 { 1.0 } else { 0.5 };
            ((self.time * 0.85).sin() * 0.0032 * k, (self.time * 1.7).sin() * 0.0021 * k)
        } else {
            (0.0, 0.0)
        };
        self.input.yaw += sway.0 - fe.sway.0;
        self.input.pitch += sway.1 - fe.sway.1;
        fe.sway = sway;
        if let Some(last) = &mut fe.last_look {
            *last = (self.input.yaw, self.input.pitch);
        }

        // Our own gun's sounds: reloading, switching, the click of an empty magazine.
        if alive {
            if g.reloading > 0.0 && !fe.reloading {
                sounds.push(format!("reload|{}|{:.2}", f.weapon, w.reload));
            }
            if f.weapon != fe.weapon {
                sounds.push("switch".into());
            }
            if self.fire && g.ammo == 0 && g.reloading <= 0.0 && self.time - fe.last_empty > 0.35 {
                fe.last_empty = self.time;
                sounds.push("empty".into());
            }
        }
        fe.reloading = g.reloading > 0.0;
        fe.weapon = f.weapon;

        // Footsteps: ours, and everyone else's from where they are.
        let n = self.game.fighters.len();
        if fe.steps.len() != n {
            fe.steps = vec![0.0; n];
        }
        let mut steps = vec![];
        for (i, o) in self.game.fighters.iter().enumerate() {
            let b = &o.body;
            if !o.alive || !b.on_ground || b.speed() < 1.6 || b.sliding() {
                if i < fe.steps.len() {
                    fe.steps[i] = fe.steps[i].min(0.6);
                }
                continue;
            }
            let low = b.height < afterglow_game::STAND_HEIGHT - 0.1;
            let stride = if b.speed() > 6.5 {
                2.2
            } else if low {
                1.3
            } else {
                1.75
            };
            fe.steps[i] += b.speed() * dt;
            if fe.steps[i] >= stride {
                fe.steps[i] -= stride;
                let loud = if low { 0.25 } else { (b.speed() / afterglow_game::SPRINT_SPEED).clamp(0.35, 1.0) };
                steps.push((i, b.pos, loud));
            }
        }
        for (i, at, loud) in steps {
            let s = format!("step|{}|{:.2}|{:.2}|{:.2}|{}|{:.2}", self.surface(i), at.x, at.y, at.z, (i == me) as u8, loud);
            self.sound(s);
        }
        for s in sounds {
            self.sound(s);
        }

        // Ragdolls get up when their fighter does; the living push loose things about.
        for i in 0..n {
            if self.game.fighters[i].alive && self.fallen.get(i).is_some_and(|f| f.is_some()) {
                self.fallen[i] = None;
                self.phys.end_ragdoll(i);
            }
        }
        let movers: Vec<(Vec3, f32)> =
            self.game.fighters.iter().map(|o| if o.alive { (o.body.pos, o.body.height) } else { (Vec3::new(0.0, 0.0, -50.0), 1.8) }).collect();
        self.phys.set_movers(&movers);
        self.phys.step(dt);
    }

    fn surface_name(&self) -> &'static str {
        self.surface(self.me)
    }

    /// Fighter `i` as the renderer draws them. `standing` draws them as they were before falling.
    fn figure_of(&self, i: usize, standing: bool) -> Figure {
        let f = &self.game.fighters[i];
        let figure = Figure {
            team: self.side(i),
            body: i % afterglow_look::CHARACTERS.len(),
            at: f.body.pos,
            yaw: f.body.yaw,
            weapon: f.weapon,
            lean: f.body.lean,
            ..Default::default()
        };
        if !f.alive && !standing {
            return Figure { clip: "Death", time: f.dead_for, hold: true, ..figure };
        }
        // Legs and body: a blend of the Universal Animation Library's and the operative's step clips, by which way
        // and how fast they go (see gait.rs). The arms are posed onto the gun after.
        let Some(g) = self.gaits.get(i) else {
            return Figure { clip: "Idle_Gun_Pointing", ..figure };
        };
        let idle = if f.since_shot < 0.25 { "Idle_Gun_Shoot" } else { "Idle_Gun_Pointing" };
        g.pose(figure, idle, self.time + i as f32 * 0.37, f.body.pitch)
    }

    /// Turn events into effects, recoil and the HUD's flashes.
    fn react(&mut self, events: &[Event]) {
        let me = self.me;
        // The view kicks once per call however many pellets flew, and each gun is heard once.
        let mut kicked = false;
        let mut heard: Vec<usize> = vec![];
        for e in events {
            match *e {
                Event::Shot { by, from, to, hit } => {
                    if by >= self.game.fighters.len() {
                        continue;
                    }
                    if let Some(g) = self.gaits.get_mut(by) {
                        g.shot(WEAPONS[self.game.fighters[by].weapon].kick.0 > 0.02);
                    }
                    let side = self.side(by);
                    let f = &self.game.fighters[by];
                    let fwd = f.body.look_dir();
                    let right = fwd.cross(Vec3::Z).normalize_or_zero();
                    if by == me {
                        // Recoil: the view climbs and wanders a little with each shot.
                        if !kicked {
                            kicked = true;
                            let w = &WEAPONS[f.weapon];
                            if self.time - self.my_last_shot > w.interval * 1.5 + 0.05 {
                                self.my_spray = 0.0;
                            }
                            let (a, b) = (recoil(w, self.my_spray), recoil(w, self.my_spray + 1.0));
                            self.my_spray += 1.0;
                            self.my_last_shot = self.time;
                            // Single-shot guns kick the view straight up; sprays follow the pattern.
                            let up = if w.auto { b.0 - a.0 } else { w.kick.0 };
                            self.input.pitch = (self.input.pitch + up * VIEW_KICK).min(1.5);
                            self.input.yaw -= (b.1 - a.1) * VIEW_KICK;
                            self.feel.owed += up * VIEW_KICK;
                            // The camera alone jumps further and settles; heavy guns shake it.
                            self.feel.punch += up * 0.9 + 0.004;
                            self.feel.shake = (self.feel.shake + (w.kick.0 * 6.0).min(0.35)).min(1.0);
                            if self.feel.last_look.is_some() {
                                self.feel.last_look = Some((self.input.yaw, self.input.pitch));
                            }
                            // A spent case flies out to the right (the Scattergun's when it pumps).
                            let at = from + fwd * 0.35 + right * 0.16 - Vec3::Z * 0.1;
                            self.phys.shell(at, right, f.body.vel, w.pellets > 1 || w.damage > 50.0);
                        }
                        // The tracer leaves the held gun, below and right of the eye.
                        let muzzle = from + fwd * 0.7 + right * 0.15 - Vec3::Z * 0.15;
                        self.effects.push(Effect::Tracer { from: muzzle, to, team: side, age: 0.0 });
                    } else {
                        let muzzle = f.body.pos + Vec3::Z * (f.body.height * 0.72) + fwd * 0.75 + right * 0.12;
                        self.effects.push(Effect::Flash { at: muzzle, age: 0.0 });
                        self.effects.push(Effect::Tracer { from: muzzle, to, team: side, age: 0.0 });
                        let near = self.game.fighters[me].body.pos.distance(f.body.pos) < 25.0;
                        if near && !heard.contains(&by) {
                            self.phys.shell(muzzle - fwd * 0.5, right, f.body.vel, false);
                        }
                    }
                    if !heard.contains(&by) {
                        heard.push(by);
                        let at = self.game.fighters[by].body.eye();
                        let weapon = self.game.fighters[by].weapon;
                        self.sound(format!("shot|{}|{:.2}|{:.2}|{:.2}|{}", weapon, at.x, at.y, at.z, (by == me) as u8));
                    }
                    self.effects.push(Effect::Impact { at: to, blood: hit.is_some(), age: 0.0 });
                    let weapon = &WEAPONS[self.game.fighters[by].weapon];
                    self.phys.shot(from, to, hit.is_none(), (weapon.damage * 0.35).clamp(4.0, 30.0));
                    if hit.is_none() {
                        let back = (from - to).normalize_or_zero() * 0.02;
                        if self.effects.iter().filter(|e| matches!(e, Effect::Mark { .. })).count() >= MARKS {
                            if let Some(k) = self.effects.iter().position(|e| matches!(e, Effect::Mark { .. })) {
                                self.effects.remove(k);
                            }
                        }
                        self.effects.push(Effect::Mark { at: to + back, age: 0.0 });
                        if self.game.fighters[me].body.pos.distance(to) < 30.0 && heard.len() <= 2 {
                            self.sound(format!("ricochet|{:.2}|{:.2}|{:.2}", to.x, to.y, to.z));
                        }
                    }
                }
                Event::Hit { by, victim, head, damage } => {
                    if let Some(g) = self.gaits.get_mut(victim) {
                        g.hit(damage);
                    }
                    if by == me && victim != me && victim < self.game.fighters.len() {
                        // One number per burst on a target, counting up while the hits keep coming.
                        let at = self.game.fighters[victim].body.pos + Vec3::Z * (self.game.fighters[victim].body.height + 0.25);
                        match self.numbers.iter_mut().find(|n| n.0 == victim && n.4 < 0.6) {
                            Some(n) => {
                                n.1 = at;
                                n.2 += damage;
                                n.3 |= head;
                                n.4 = 0.0;
                            }
                            None => self.numbers.push((victim, at, damage, head, 0.0)),
                        }
                    }
                    if by == me && victim != me {
                        self.since_hit = 0.0;
                        self.hit_head = head;
                        self.sound(format!("hit|{}", head as u8));
                    }
                    if victim == me {
                        self.since_hurt = 0.0;
                        self.feel.hurt_by = (by != me && by < self.game.fighters.len()).then_some(by);
                        self.feel.shake = (self.feel.shake + 0.35).min(1.0);
                        self.feel.punch -= 0.01;
                        self.sound("hurt".into());
                    }
                }
                Event::Kill { by, victim, head } => {
                    if by == me && victim != me {
                        self.since_kill = 0.0;
                        self.sound(format!("kill|{}", head as u8));
                    }
                    self.fall(by, victim, head);
                    let n = self.game.fighters.len();
                    if by < n && victim < n {
                        let (k, v) = (&self.game.fighters[by], &self.game.fighters[victim]);
                        self.feed.push(format!("{}|{}|{}|{}|{}", k.name, v.name, self.side(by), self.side(victim), head as u8));
                    }
                }
                Event::RoundStart => self.banners.push("buy".into()),
                Event::Fight => self.banners.push("fight".into()),
                Event::RoundOver { winner } => {
                    let us = self.game.fighters[me].team;
                    self.banners.push(format!(
                        "round|{}",
                        match winner {
                            None => "draw",
                            Some(t) if t == us => "won",
                            Some(_) => "lost",
                        }
                    ));
                }
                Event::Streak { by, kills } => {
                    if let Some(f) = self.game.fighters.get(by) {
                        self.banners.push(format!("streak|{}|{}|{}|{}", f.name, kills, self.side(by), (by == me) as u8));
                    }
                }
                Event::StrikeHit { by, at } => {
                    self.effects.push(Effect::Blast { at, age: 0.0 });
                    self.phys.blast(at, STRIKE_RING * 1.4);
                    let d = self.game.fighters[me].body.pos.distance(at);
                    self.feel.shake = (self.feel.shake + (1.0 - d / 40.0).clamp(0.0, 1.0)).min(1.0);
                    self.sound(format!("blast|{:.2}|{:.2}|{:.2}", at.x, at.y, at.z));
                    if by < self.game.fighters.len() {
                        self.banners.push(format!("strike|{}", self.side(by)));
                    }
                }
                Event::Bought { by, weapon } if by == me => self.banners.push(format!("bought|{}", WEAPONS[weapon].name)),
                Event::PickedUp { by } => {
                    if by == me {
                        self.banners.push("charge|You have the charge".into());
                    }
                    self.sound("pickup".into());
                }
                Event::Dropped { .. } => {
                    if self.game.fighters[me].team == self.game.attackers() {
                        self.banners.push("charge|The charge is down".into());
                    }
                }
                Event::Planted { by, site, at } => {
                    self.banners.push(format!("planted|{}|{}", if site == 0 { "A" } else { "B" }, self.side(by)));
                    self.sound(format!("plant|{:.2}|{:.2}|{:.2}", at.x, at.y, at.z));
                    self.beep = 0.0;
                }
                Event::Defused { by } => {
                    self.banners.push(format!("defused|{}", self.side(by)));
                    self.sound("defused".into());
                }
                Event::Ability { by, key } => {
                    let at = self.game.fighters.get(by).map_or(Vec3::ZERO, |f| f.body.pos);
                    self.sound(format!("ability|{}|{:.2}|{:.2}|{:.2}", key, at.x, at.y, at.z));
                    if key == 3 && by < self.game.fighters.len() {
                        let f = &self.game.fighters[by];
                        let ult = f.kit.operative().x;
                        self.banners.push(format!("ult|{}|{}|{}", f.name, afterglow_game::combat::ultimate_name(ult), self.side(by)));
                    }
                }
                Event::Flare { at } => {
                    self.effects.push(Effect::Flash { at, age: -0.25 });
                    self.sound(format!("flare|{:.2}|{:.2}|{:.2}", at.x, at.y, at.z));
                }
                Event::Detonated { at } => {
                    self.effects.push(Effect::Blast { at, age: 0.0 });
                    self.effects.push(Effect::Blast { at: at + Vec3::Z * 2.0, age: 0.05 });
                    self.phys.blast(at, 14.0);
                    let d = self.game.fighters[me].body.pos.distance(at);
                    self.feel.shake = (self.feel.shake + (1.4 - d / 50.0).clamp(0.0, 1.0)).min(1.0);
                    self.sound(format!("blast|{:.2}|{:.2}|{:.2}", at.x, at.y, at.z));
                }
                _ => {}
            }
        }
    }

    /// Fighter `victim` falls as a ragdoll, knocked away from `by` (harder for a headshot).
    fn fall(&mut self, by: usize, victim: usize, head: bool) {
        let n = self.game.fighters.len();
        if victim >= n || victim == self.me {
            return;
        }
        if self.fallen.len() != n {
            self.fallen = vec![None; n];
        }
        let stood = self.figure_of(victim, true);
        let Some(parts) = self.look.ragdoll_start(&stood) else {
            return;
        };
        let v = &self.game.fighters[victim].body;
        let from = if by < n && by != victim { self.game.fighters[by].body.pos } else { v.pos - Vec3::new(v.yaw.cos(), v.yaw.sin(), 0.0) };
        let away = (v.pos - from).truncate().normalize_or_zero().extend(0.0);
        let (part, at) = if head { (HEAD, parts[HEAD].b) } else { (CHEST, (parts[CHEST].a + parts[CHEST].b) * 0.5) };
        let push = away * if head { 45.0 } else { 70.0 } + Vec3::Z * 10.0;
        self.phys.ragdoll(victim, &parts, v.vel, part, at, push);
        self.fallen[victim] = Some(stood);
    }

    /// What the camera sees this frame.
    pub fn view(&self) -> View {
        let me = &self.game.fighters[self.me];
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
        let mut ragdolls = vec![];
        let mut figures = vec![];
        for i in 0..self.game.fighters.len() {
            if i == self.me {
                continue;
            }
            match (self.fallen.get(i).copied().flatten(), self.phys.ragdoll_moves(i)) {
                (Some(stood), Some(moves)) if !self.game.fighters[i].alive => ragdolls.push((stood, moves)),
                _ => figures.push(self.figure_of(i, false)),
            }
        }
        let w = &WEAPONS[me.weapon];
        let g = me.gun();
        let zoom = self.zoom();
        let fe = &self.feel;
        // Shake: a jitter of the view that fades, felt as its square.
        let jolt = fe.shake * fe.shake;
        let t = self.time;
        let (shake_yaw, shake_pitch, shake_roll) = (
            jolt * 0.03 * ((t * 41.0).sin() + 0.5 * (t * 67.0).sin()),
            jolt * 0.025 * ((t * 37.0).cos() + 0.5 * (t * 59.0).sin()),
            jolt * 0.02 * (t * 29.0).sin(),
        );
        let eye = if me.alive { Vec3::new(eye.x, eye.y, fe.eye_z.unwrap_or(eye.z) + fe.dip) } else { eye };
        let scoped = w.zoom > 1.8 && fe.aim > 0.65;
        // Out of sight while switching: the gun drops away and the new one comes up.
        let switching = (me.switching / afterglow_game::combat::SWITCH_TIME).clamp(0.0, 1.0);
        View {
            eye,
            yaw: p.yaw + shake_yaw,
            pitch: pitch + if me.alive { fe.punch } else { 0.0 } + shake_pitch,
            time: self.time,
            stride: self.stride,
            pace: if p.on_ground && me.alive { (p.speed() / afterglow_game::SPRINT_SPEED).min(1.0) } else { 0.0 },
            figures,
            effects: self.effects.clone(),
            kick: (1.0 - me.since_shot / 0.12).max(0.0),
            flash: me.since_shot < 0.04,
            reload: if g.reloading > 0.0 {
                1.0 - g.reloading / w.reload
            } else if switching > 0.0 {
                0.5 * switching
            } else {
                0.0
            },
            // Looking down a scope hides the gun; the page draws the scope.
            no_gun: !me.alive || scoped,
            weapon: me.weapon,
            arms: Some((self.me % afterglow_look::CHARACTERS.len(), self.side(self.me))),
            zoom,
            // Each recon drone circles high over the middle of the map.
            drones: self
                .game
                .fighters
                .iter()
                .enumerate()
                .filter(|(_, f)| f.drone > 0.0)
                .map(|(i, _)| {
                    let a = &self.game.arena;
                    let mid = (a.min + a.max) * 0.5;
                    let t = self.time * 0.35 + i as f32 * 1.7;
                    let r = ((a.max - a.min).truncate().min_element() * 0.35).max(8.0);
                    Vec3::new(mid.x + t.cos() * r, mid.y + t.sin() * r, a.min.z.max(0.0) + 24.0)
                })
                .collect(),
            strikes: self.game.strikes.iter().map(|s| (s.at, s.left)).collect(),
            roll: fe.roll + shake_roll,
            fov: fe.fov,
            aim: if OPTICS[me.weapon.min(7)] == 0 { fe.aim * 0.8 } else { fe.aim },
            lag: fe.lag,
            land: (-fe.dip / 0.15).clamp(0.0, 1.0),
            ragdolls,
            loose: self.phys.boxes(),
            optic: OPTICS[me.weapon.min(7)],
            sites: if self.game.mode == Mode::Breach { self.game.sites.clone() } else { vec![] },
            site_radius: afterglow_game::combat::SITE_RADIUS,
            charge: match self.game.charge.at {
                ChargeAt::Dropped(at) => Some((at, false, 0.0)),
                ChargeAt::Planted { at, left, .. } => Some((at, true, left)),
                _ => None,
            },
            clouds: self.game.clouds.iter().map(|c| (c.at, c.left)).collect(),
            walls: self.game.barriers.iter().map(|b| (b.aabb(), self.side_of_team(b.team), b.left)).collect(),
            darts: self.game.darts.iter().map(|d| (d.at, self.side_of_team(d.team))).collect(),
            throws: self.game.throws.iter().map(|t| t.pos).collect(),
        }
    }
}

/// An angle brought into -pi..pi.
fn wrap(a: f32) -> f32 {
    (a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = Date, js_name = now)]
    fn now_ms() -> f64;
}

#[cfg(not(target_arch = "wasm32"))]
fn now_ms() -> f64 {
    0.0
}
