# Afterglow

An online PvP first-person shooter that runs in the browser, drawn with
[apex-garage](https://github.com/dev-the-dev-while-deving/apex-garage)'s pixel-art renderer (WebGPU, or WebGL2 where
the browser has none). Two teams of operatives, cyan and magenta, fight over Neon Avenue at dawn.

**Status: milestone 0, "walk the street".** You can walk, sprint, jump and crouch down Neon Avenue with full
collision, among animated operatives from both teams. Matches, shooting and the match server come in the next
milestones.

## Layout

- `crates/game`: the simulation shared by browser and (soon) server: player movement and collision.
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

Tests: `cargo test` for the Rust crates, and `node web/test/smoke.mjs` (after a build) to start the game in headless
Chromium and walk down the street.

Stills of the look without a browser (needs a GPU or lavapipe, `apt install mesa-vulkan-drivers`):

```sh
cargo run --release -p afterglow-look --example shots -- target/shots
```

## Deploy

`vercel.json` builds and serves `web/dist` on Vercel: import the repository as a project and it deploys as is.
