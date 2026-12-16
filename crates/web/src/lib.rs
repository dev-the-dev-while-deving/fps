//! Afterglow in the browser: the game drawing into a canvas with apex-render (WebGPU, or WebGL2 where the
//! browser has no WebGPU). The page sends input each frame; the match runs at a fixed 60 steps a second.
//!
//! A browser plays one of three parts. Alone, it runs the match with bots. As a room's host it runs the match
//! for everyone: friends' controls come in with [`Game::set_remote`] and the state goes out with
//! [`Game::snapshot`]. As a guest it runs nothing but its own movement, and takes on the host's snapshots with
//! [`Game::apply`]. The page carries the messages between browsers (WebRTC).

#![cfg_attr(not(target_arch = "wasm32"), allow(unused))]

use afterglow_game::combat::{is_pistol, recoil, Controls, Event, Match, Mode, Phase, PRICES, WEAPONS};
use afterglow_game::net::Snapshot;
use afterglow_game::Input;
use afterglow_look::{map, Effect, Figure, Look, View, BLAST_LIFE, FLASH_LIFE, IMPACT_LIFE, TRACER_LIFE};
use apex_render::StyleDials;
#[cfg(target_arch = "wasm32")]
use apex_render::Renderer;
use glam::Vec3;
use wasm_bindgen::prelude::*;

/// Fixed simulation step, s.
const TICK: f32 = 1.0 / 60.0;
/// The share of a gun's recoil pattern that moves the view itself (the shots go the rest of the way).
const VIEW_KICK: f32 = 0.4;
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
        let look = Look::new(&mut renderer, &device, "neon").map_err(|e| JsError::new(&e))?;
        let gpu = Gpu { surface, config, device, queue, renderer };
        Ok(Self::with_look(gpu, look, backend))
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
        self.game = Match::new(m.world.clone(), m.spawns.clone(), m.arena, Mode::from_name(mode), &people, seed as u64);
        self.me = me.min(self.game.fighters.len() - 1);
        self.host = host;
        self.remote = vec![Remote::default(); self.game.fighters.len()];
        self.outbox.clear();
        self.effects.clear();
        self.feed.clear();
        let b = &self.game.fighters[self.me].body;
        self.input = Input { yaw: b.yaw, ..Default::default() };
        self.was_alive = true;
    }

    /// This frame's controls: movement keys as -1..1 axes, the buttons held, how far the mouse turned the view
    /// since the last frame (radians, right and up positive), and the gun slot asked for (1 to 5, 0 for none).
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
        let Ok(c) = serde_json::from_str::<Controls>(json) else { return };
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
        let Ok(s) = serde_json::from_str::<Snapshot>(json) else { return };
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
            if self.aiming() { w.zoom } else { 1.0 },
            match self.game.mode {
                Mode::Team => 0.0,
                Mode::FreeForAll => 1.0,
                Mode::Rounds => 2.0,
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
            (Some(t), Mode::Team | Mode::Rounds) => if t == self.game.fighters[self.me].team { "Your team".into() } else { "The other team".into() },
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
        };
        g.start("neon", "tdm", "You", now_ms(), 0, true);
        g
    }

    fn controls(&self) -> Controls {
        Controls { input: self.input, fire: self.fire, reload: self.reload, aim: self.aim, switch: self.switch, buy: self.buy, call: self.call }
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
            Mode::Team | Mode::Rounds => (self.game.fighters[i].team != self.game.fighters[self.me].team) as usize,
            Mode::FreeForAll => (i != self.me) as usize,
        }
    }

    /// Run for `dt` seconds of real time: the whole match on a host, our own movement on a guest.
    pub fn advance(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 0.25);
        self.time += dt;
        self.carry += dt;
        for e in &mut self.effects {
            match e {
                Effect::Tracer { age, .. } | Effect::Impact { age, .. } | Effect::Flash { age, .. } | Effect::Blast { age, .. } => *age += dt,
            }
        }
        self.effects.retain(|e| match *e {
            Effect::Tracer { age, .. } => age < TRACER_LIFE,
            Effect::Impact { age, .. } => age < IMPACT_LIFE,
            Effect::Flash { age, .. } => age < FLASH_LIFE,
            Effect::Blast { age, .. } => age < BLAST_LIFE,
        });
        self.since_hit += dt;
        self.since_kill += dt;
        self.since_hurt += dt;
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
                    self.game.controls[i] = Controls { fire: r.latest.fire || r.fired, reload: r.reload, switch: r.switch, buy: r.buy, call: r.call, ..r.latest };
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
    }

    /// Turn events into effects, recoil and the HUD's flashes.
    fn react(&mut self, events: &[Event]) {
        let me = self.me;
        // The view kicks once per call however many pellets flew.
        let mut kicked = false;
        for e in events {
            match *e {
                Event::Shot { by, from, to, hit } => {
                    if by >= self.game.fighters.len() {
                        continue;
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
                        }
                        // The tracer leaves the held gun, below and right of the eye.
                        let muzzle = from + fwd * 0.7 + right * 0.15 - Vec3::Z * 0.15;
                        self.effects.push(Effect::Tracer { from: muzzle, to, team: side, age: 0.0 });
                    } else {
                        let muzzle = f.body.pos + Vec3::Z * (f.body.height * 0.72) + fwd * 0.75 + right * 0.12;
                        self.effects.push(Effect::Flash { at: muzzle, age: 0.0 });
                        self.effects.push(Effect::Tracer { from: muzzle, to, team: side, age: 0.0 });
                    }
                    self.effects.push(Effect::Impact { at: to, blood: hit.is_some(), age: 0.0 });
                }
                Event::Hit { by, victim, head, .. } => {
                    if by == me {
                        self.since_hit = 0.0;
                        self.hit_head = head;
                    }
                    if victim == me {
                        self.since_hurt = 0.0;
                    }
                }
                Event::Kill { by, victim, head } => {
                    if by == me {
                        self.since_kill = 0.0;
                    }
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
                    self.banners.push(format!("round|{}", match winner {
                        None => "draw",
                        Some(t) if t == us => "won",
                        Some(_) => "lost",
                    }));
                }
                Event::Streak { by, kills } => {
                    if let Some(f) = self.game.fighters.get(by) {
                        self.banners.push(format!("streak|{}|{}|{}|{}", f.name, kills, self.side(by), (by == me) as u8));
                    }
                }
                Event::StrikeHit { by, at } => {
                    self.effects.push(Effect::Blast { at, age: 0.0 });
                    if by < self.game.fighters.len() {
                        self.banners.push(format!("strike|{}", self.side(by)));
                    }
                }
                Event::Bought { by, weapon } if by == me => self.banners.push(format!("bought|{}", WEAPONS[weapon].name)),
                _ => {}
            }
        }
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
        let figures = self
            .game
            .fighters
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != self.me)
            .map(|(i, f)| {
                let (clip, time, hold) = if !f.alive {
                    ("Death", f.dead_for, true)
                } else {
                    let v = f.body.vel.truncate();
                    let fwd = Vec3::new(f.body.yaw.cos(), f.body.yaw.sin(), 0.0).truncate();
                    let along = v.dot(fwd);
                    let across = v.perp_dot(fwd);
                    let firing = f.since_shot < 0.25;
                    let t = self.time + i as f32 * 0.37;
                    let low = f.body.height < 1.5;
                    // Legs and body from the Universal Animation Library; the arms are posed onto the gun after.
                    let (clip, t) = if !f.body.on_ground && f.body.moves.wall.is_none() {
                        ("Jump_Loop", t)
                    } else if v.length() < 0.6 {
                        if low { ("Crouch_Idle_Loop", t) } else if firing { ("Idle_Gun_Shoot", t) } else { ("Idle_Gun_Pointing", t) }
                    } else if low {
                        ("Crouch_Fwd_Loop", if along < -0.3 { -t } else { t })
                    } else if along.abs() >= across.abs() {
                        let clip = if v.length() > 6.5 { "Sprint_Loop" } else { "Jog_Fwd_Loop" };
                        // Backing off: the jog played in reverse.
                        (clip, if along > 0.0 { t } else { -t })
                    } else if across > 0.0 {
                        ("Run_Right", t)
                    } else {
                        ("Run_Left", t)
                    };
                    (clip, t, false)
                };
                Figure { team: self.side(i), body: i % afterglow_look::CHARACTERS.len(), at: f.body.pos, yaw: f.body.yaw, clip, time, hold, weapon: f.weapon }
            })
            .collect();
        let w = &WEAPONS[me.weapon];
        let g = me.gun();
        let zoom = if self.aiming() { w.zoom } else { 1.0 };
        // Out of sight while switching: the gun drops away and the new one comes up.
        let switching = (me.switching / afterglow_game::combat::SWITCH_TIME).clamp(0.0, 1.0);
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
            reload: if g.reloading > 0.0 { 1.0 - g.reloading / w.reload } else if switching > 0.0 { 0.5 * switching } else { 0.0 },
            // Looking down a scope hides the gun; the page draws the scope.
            no_gun: !me.alive || zoom > 2.0,
            weapon: me.weapon,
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
        }
    }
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
