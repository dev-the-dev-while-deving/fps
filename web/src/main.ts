// The page: starts the WebAssembly game on the canvas, captures the mouse and keys, and runs the frame loop.
import init, { Game } from "./pkg/afterglow_web.js";

const canvas = document.getElementById("view") as HTMLCanvasElement;
const menu = document.getElementById("menu") as HTMLDivElement;
const play = document.getElementById("play") as HTMLButtonElement;
const error = document.getElementById("error") as HTMLParagraphElement;
const readout = document.getElementById("readout") as HTMLDivElement;
const $ = (sel: string) => document.querySelector(sel) as HTMLElement;
const hud = $("#hud");
const hitmark = $("#hitmark");
const hurt = $("#hurt");
const feed = $("#feed");
const board = $("#board");
const banner = $("#banner");

/** Mouse radians per pixel. */
const SENSITIVITY = 0.0022;

const held = new Set<string>();
let turnRight = 0;
let turnUp = 0;
let playing = false;
let firing = false;
let reloadPressed = false;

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
  hud.hidden = show;
  playing = !show;
  if (show) {
    held.clear();
    firing = false;
  }
}

function esc(s: string): string {
  return s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c] as string);
}

/** Draw the HUD from the game's numbers (see Game.hud in crates/web). */
function drawHud(game: Game) {
  const h = game.hud();
  const [health, ammo, mag, reload, us, them, to, , , sinceHit, head, sinceKill, sinceHurt, respawn, winner, nextIn] = h;
  ($("#score .us")).textContent = String(us);
  ($("#score .them")).textContent = String(them);
  ($("#score .to")).textContent = `/ ${to}`;
  ($("#health .fill")).style.width = `${health}%`;
  ($("#health .num")).textContent = String(Math.ceil(health));
  $("#health").classList.toggle("low", health < 35);
  ($("#ammo .num")).textContent = String(ammo);
  ($("#ammo .mag")).textContent = `/ ${mag}`;
  $("#ammo").classList.toggle("empty", ammo === 0);
  ($("#ammo .reload")).style.width = reload > 0 ? `${reload * 100}%` : "0";
  hitmark.style.opacity = String(Math.max(0, 1 - sinceHit / 0.18));
  hitmark.classList.toggle("head", head > 0);
  hitmark.classList.toggle("kill", sinceKill < 0.3);
  hurt.style.opacity = String(Math.max(0, 0.7 - sinceHurt * 1.4));
  if (winner >= 0) {
    banner.innerHTML = `${winner === 0 ? "VICTORY" : "DEFEAT"}<small>Next match in ${Math.ceil(nextIn)}</small>`;
    banner.style.color = winner === 0 ? "var(--cyan)" : "var(--magenta)";
  } else if (respawn > 0) {
    banner.innerHTML = `ELIMINATED<small>Back in ${Math.ceil(respawn)}</small>`;
    banner.style.color = "var(--magenta)";
  } else {
    banner.textContent = "";
  }
  for (const line of game.take_feed().split("\n").filter(Boolean)) {
    const [killer, victim, kt, vt, hs] = line.split("|");
    const row = document.createElement("div");
    row.innerHTML = `<span class="t${kt}">${esc(killer)}</span> ${hs === "1" ? '<span class="hs">HEADSHOT</span>' : "&#x2192;"} <span class="t${vt}">${esc(victim)}</span>`;
    feed.prepend(row);
    while (feed.children.length > 6) feed.lastElementChild?.remove();
    setTimeout(() => row.remove(), 5000);
  }
  board.hidden = !held.has("Tab") && winner < 0;
  if (!board.hidden) {
    const rows = game
      .scoreboard()
      .split("\n")
      .map((l) => l.split("|"))
      .sort((a, b) => Number(a[1]) - Number(b[1]) || Number(b[2]) - Number(a[2]));
    board.innerHTML =
      "<table><tr><td></td><td class=n>K</td><td class=n>D</td></tr>" +
      rows
        .map(
          ([name, team, k, d, alive]) =>
            `<tr class="t${team}${alive === "1" ? "" : " dead"}${name === "You" ? " me" : ""}"><td>${esc(name)}</td><td class=n>${k}</td><td class=n>${d}</td></tr>`,
        )
        .join("") +
      "</table>";
  }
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
    // Hold or release the trigger without a mouse (automated checks).
    trigger: (on: boolean) => {
      firing = on;
    },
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
    if (e.code === "KeyR") reloadPressed = true;
    if (e.code.startsWith("Arrow") || e.code === "Space" || e.code === "Tab") e.preventDefault();
  });
  canvas.addEventListener("mousedown", (e) => {
    if (playing && e.button === 0 && document.pointerLockElement === canvas) firing = true;
  });
  window.addEventListener("mouseup", (e) => {
    if (e.button === 0) firing = false;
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
      playing && firing,
      playing && reloadPressed,
    );
    turnRight = 0;
    turnUp = 0;
    reloadPressed = false;
    const [w, h] = size();
    game.frame(w, h, dt);
    readout.textContent = `${game.backend()} · ${fps.toFixed(0)} fps`;
    if (playing) drawHud(game);
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
}

start().catch((e) => {
  console.error(e);
  error.textContent = `The game could not start: ${e instanceof Error ? e.message : String(e)}`;
  play.textContent = "UNAVAILABLE";
});
