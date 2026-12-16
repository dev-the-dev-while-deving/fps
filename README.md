# Afterglow

An online PvP first-person shooter that runs in the browser, drawn with
[apex-garage](https://github.com/dev-the-dev-while-deving/apex-garage)'s pixel-art renderer (WebGPU, or WebGL2 where
the browser has none). Two teams of operatives, cyan and magenta, fight over Neon Avenue at dawn.

**Status: milestone 2, rooms.** Play against bots, or open a room and send friends its link or four-letter code (up
to 8 players; bots fill the empty places). Free-for-all deathmatch (first to 20) or team deathmatch (first team to
30). Five guns on keys 1 to 5 or the wheel: Pulse Rifle, Vector SMG, Scattergun, Rail Sniper (right-click to scope)
and Sidearm. Five dawn maps: Neon Avenue, Freight Yard, Plaza, Underpass and Rooftops. Four player characters (Quaternius
modular Swat, Soldier, Spacesuit and SciFi) in team colours, animated with the Cyberpunk Kit's clips.

Rooms are peer to peer: the host's browser runs the match and sends it to the guests about 20 times a second over
WebRTC data channels (PeerJS; its public broker only introduces the browsers). Guests move their own fighter at
once and are corrected if the host disagrees by more than a metre. The room ends if the host leaves.

## Layout

- `crates/game`: the simulation: movement and collision; in `combat.rs` the guns, health, bots and both modes; in
  `net.rs` the snapshots a host sends.
- `crates/look`: what the game draws: the map, the operatives and guns (loaded from glTF), the camera, the dawn look.
- `crates/web`: the WebAssembly entry point that draws into a canvas.
- `web/`: the page (TypeScript), the build script and a headless-browser smoke test.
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
