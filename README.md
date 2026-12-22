# Afterglow

An online PvP first-person shooter that runs in the browser, drawn with the pixel-art renderer from
[apex-garage](https://github.com/dev-the-dev-while-deving/apex-garage) (WebGPU, or WebGL2 where the browser has
none), copied into `vendor/`. Two teams of operatives, cyan and magenta, fight across five maps at dawn.

**Status: milestone 3.** Play against bots, or open a room and send friends its link or four-letter code (up to 8
players; bots fill the empty places). Three modes:

- **Free-for-all deathmatch**: first to 20 kills, five guns on keys 1 to 5 or the wheel.
- **Team deathmatch**: first team to 30 kills, the same five guns.
- **Rounds**: two teams, one life a round, first team to 7 rounds. Everyone starts with a Sidearm and 800 credits
  and buys guns during a 10 s buy phase (B opens the menu). Kills pay 200, a won round 3000, a lost round 1900
  plus 500 for each round lost in a row before it (up to three): a losing team catches up. Survivors keep their guns.

Eight guns: Pulse Rifle, Vector SMG, Scattergun, Rail Sniper (right-click to scope) and Sidearm in every mode, plus
Breach Rifle, Marksman DMR and Hand Cannon to buy in Rounds. Each gun has a recoil pattern that is the same every
spray (so it can be learned), costs accuracy when moving or in the air, pays double or more for headshots, and
the rifles, DMR and sniper shoot through thin cover for half damage.

Movement: sprint, crouch, jump, slide (crouch at a sprint), mantle (hold jump at a ledge up to 2.1 m) and a short
wall-run (sprint-jump alongside a wall; jump again to kick off it).

Kill streaks, counted in one life, in every mode: 3 kills put up a recon drone that shows every enemy on the radar
for 20 s; 5 earn a sun-strike, called with F where the crosshair points, which lands 2.5 s later on everyone of
the other side under open sky nearby.

Four player characters (Quaternius modular Swat, Soldier, Spacesuit and SciFi) in team colours, animated with the
Cyberpunk Kit's clips and holding their guns in both hands.

Rooms are peer to peer: the host's browser runs the match and sends it to the guests about 20 times a second over
WebRTC data channels (PeerJS; its public broker only introduces the browsers). Guests move their own fighter at
once and are corrected if the host disagrees by more than a metre. The room ends if the host leaves.

## Layout

- `crates/game`: the simulation: movement and collision; in `combat.rs` the guns, health, bots and both modes; in
  `net.rs` the snapshots a host sends.
- `crates/look`: what the game draws: the map, the operatives and guns (loaded from glTF), the camera, the dawn look.
- `crates/web`: the WebAssembly entry point that draws into a canvas.
- `web/`: the page (TypeScript), the build script and a headless-browser smoke test.
- `vendor/`: the renderer (`apex-render`) and the data crate it builds on (`apex-spec`), copied from apex-garage.
- `assets/models/`: Quaternius CC0 models; see `assets/LICENSES.md`.

## Build and run

```sh
bash web/vercel-install.sh   # once: wasm target, wasm-bindgen, wasm-opt, esbuild
bash web/build.sh            # builds web/dist
npx serve web/dist           # or any static file server
```

Tests: `cargo test` for the Rust crates; after a build, `node web/test/smoke.mjs` starts the game in headless
Chromium (walks, shoots, changes guns) and `node web/test/rooms.mjs` plays a host and a guest in two pages joined
through a local PeerJS broker.

Stills of the look without a browser (needs a GPU or lavapipe, `apt install mesa-vulkan-drivers`):

```sh
cargo run --release -p afterglow-look --example shots -- target/shots
```

## Deploy

`vercel.json` builds and serves `web/dist` on Vercel: import the repository as a project and it deploys as is.
