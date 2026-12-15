// The page: starts the WebAssembly game on the canvas, captures the mouse and keys, and runs the frame loop.
import init, { Game } from "./pkg/afterglow_web.js";

const canvas = document.getElementById("view") as HTMLCanvasElement;
const menu = document.getElementById("menu") as HTMLDivElement;
const play = document.getElementById("play") as HTMLButtonElement;
const error = document.getElementById("error") as HTMLParagraphElement;
const readout = document.getElementById("readout") as HTMLDivElement;

/** Mouse radians per pixel. */
const SENSITIVITY = 0.0022;

const held = new Set<string>();
let turnRight = 0;
let turnUp = 0;
let playing = false;

function size(): [number, number] {
  // The look is pixel art: drawing at more than one pixel per CSS pixel only costs time.
  const scale = Math.min(window.devicePixelRatio || 1, 1.5);
  const w = Math.max(1, Math.round(canvas.clientWidth * scale));
  const h = Math.max(1, Math.round(canvas.clientHeight * scale));
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  return [w, h];
}

function axis(plus: string[], minus: string[]): number {
  return (plus.some((k) => held.has(k)) ? 1 : 0) - (minus.some((k) => held.has(k)) ? 1 : 0);
}

function showMenu(show: boolean) {
  menu.hidden = !show;
  playing = !show;
  if (show) held.clear();
}

async function start() {
  size();
  await init();
  const game = await Game.create(canvas);
  play.disabled = false;
  play.textContent = "PLAY";
  // For automated checks: the game and a way to drive it without a real mouse.
  (window as unknown as { afterglow: unknown }).afterglow = {
    game,
    backend: game.backend(),
    play: () => showMenu(false),
  };

  play.addEventListener("click", () => {
    showMenu(false);
    canvas.requestPointerLock?.()?.catch?.(() => {});
  });
  canvas.addEventListener("click", () => {
    if (playing && document.pointerLockElement !== canvas) canvas.requestPointerLock?.()?.catch?.(() => {});
  });
  document.addEventListener("pointerlockchange", () => {
    if (document.pointerLockElement !== canvas) showMenu(true);
  });
  document.addEventListener("mousemove", (e) => {
    if (document.pointerLockElement !== canvas) return;
    turnRight += e.movementX * SENSITIVITY;
    turnUp -= e.movementY * SENSITIVITY;
  });
  window.addEventListener("keydown", (e) => {
    if (!playing) return;
    held.add(e.code);
    if (e.code === "KeyR") game.respawn();
    if (e.code.startsWith("Arrow") || e.code === "Space") e.preventDefault();
  });
  window.addEventListener("keyup", (e) => held.delete(e.code));
  window.addEventListener("blur", () => held.clear());

  let last = performance.now();
  let fps = 60;
  const frame = (now: number) => {
    const dt = Math.min((now - last) / 1000, 0.1);
    last = now;
    fps += (1 / Math.max(dt, 1e-3) - fps) * 0.05;
    const forward = axis(["KeyW", "ArrowUp"], ["KeyS", "ArrowDown"]);
    const right = axis(["KeyD", "ArrowRight"], ["KeyA", "ArrowLeft"]);
    game.set_input(
      playing ? forward : 0,
      playing ? right : 0,
      held.has("Space"),
      held.has("ShiftLeft") || held.has("ShiftRight"),
      held.has("KeyC") || held.has("ControlLeft"),
      turnRight,
      turnUp,
    );
    turnRight = 0;
    turnUp = 0;
    const [w, h] = size();
    game.frame(w, h, dt);
    const s = game.status();
    readout.textContent = `${game.backend()} · ${fps.toFixed(0)} fps · ${s[3].toFixed(1)} m/s`;
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
}

start().catch((e) => {
  console.error(e);
  error.textContent = `The game could not start: ${e instanceof Error ? e.message : String(e)}`;
  play.textContent = "UNAVAILABLE";
});
