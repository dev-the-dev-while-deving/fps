// The page: starts the WebAssembly game on the canvas, runs the menus and rooms, captures the mouse and keys, and
// runs the frame loop.
import init, { Game } from "./pkg/afterglow_web.js";
import * as audio from "./audio";
import { cleanCode, GuestRoom, HostRoom, MAX_PLAYERS, QUICK_SLOTS, RoomError, type Member, type Msg } from "./room";

const $ = <T extends HTMLElement = HTMLElement>(sel: string) => document.querySelector(sel) as T;
const canvas = $<HTMLCanvasElement>("#view");
const menu = $("#menu");
const error = $("#error");
const readout = $("#readout");
const hud = $("#hud");
const hitmark = $("#hitmark");
const hurt = $("#hurt");
const feed = $("#feed");
const board = $("#board");
const banner = $("#banner");
const scope = $("#scope");
const crosshair = $("#crosshair");
const optic = $("#optic");
const damage = $("#damage");
const radar = $<HTMLCanvasElement>("#radar");
const notice = $("#notice");
const buyMenu = $("#buy");
const nameInput = $<HTMLInputElement>("#name");
const modeSelect = $<HTMLSelectElement>("#mode");
const mapSelect = $<HTMLSelectElement>("#map");
const codeInput = $<HTMLInputElement>("#code");
const modePick = $<HTMLButtonElement>("#mode-pick");
const mapPick = $<HTMLButtonElement>("#map-pick");
const sensInput = $<HTMLInputElement>("#sens");
const buttons = {
  play: $<HTMLButtonElement>("#play"),
  quick: $<HTMLButtonElement>("#quick"),
  create: $<HTMLButtonElement>("#create"),
  join: $<HTMLButtonElement>("#join"),
  start: $<HTMLButtonElement>("#start"),
  resume: $<HTMLButtonElement>("#resume"),
  leave: $<HTMLButtonElement>("#leave"),
  back: $<HTMLButtonElement>("#back"),
  quit: $<HTMLButtonElement>("#quit"),
};

/** Mouse radians per pixel at sensitivity 1 (divided by the zoom when aiming). */
const SENSITIVITY = 0.0022;
let sensitivity = Number(localStorage.getItem("afterglow-sens")) || 1;
/** How often the host sends the match to guests, ms. */
const SNAPSHOT_MS = 50;

const held = new Set<string>();
let turnRight = 0;
let turnUp = 0;
let playing = false;
let firing = false;
let clicked = false;
let aiming = false;
let reloadPressed = false;
let slot = 0;

let host: HostRoom | undefined;
let guest: GuestRoom | undefined;
/** Whether a room's match is running (for a guest: the host has started it). */
let started = false;
let lobbyState = { players: [] as string[], map: "neon", mode: "ffa" };
let maps: [string, string][] = [];
let weapons: string[] = [];
/** Each gun's price and whether it is a pistol (see Game.weapons). */
let prices: number[] = [];
/** The buy menu's guns in key order (1, 2, ...): pistol, SMG, shotgun, rifles, DMR, sniper. */
const BUY_ORDER = [7, 1, 2, 0, 5, 6, 3];
const KINDS: Record<number, string> = { 0: "rifle", 1: "smg", 2: "shotgun", 3: "sniper", 4: "pistol", 5: "rifle", 6: "dmr", 7: "pistol" };
let buyOpen = false;
let phaseWas = -1;
let pendingBuy = 0;
let callStrike = false;
let noticeUntil = 0;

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

function esc(s: string): string {
  return s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c] as string);
}

function myName(): string {
  return nameInput.value.trim().slice(0, 16) || "Player";
}

type Tab = "play" | "loadout" | "operatives" | "career";
const TABS: Tab[] = ["play", "loadout", "operatives", "career"];

/** Show the menu: the home screen (with the room, if in one) or the pause card over the match. */
function showMenu(section: "home" | "lobby" | "paused") {
  const paused = section === "paused";
  $("#paused").hidden = !paused;
  menu.classList.toggle("hero", !paused);
  showTab("play", paused);
  menu.hidden = false;
  hud.hidden = true;
  scope.hidden = true;
  playing = false;
  held.clear();
  firing = aiming = false;
  drawLobby();
}

function showTab(tab: Tab, none = false) {
  $("#home").hidden = none || tab !== "play";
  for (const t of TABS.slice(1)) $(`#${t}`).hidden = none || t !== tab;
  document.querySelectorAll<HTMLButtonElement>(".tab").forEach((b) => b.classList.toggle("on", b.dataset.tab === tab));
  menu.dataset.tab = none ? "" : tab;
  if (tab === "career") drawCareer();
}

const MODES: Record<string, [string, string]> = {
  breach: ["Breach", "5v5 · plant or defuse · 2 sites"],
  rounds: ["Rounds", "5v5 · one life · buy guns"],
  tdm: ["Team deathmatch", "5v5 · respawns · to 30"],
  ffa: ["Free-for-all", "Up to 8 · to 20 kills"],
};
const MAP_NOTES: Record<string, string> = {
  terminal: "Built for Breach, 3 lanes", neon: "Street, long lanes", freight: "Containers, close", plaza: "Open square, cover", underpass: "Tunnels, tight", rooftops: "Heights, jumps",
};

function setGo(b: HTMLButtonElement, title: string, sub = "") {
  b.innerHTML = `<b>${esc(title)}</b><span>${esc(sub)}</span>`;
}

/** Career numbers kept in this browser. */
type Career = { matches: number; wins: number; kills: number; deaths: number };
function career(): Career {
  try {
    return { matches: 0, wins: 0, kills: 0, deaths: 0, ...JSON.parse(localStorage.getItem("afterglow-career") || "{}") };
  } catch {
    return { matches: 0, wins: 0, kills: 0, deaths: 0 };
  }
}
function xpOf(c: Career): number {
  return c.kills * 25 + c.matches * 50 + c.wins * 100;
}
const XP_PER_LEVEL = 500;
function drawProfile() {
  const xp = xpOf(career());
  $("#level").textContent = String(1 + Math.floor(xp / XP_PER_LEVEL));
  $("#xp").style.width = `${((xp % XP_PER_LEVEL) / XP_PER_LEVEL) * 100}%`;
  $("#badge").textContent = myName().slice(0, 1).toUpperCase();
}
function drawCareer() {
  const c = career();
  const kd = c.deaths ? (c.kills / c.deaths).toFixed(2) : c.kills.toFixed(2);
  const rate = c.matches ? `${Math.round((c.wins / c.matches) * 100)}%` : "–";
  const level = 1 + Math.floor(xpOf(c) / XP_PER_LEVEL);
  $("#stats").innerHTML = [
    ["Level", String(level)], ["Matches", String(c.matches)], ["Wins", String(c.wins)], ["Win rate", rate],
    ["Kills", String(c.kills)], ["Deaths", String(c.deaths)], ["K/D", kd],
  ].map(([k, v]) => `<div class="card"><small>${k}</small><b>${v}</b></div>`).join("");
}
/** Whether the match now on has been counted in the career yet. */
let counted = true;

/** Into the match: hide the menu and capture the mouse. */
function enterPlay(lock = true) {
  menu.hidden = true;
  hud.hidden = false;
  playing = true;
  error.textContent = "";
  if (lock) canvas.requestPointerLock?.()?.catch?.(() => {});
}

/** Esc, or the mouse let go: the menu that fits where we are. */
function pause() {
  if (!playing) return;
  showMenu(host || guest ? "lobby" : "paused");
}

/** The home screen's party strip, buttons and pickers, for where we are (alone, hosting or a guest). */
function drawLobby() {
  const code = host?.code ?? guest?.code ?? "";
  const inRoom = !!(host || guest);
  const isHost = !!host;
  $<HTMLInputElement>("#link").value = code ? `${location.origin}${location.pathname}?room=${code}` : "";
  const players = host ? [myName(), ...host.members.map((m) => m.name)] : guest ? lobbyState.players : [myName()];
  const meAt = guest ? players.indexOf(myName()) : 0;
  const shown = players.slice(0, 4).map((p, i) =>
    `<li class="${i === meAt ? "you" : "on"}"><b>${esc(p)}</b><small>${i === meAt ? "You" : ""}${inRoom && i === 0 ? (i === meAt ? " · host" : "Host") : ""}</small></li>`);
  const extra = players.length - 4;
  if (extra > 0) shown[3] = `<li class="on"><b>+${extra + 1} more</b><small>in the room</small></li>`;
  for (let i = shown.length; i < 4; i++) shown.push(`<li class="bots" data-invite><b>+ INVITE</b><small>Bot until filled</small></li>`);
  $("#players").innerHTML = shown.join("");
  $("#party-count").textContent = `PARTY ${players.length}/${MAX_PLAYERS}`;
  $("#room-line").textContent = code ? `ROOM ${code} · COPY LINK` : "";
  codeInput.hidden = buttons.join.hidden = buttons.create.hidden = inRoom;
  buttons.leave.hidden = !inRoom;
  buttons.leave.textContent = isHost ? "Close room" : "Leave room";
  buttons.play.hidden = buttons.quick.hidden = inRoom;
  buttons.start.hidden = !isHost;
  buttons.resume.hidden = !(inRoom && started);
  const mode = guest ? lobbyState.mode : modeSelect.value;
  const map = guest ? lobbyState.map : mapSelect.value;
  const mapName = maps.find(([m]) => m === map)?.[1] ?? map;
  const [modeName, modeNote] = MODES[mode] ?? [mode, ""];
  modePick.querySelector("b")!.textContent = modeName;
  modePick.querySelector("span")!.textContent = modeNote;
  mapPick.querySelector("b")!.textContent = mapName;
  mapPick.querySelector("span")!.textContent = MAP_NOTES[map] ?? "";
  modePick.disabled = mapPick.disabled = !!guest;
  const what = `${modeName} on ${mapName}`;
  if (!buttons.play.disabled) setGo(buttons.play, "PLAY VS BOTS", what);
  setGo(buttons.start, started ? "RESTART" : "START MATCH", what);
  setGo(buttons.resume, isHost ? "BACK TO THE MATCH" : "PLAY", "");
  $("#lobby-hint").textContent = isHost
    ? "Send friends the room link. Start when everyone is in; people can also join mid-match."
    : guest
      ? started ? "The match is on." : `Waiting for the host to start ${what}.`
      : "";
  drawProfile();
}

/** Step a hidden select to its next option, as the pickers do. */
function cycle(sel: HTMLSelectElement) {
  sel.selectedIndex = (sel.selectedIndex + 1) % sel.options.length;
  sel.dispatchEvent(new Event("change"));
  drawLobby();
}

async function copyLink() {
  const link = $<HTMLInputElement>("#link").value;
  if (!link) return;
  const line = $("#room-line");
  try {
    await navigator.clipboard.writeText(link);
    line.textContent = "LINK COPIED";
  } catch {
    line.textContent = link;
  }
  setTimeout(drawLobby, 1600);
}

function setBusy(busy: boolean) {
  for (const b of [buttons.play, buttons.create, buttons.join, buttons.quick]) b.disabled = busy;
}

/** Back to a match against bots behind the menu, out of any room. */
function leaveRoom(game: Game, why = "") {
  host?.close();
  guest?.end("");
  host = guest = undefined;
  started = false;
  quick = false;
  game.start(mapSelect.value, modeSelect.value, myName(), Math.random() * 1e9, 0, true); counted = false;
  showMenu("home");
  error.textContent = why;
  history.replaceState(null, "", location.pathname + location.search.replace(/([?&])room=[^&]*&?/, "$1").replace(/[?&]$/, ""));
}

function hostLobbyMessage(): Msg {
  return { t: "lobby", players: [myName(), ...(host?.members.map((m) => m.name) ?? [])], map: mapSelect.value, mode: modeSelect.value, started };
}

async function createRoom(game: Game, fixed?: string): Promise<boolean> {
  setBusy(true);
  error.textContent = "Opening a room...";
  try {
    host = await HostRoom.open(4, fixed);
  } catch (e) {
    setBusy(false);
    if (fixed) throw e;
    error.textContent = `Could not open a room: ${e instanceof Error ? e.message : e}`;
    return false;
  }
  setBusy(false);
  error.textContent = "";
  started = false;
  const room = host;
  room.onChange = () => {
    if (host !== room) return;
    room.broadcast(hostLobbyMessage());
    if (!menu.hidden) drawLobby();
  };
  room.onJoin = (m: Member) => {
    if (!started) return;
    const i = game.join(m.name);
    if (i < 0) {
      room.send(m, { t: "full" });
      return;
    }
    m.fighter = i;
    room.send(m, { t: "start", map: mapSelect.value, mode: modeSelect.value, seed: 1, me: i, people: [] });
  };
  room.onLeave = (m: Member) => {
    if (started && m.fighter >= 0) game.leave(m.fighter);
  };
  room.onControls = (i, json) => game.set_remote(i, json);
  history.replaceState(null, "", `?room=${room.code}`);
  if (!fixed) showMenu("lobby");
  return true;
}

/** Quick Play: into a public Breach match. Join the first public room with space; if none, open one and start
 *  at once against bots, so the next person to press Quick Play takes a bot's place. */
let quick = false;
async function quickPlay(game: Game) {
  if (host || guest) leaveRoom(game);
  quick = true;
  setBusy(true);
  for (const slot of QUICK_SLOTS) {
    error.textContent = "Finding a match...";
    const joined = await joinRoom(game, slot, true);
    if (joined === "ok") return;
    if (joined === "missing") {
      try {
        await createRoom(game, slot);
      } catch (e) {
        // Someone opened it a moment ago: join it instead.
        if (e instanceof RoomError && e.why === "taken" && (await joinRoom(game, slot, true)) === "ok") return;
        continue;
      }
      modeSelect.value = "breach";
      mapSelect.value = "terminal";
      error.textContent = "";
      startRoomMatch(game);
      say("QUICK PLAY\nPlayers who join take a bot's place", 3500);
      return;
    }
  }
  quick = false;
  setBusy(false);
  error.textContent = "Could not reach Quick Play just now. Try again, or invite friends with a room code.";
}

/** Host: start (or restart) the match for everyone in the room. */
function startRoomMatch(game: Game) {
  if (!host) return;
  const people = [myName(), ...host.members.map((m) => m.name)];
  const seed = Math.floor(Math.random() * 1e9);
  started = true;
  game.start(mapSelect.value, modeSelect.value, people.join("\n"), seed, 0, true); counted = false;
  host.members.forEach((m, i) => {
    m.fighter = i + 1;
    host!.send(m, { t: "start", map: mapSelect.value, mode: modeSelect.value, seed, me: i + 1, people });
  });
  host.broadcast(hostLobbyMessage());
  enterPlay();
}

async function joinRoom(game: Game, code: string, quiet = false): Promise<"ok" | "missing" | "failed"> {
  code = cleanCode(code);
  if (code.length !== 4) {
    error.textContent = "A room code is four letters.";
    return "failed";
  }
  setBusy(true);
  if (!quiet) error.textContent = `Joining room ${code}...`;
  if (!quiet) quick = false;
  let room: GuestRoom;
  try {
    room = await GuestRoom.join(code, myName(), quiet ? 8000 : 20000);
  } catch (e) {
    setBusy(false);
    if (!quiet) error.textContent = e instanceof Error ? e.message : String(e);
    return e instanceof RoomError && e.why === "missing" ? "missing" : "failed";
  }
  setBusy(false);
  error.textContent = "";
  guest = room;
  started = false;
  room.onMessage = (m) => {
    if (guest !== room) return;
    switch (m.t) {
      case "lobby":
        lobbyState = { players: m.players, map: m.map, mode: m.mode };
        if (!menu.hidden) drawLobby();
        break;
      case "start":
        game.start(m.map, m.mode, m.people.join("\n"), m.seed, m.me, false); counted = false;
        lobbyState.map = m.map;
        lobbyState.mode = m.mode;
        started = true;
        if (!menu.hidden) drawLobby();
        break;
      case "snap":
        if (started) game.apply(m.s);
        break;
      case "full":
        if (quick) {
          // Full: find another.
          guest?.end("");
          guest = undefined;
          void quickPlayFrom(game, code);
        } else leaveRoom(game, "That room is full.");
        break;
    }
  };
  room.onClose = (why) => {
    if (guest !== room) return;
    if (quick) {
      // The host left: find (or open) another public match.
      leaveRoom(game, "");
      say("HOST LEFT\nFinding another match...", 3000);
      setTimeout(() => void quickPlay(game), 2500);
    } else leaveRoom(game, why);
  };
  history.replaceState(null, "", `?room=${code}`);
  if (quick) {
    error.textContent = "";
    enterPlay();
  } else showMenu("lobby");
  return "ok";
}

/** Quick Play again, skipping the slots up to and including `full`. */
async function quickPlayFrom(game: Game, full: string) {
  const rest = QUICK_SLOTS.slice(QUICK_SLOTS.indexOf(full) + 1);
  for (const slot of rest) {
    const joined = await joinRoom(game, slot, true);
    if (joined === "ok") return;
    if (joined === "missing") break;
  }
  void quickPlay(game);
}

function say(text: string, ms = 2500) {
  notice.textContent = text;
  notice.style.opacity = "1";
  noticeUntil = performance.now() + ms;
}

function clock(s: number): string {
  const t = Math.ceil(s);
  return `${Math.floor(t / 60)}:${String(t % 60).padStart(2, "0")}`;
}

/** The radar: us in the middle facing up, our side in cyan, theirs in magenta while a drone is up or they fire. */
function drawRadar(game: Game) {
  const c = radar.getContext("2d");
  if (!c) return;
  const r = radar.width / 2;
  const range = 45;
  c.clearRect(0, 0, radar.width, radar.height);
  c.fillStyle = "#0d0f1aaa";
  c.strokeStyle = "#ffffff33";
  c.beginPath();
  c.arc(r, r, r - 1, 0, Math.PI * 2);
  c.fill();
  c.stroke();
  c.beginPath();
  c.arc(r, r, (r - 1) / 2, 0, Math.PI * 2);
  c.stroke();
  const dots = game.radar();
  for (let i = 0; i + 2 < dots.length; i += 3) {
    const [ahead, right, kind] = [dots[i], dots[i + 1], dots[i + 2]];
    let x = right / range;
    let y = -ahead / range;
    const d = Math.hypot(x, y);
    if (d > 0.95) {
      x *= 0.95 / d;
      y *= 0.95 / d;
    }
    c.fillStyle = kind === 0 ? "#2ad8ff" : kind === 1 ? "#ff3fa6" : "#ffb070";
    c.beginPath();
    c.arc(r + x * r, r + y * r, kind === 2 ? 6 : 3.5, 0, Math.PI * 2);
    if (kind === 2) {
      c.strokeStyle = "#ffb070";
      c.stroke();
    } else c.fill();
  }
  c.fillStyle = "#fff";
  c.beginPath();
  c.moveTo(r, r - 6);
  c.lineTo(r - 4, r + 4);
  c.lineTo(r + 4, r + 4);
  c.fill();
}

function drawBuy(game: Game, credits: number, slots: number[], left: number) {
  buyMenu.querySelector(".credits")!.textContent = `¤ ${credits}`;
  buyMenu.querySelector(".left")!.textContent = `${Math.ceil(left)}s`;
  buyMenu.querySelector(".guns")!.innerHTML = BUY_ORDER.map((w, k) => {
    const owned = slots.includes(w);
    const dear = !owned && prices[w] > credits;
    return `<li class="${owned ? "owned" : ""}${dear ? " dear" : ""}"><span class="key">${k + 1}</span><span>${esc(weapons[w] ?? "")}</span><span class="kind">${KINDS[w]}</span><span>${owned ? "owned" : `¤ ${prices[w]}`}</span></li>`;
  }).join("");
}

function takeBanners(game: Game) {
  for (const line of game.take_banners().split("\n").filter(Boolean)) {
    const [kind, a, b, c, d] = line.split("|");
    if (kind === "buy") {
      buyOpen = true;
      say("BUY PHASE\nPress B to open or close the buy menu", 3000);
    } else if (kind === "fight") {
      buyOpen = false;
      say("FIGHT", 1500);
      audio.sting("fight");
    } else if (kind === "round") {
      say(a === "won" ? "ROUND WON" : a === "lost" ? "ROUND LOST" : "ROUND DRAWN", 3000);
      if (a !== "draw") audio.sting(a === "won" ? "won" : "lost");
    }
    else if (kind === "streak") {
      const drone = b === "3";
      if (d === "1") say(drone ? "RECON DRONE UP\nEvery enemy is on your radar" : "SUN-STRIKE READY\nAim at the ground and press F", 3500);
      else say(`${a.toUpperCase()} ${drone ? "PUT UP A RECON DRONE" : "EARNED A SUN-STRIKE"}`, 2500);
      notice.style.color = c === "0" ? "var(--cyan)" : "var(--magenta)";
      setTimeout(() => (notice.style.color = ""), 3500);
    } else if (kind === "bought") say(`Bought ${a}`, 1200);
    else if (kind === "charge") say(a.toUpperCase(), 1800);
    else if (kind === "ult") say(`${c === "0" ? "" : "ENEMY "}${b.toUpperCase()}\n${a}`, 2200);
    else if (kind === "planted") {
      say(`CHARGE PLANTED ON ${a}\n${b === "0" ? "Defend it until it blows" : "Find it and hold F to defuse"}`, 3000);
      audio.sting(b === "0" ? "fight" : "lost");
    } else if (kind === "defused") say(a === "0" ? "CHARGE DEFUSED" : "THEY DEFUSED THE CHARGE", 2500);
  }
}

/** Where a point in the world lands on the screen (pixels), or null when it is behind the camera. */
function project(cam: number[], x: number, y: number, z: number, w: number, h: number): [number, number] | null {
  const [ex, ey, ez, yaw, pitch, fov] = cam;
  const [dx, dy, dz] = [x - ex, y - ey, z - ez];
  const [cy, sy, cp, sp] = [Math.cos(yaw), Math.sin(yaw), Math.cos(pitch), Math.sin(pitch)];
  // Camera axes: forward, right, up.
  const f = [cy * cp, sy * cp, sp];
  const r = [sy, -cy, 0];
  const u = [-cy * sp, -sy * sp, cp];
  const zf = dx * f[0] + dy * f[1] + dz * f[2];
  if (zf < 0.1) return null;
  const xr = dx * r[0] + dy * r[1];
  const yu = dx * u[0] + dy * u[1] + dz * u[2];
  const k = h / 2 / Math.tan((fov * Math.PI) / 360);
  return [w / 2 + (xr / zf) * k, h / 2 - (yu / zf) * k];
}

/** Breach operatives: "name|role|Z|charges|V|charges|ultimate" each. */
let ops: string[][] = [];
let myOp = Number(localStorage.getItem("afterglow-op") ?? "0") || 0;
function chooseOp(game: Game, k: number) {
  myOp = ((k % ops.length) + ops.length) % ops.length;
  localStorage.setItem("afterglow-op", String(myOp));
  game.set_operative(myOp);
  drawOps(game);
}
function drawOps(game: Game) {
  if (!ops.length) ops = Game.operatives().split("\n").map((l) => l.split("|"));
  $("#ops").innerHTML = ops
    .map(([name, role, z, zc, v, vc, x], i) =>
      `<button class="card op${i === myOp ? " on" : ""}" data-op="${i}"><span class="tag">${esc(role.toUpperCase())}</span><b>${esc(name)}</b>` +
      `<small><kbd>Z</kbd> ${esc(z)}${Number(zc) > 1 ? ` ×${zc}` : ""} · <kbd>V</kbd> ${esc(v)}${Number(vc) > 1 ? ` ×${vc}` : ""}</small>` +
      `<small><kbd>X</kbd> ${esc(x)} (ultimate)</small></button>`,
    )
    .join("");
  game.set_operative(myOp);
}

/** Breach: the ability bar, being blinded, and standing in smoke. */
function drawKit(game: Game, breach: boolean) {
  $("#kit").hidden = !breach;
  const k = Array.from(game.kit());
  const [op, z, v, ult, cost, blind] = k;
  $("#blind").style.opacity = breach ? String(Math.min(1, blind / 1.2)) : "0";
  if (!breach || !ops[op]) return;
  const o = ops[op];
  const pips = (n: number) => "●".repeat(n) || "○";
  $("#kit .op").textContent = o[0];
  $("#kit .z").innerHTML = `<kbd>Z</kbd>${esc(o[2])} <i>${pips(z)}</i>`;
  $("#kit .v").innerHTML = `<kbd>V</kbd>${esc(o[4])} <i>${pips(v)}</i>`;
  $("#kit .z").classList.toggle("spent", z === 0);
  $("#kit .v").classList.toggle("spent", v === 0);
  const ready = ult >= cost;
  $("#kit .x").innerHTML = `<kbd>X</kbd>${esc(o[6])} <i>${ready ? "READY" : `${ult}/${cost}`}</i>`;
  $("#kit .x").classList.toggle("ready", ready);
}

/** Breach: who we are this round, the charge, the plant/defuse bar, prompts and the site and charge markers. */
/** Damage numbers rising over whoever you hit: white, gold for a headshot, fading out. */
function drawNumbers(game: Game) {
  const box = $("#numbers");
  const lines = game.numbers().split("\n").filter(Boolean);
  while (box.children.length < lines.length) box.appendChild(document.createElement("div"));
  const cam = Array.from(game.camera());
  const [w, h] = [innerWidth, innerHeight];
  Array.from(box.children as HTMLCollectionOf<HTMLElement>).forEach((el, i) => {
    const l = lines[i]?.split("|").map(Number);
    const at = l && project(cam, l[0], l[1], l[2], w, h);
    el.hidden = !at;
    if (!l || !at) return;
    el.textContent = String(l[3]);
    el.className = l[4] ? "num head" : "num";
    el.style.transform = `translate(${at[0].toFixed(0)}px, ${at[1].toFixed(0)}px) scale(${(l[5] < 0.08 ? 1.35 : 1).toFixed(2)})`;
    el.style.opacity = String(Math.min(1, (0.9 - l[5]) / 0.3));
  });
}

function drawBreach(game: Game) {
  const b = Array.from(game.breach());
  const on = b[0] === 1;
  $("#objective").hidden = !on;
  const marks = document.querySelectorAll<HTMLElement>(".mark");
  if (!on) {
    marks.forEach((m) => (m.hidden = true));
    $("#progress").hidden = $("#prompt").hidden = true;
    return;
  }
  const [, attacking, state, cx, cy, cz, left, progress, kind, carrying, onSite, canDefuse, ax, ay, bx, by, , site] = b;
  $("#objective .side").textContent = attacking ? "ATTACK" : "DEFEND";
  $("#objective").classList.toggle("attack", attacking === 1);
  const siteName = site === 0 ? "A" : "B";
  $("#objective .state").textContent =
    state === 3 ? `Charge on ${siteName} · ${left.toFixed(left < 10 ? 1 : 0)}s` : state === 2 ? "Charge dropped" : state === 1 ? (carrying ? "You carry the charge" : attacking ? "Escort the charge" : "Hold the sites") : "";
  $("#objective").classList.toggle("planted", state === 3);
  $("#progress").hidden = kind === 0;
  if (kind !== 0) {
    $("#progress .what").textContent = kind === 1 ? "PLANTING" : "DEFUSING";
    $("#progress .fill").style.width = `${Math.min(100, progress * 100)}%`;
  }
  const prompt = carrying && onSite >= 0 && kind === 0 ? "Hold F to plant" : canDefuse && kind === 0 ? "Hold F to defuse" : carrying ? "Take the charge to site A or B" : "";
  $("#prompt").textContent = prompt;
  $("#prompt").hidden = !prompt;
  const cam = Array.from(game.camera());
  const [w, h] = [innerWidth, innerHeight];
  const place = (el: HTMLElement, x: number, y: number, z: number, text: string) => {
    const p = project(cam, x, y, z, w, h);
    el.hidden = !p;
    if (!p) return;
    // Keep markers on screen at the edges.
    const px = Math.min(w - 30, Math.max(30, p[0]));
    const py = Math.min(h - 40, Math.max(40, p[1]));
    el.style.transform = `translate(${px}px, ${py}px)`;
    const d = Math.hypot(x - cam[0], y - cam[1]);
    (el.querySelector("small") as HTMLElement).textContent = text || `${Math.round(d)}m`;
  };
  marks.forEach((m) => {
    if (m.classList.contains("site")) {
      const k = Number(m.dataset.site);
      const planted = state === 3 && site === k;
      place(m, k === 0 ? ax : bx, k === 0 ? ay : by, 2.2, planted ? "PLANTED" : "");
      m.classList.toggle("hot", planted);
    } else {
      const show = state === 2 || (state === 3 && (!attacking || true));
      if (show) place(m, cx, cy, cz + 0.6, state === 3 ? `${left.toFixed(0)}s` : "DROPPED");
      else m.hidden = true;
    }
  });
}

/** Draw the HUD from the game's numbers (see Game.hud in crates/web). */
function drawHud(game: Game) {
  const h = game.hud();
  const [health, ammo, mag, reload, us, them, to, , , sinceHit, head, sinceKill, sinceHurt, respawn, result, nextIn] = h;
  const [weapon, zoom, mode] = [h[17], h[18], h[19]];
  const [credits, phase, phaseLeft, round, streak, drone, strikes] = [h[21], h[22], h[23], h[24], h[25], h[26], h[27]];
  const ffa = mode === 1;
  const rounds = mode === 2 || mode === 3;
  const slots = Array.from(game.slots());
  slot = Math.max(0, slots.indexOf(weapon));
  takeBanners(game);
  if (rounds && phase !== 0) buyOpen = false;
  if (rounds && phase === 0 && phaseWas !== 0) buyOpen = true;
  phaseWas = rounds ? phase : -1;
  buyMenu.hidden = !(rounds && buyOpen && phase === 0 && result < 0);
  if (!buyMenu.hidden) drawBuy(game, credits, slots, phaseLeft);
  $("#round").hidden = !rounds;
  if (rounds) {
    $("#round .phase").textContent = phase === 0 ? `Round ${round} · buy` : phase === 1 ? `Round ${round}` : "Next round";
    $("#round .time").textContent = clock(phaseLeft);
    $("#round .credits").textContent = `¤ ${credits}`;
  }
  $("#streak .count").textContent = streak > 0 ? `Streak ${streak}${streak < 3 ? " · drone at 3" : streak < 5 ? " · sun-strike at 5" : ""}` : "";
  $("#streak .ready").textContent = [drone > 0 ? `Drone up ${Math.ceil(drone)}s` : "", strikes > 0 ? `Sun-strike ready (F)${strikes > 1 ? ` x${strikes}` : ""}` : ""].filter(Boolean).join(" · ");
  if (performance.now() > noticeUntil) notice.style.opacity = "0";
  drawRadar(game);
  drawBreach(game);
  drawNumbers(game);
  drawKit(game, mode === 3);
  $("#score .us").textContent = String(us);
  $("#score .them").textContent = String(them);
  $("#score .to").textContent = `/ ${to}`;
  $("#score .label").textContent = ffa ? "you · leader" : "";
  $("#health .fill").style.width = `${health}%`;
  $("#health .num").textContent = String(Math.ceil(health));
  $("#health").classList.toggle("low", health < 35);
  $("#ammo .name").textContent = weapons[weapon] ?? "";
  $("#ammo .num").textContent = String(ammo);
  $("#ammo .mag").textContent = `/ ${mag}`;
  $("#ammo").classList.toggle("empty", ammo === 0);
  $("#ammo .reload").style.width = reload > 0 ? `${reload * 100}%` : "0";
  $("#ammo .slots").innerHTML = slots.map((w, i) => `<span${w === weapon ? ' class="on"' : ""} title="${esc(weapons[w] ?? "")}">${i + 1}</span>`).join("");
  // Sights: the scope over the view once zoomed in far enough, a red dot or holographic ring in the middle of
  // the sight, and no crosshair while aiming down the sights.
  const [aimT, sight, hurtFrom] = Array.from(game.feel());
  const scoped = zoom > 1.8 && aimT > 0.6;
  scope.hidden = !scoped;
  scope.classList.toggle("dmr", sight === 3);
  scope.style.opacity = String(Math.min(1, (aimT - 0.6) / 0.25));
  optic.hidden = !(aimT > 0.8 && (sight === 1 || sight === 2));
  optic.className = sight === 2 ? "holo" : "dot";
  crosshair.hidden = scoped || aimT > 0.45;
  crosshair.style.opacity = String(Math.max(0, 1 - aimT * 2));
  // Which way the last hit came from: an arc around the middle, pointing at the shooter.
  damage.style.opacity = String(Math.max(0, 1 - sinceHurt / 1.6));
  damage.style.transform = `translate(-50%, -50%) rotate(${(-hurtFrom * 180) / Math.PI}deg)`;
  hitmark.style.opacity = String(Math.max(0, 1 - sinceHit / 0.18));
  hitmark.classList.toggle("head", head > 0);
  hitmark.classList.toggle("kill", sinceKill < 0.3);
  hurt.style.opacity = String(Math.max(0, 0.7 - sinceHurt * 1.4));
  if (result >= 0 && !counted) {
    counted = true;
    const mine = game.scoreboard().split("\n").map((l) => l.split("|")).find((r) => r[5] === "1");
    const c = career();
    c.matches += 1;
    if (result === 1) c.wins += 1;
    c.kills += Number(mine?.[2] ?? 0);
    c.deaths += Number(mine?.[3] ?? 0);
    localStorage.setItem("afterglow-career", JSON.stringify(c));
    drawProfile();
    drawCareer();
  }
  if (result >= 0) {
    const title = result === 1 ? "VICTORY" : ffa ? `${game.winner_name().toUpperCase()} WINS` : "DEFEAT";
    banner.innerHTML = `${esc(title)}<small>Next match in ${Math.ceil(nextIn)}</small>`;
    banner.style.color = result === 1 ? "var(--cyan)" : "var(--magenta)";
  } else if (respawn > 0) {
    banner.innerHTML = `ELIMINATED<small>${respawn > 900 ? "Back next round" : `Back in ${Math.ceil(respawn)}`}</small>`;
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
  board.hidden = !held.has("Tab") && result < 0;
  if (!board.hidden) {
    const rows = game
      .scoreboard()
      .split("\n")
      .map((l) => l.split("|"))
      .sort((a, b) => (ffa ? 0 : Number(a[1]) - Number(b[1])) || Number(b[2]) - Number(a[2]) || Number(a[3]) - Number(b[3]));
    board.innerHTML =
      "<table><tr><td></td><td class=n>K</td><td class=n>D</td></tr>" +
      rows
        .map(
          ([name, side, k, d, alive, me, bot]) =>
            `<tr class="t${side}${alive === "1" ? "" : " dead"}${me === "1" ? " me" : ""}"><td>${esc(name)}${bot === "1" ? " <small>bot</small>" : ""}</td><td class=n>${k}</td><td class=n>${d}</td></tr>`,
        )
        .join("") +
      "</table>";
  }
}

async function start() {
  size();
  await init();
  const game = await Game.create(canvas);
  maps = Game.maps().split("\n").map((l) => l.split("|") as [string, string]);
  const guns = Game.weapons().split("\n").map((l) => l.split("|"));
  weapons = guns.map((g) => g[0]);
  prices = guns.map((g) => Number(g[4]));
  mapSelect.innerHTML = maps.map(([id, name]) => `<option value="${id}">${esc(name)}</option>`).join("");
  nameInput.value = localStorage.getItem("afterglow-name") || `Player${Math.floor(10 + Math.random() * 90)}`;
  nameInput.addEventListener("change", () => {
    localStorage.setItem("afterglow-name", myName());
    if (host) host.broadcast(hostLobbyMessage());
    drawLobby();
  });
  for (const s of [modeSelect, mapSelect]) s.addEventListener("change", () => host?.broadcast(hostLobbyMessage()));
  setBusy(false);
  drawLobby();
  $("#guns").innerHTML = guns
    .map(([name, mag, auto, zoom, price, pistol], i) => {
      const carried = i < 5;
      return `<div class="card"><span class="tag${carried ? "" : " buy"}">${carried ? "ALL MODES" : "ROUNDS ONLY"}</span><b>${esc(name)}</b>` +
        `<small>${KINDS[i] ?? ""} · ${auto === "1" ? "full auto" : "single shot"} · ${mag} rounds${Number(zoom) > 1.5 ? ` · ${zoom}× scope` : ""}</small>` +
        `<small>${Number(price) ? `${price} credits in Rounds` : pistol === "1" ? "Free sidearm" : ""}</small></div>`;
    })
    .join("");
  drawOps(game);
  $("#ops").addEventListener("click", (e) => {
    const card = (e.target as HTMLElement).closest<HTMLElement>("[data-op]");
    if (!card) return;
    chooseOp(game, Number(card.dataset.op));
  });
  document.querySelectorAll<HTMLButtonElement>(".tab").forEach((b) => b.addEventListener("click", () => showTab(b.dataset.tab as Tab)));
  modePick.addEventListener("click", () => cycle(modeSelect));
  mapPick.addEventListener("click", () => cycle(mapSelect));
  $("#room-line").addEventListener("click", copyLink);
  $("#players").addEventListener("click", (e) => {
    if (!(e.target as HTMLElement).closest("[data-invite]")) return;
    if (host) copyLink();
    else if (!guest) createRoom(game);
  });
  const settings = $("#settings-panel");
  const showSens = () => ($("#sens-val").textContent = sensitivity.toFixed(2));
  sensInput.value = String(sensitivity);
  showSens();
  sensInput.addEventListener("input", () => {
    sensitivity = Number(sensInput.value);
    localStorage.setItem("afterglow-sens", String(sensitivity));
    showSens();
  });
  // Graphics quality: High by default on WebGPU, Balanced on WebGL2; remembered once chosen.
  const qualitySelect = $<HTMLSelectElement>("#quality");
  const savedQuality = localStorage.getItem("afterglow-quality");
  qualitySelect.value = savedQuality ?? (game.backend() === "WebGPU" ? "2" : "1");
  game.set_quality(Number(qualitySelect.value));
  qualitySelect.addEventListener("change", () => {
    localStorage.setItem("afterglow-quality", qualitySelect.value);
    game.set_quality(Number(qualitySelect.value));
  });
  const volInput = $<HTMLInputElement>("#vol");
  const showVol = () => ($("#vol-val").textContent = `${Math.round(audio.getVolume() * 100)}%`);
  volInput.value = String(audio.getVolume());
  showVol();
  volInput.addEventListener("input", () => {
    audio.setVolume(Number(volInput.value));
    showVol();
  });
  // Sound starts with the first click or key; the menus tick and click.
  const wake = () => audio.wake();
  addEventListener("pointerdown", wake, { capture: true });
  addEventListener("keydown", wake, { capture: true });
  let lastHover: Element | null = null;
  menu.addEventListener("pointerover", (e) => {
    const b = (e.target as HTMLElement).closest("button, .pick, [data-invite]");
    if (b && b !== lastHover) audio.ui("hover");
    lastHover = b;
  });
  menu.addEventListener("click", (e) => {
    const b = (e.target as HTMLElement).closest("button, .pick, [data-invite]");
    if (b) audio.ui(b.classList.contains("go") ? "start" : "click");
  });
  $("#settings-open").addEventListener("click", () => (settings.hidden = !settings.hidden));
  $("#settings-close").addEventListener("click", () => (settings.hidden = true));
  game.start(mapSelect.value, modeSelect.value, myName(), Math.random() * 1e9, 0, true); counted = false;

  buttons.play.addEventListener("click", () => {
    game.start(mapSelect.value, modeSelect.value, myName(), Math.random() * 1e9, 0, true); counted = false;
    enterPlay();
  });
  buttons.create.addEventListener("click", () => void createRoom(game));
  buttons.quick.addEventListener("click", () => void quickPlay(game));
  buttons.join.addEventListener("click", () => joinRoom(game, codeInput.value));
  codeInput.addEventListener("input", () => (codeInput.value = cleanCode(codeInput.value)));
  codeInput.addEventListener("keydown", (e) => e.key === "Enter" && joinRoom(game, codeInput.value));
  buttons.start.addEventListener("click", () => startRoomMatch(game));
  buttons.resume.addEventListener("click", () => enterPlay());
  buttons.leave.addEventListener("click", () => leaveRoom(game));
  buttons.back.addEventListener("click", () => enterPlay());
  buttons.quit.addEventListener("click", () => leaveRoom(game));

  // For automated checks: the game and ways to drive it without a real mouse.
  (window as unknown as { afterglow: unknown }).afterglow = {
    game,
    backend: game.backend(),
    play: () => {
      game.start(mapSelect.value, modeSelect.value, myName(), Math.random() * 1e9, 0, true); counted = false;
      enterPlay(false);
    },
    create: () => createRoom(game),
    quick: () => quickPlay(game),
    inQuick: () => quick && !!(host || guest),
    join: (code: string) => joinRoom(game, code),
    startRoom: () => {
      startRoomMatch(game);
      playing = true;
    },
    enter: () => enterPlay(false),
    room: () => host?.code ?? guest?.code ?? "",
    started: () => started,
    trigger: (on: boolean) => {
      firing = on;
    },
    turn: (right: number, up: number) => {
      turnRight += right;
      turnUp += up;
    },
    aim: (on: boolean) => {
      aiming = on;
    },
    select: (n: number) => {
      slot = n - 1;
      pendingSwitch = n;
    },
    buy: (w: number) => {
      pendingBuy = w + 1;
    },
    strike: () => {
      callStrike = true;
    },
    setup: (mode: string, map: string) => {
      modeSelect.value = mode;
      mapSelect.value = map;
      host?.broadcast(hostLobbyMessage());
      drawLobby();
    },
  };

  canvas.addEventListener("click", () => {
    if (playing && document.pointerLockElement !== canvas) canvas.requestPointerLock?.()?.catch?.(() => {});
  });
  document.addEventListener("pointerlockchange", () => {
    if (document.pointerLockElement !== canvas) pause();
  });
  let zoom = 1;
  document.addEventListener("mousemove", (e) => {
    if (document.pointerLockElement !== canvas) return;
    turnRight += (e.movementX * SENSITIVITY * sensitivity) / zoom;
    turnUp -= (e.movementY * SENSITIVITY * sensitivity) / zoom;
  });
  let pendingSwitch = 0;
  window.addEventListener("keydown", (e) => {
    if (!playing) return;
    held.add(e.code);
    if (e.code === "KeyR") reloadPressed = true;
    if (e.code === "KeyB") buyOpen = !buyOpen;
    // Breach, while buying: O changes operative.
    if (e.code === "KeyO" && game.hud()[19] === 3 && game.hud()[22] === 0) {
      chooseOp(game, myOp + 1);
      say(`OPERATIVE: ${ops[myOp][0].toUpperCase()}\n${ops[myOp][1]}`, 1500);
    }
    if (e.code === "KeyF" && game.hud()[19] !== 3) callStrike = true;
    const digit = /^Digit([1-9])$/.exec(e.code);
    if (digit && !buyMenu.hidden) {
      const w = BUY_ORDER[Number(digit[1]) - 1];
      if (w !== undefined) pendingBuy = w + 1;
    } else if (digit) pendingSwitch = Number(digit[1]);
    if (e.code.startsWith("Arrow") || e.code === "Space" || e.code === "Tab") e.preventDefault();
  });
  canvas.addEventListener("mousedown", (e) => {
    if (!playing || document.pointerLockElement !== canvas) return;
    if (e.button === 0) firing = clicked = true;
    if (e.button === 2) aiming = true;
  });
  window.addEventListener("mouseup", (e) => {
    if (e.button === 0) firing = false;
    if (e.button === 2) aiming = false;
  });
  canvas.addEventListener("contextmenu", (e) => e.preventDefault());
  window.addEventListener(
    "wheel",
    (e) => {
      if (!playing || e.deltaY === 0) return;
      const n = game.slots().length || 1;
      pendingSwitch = ((((slot + Math.sign(e.deltaY)) % n) + n) % n) + 1;
      slot = pendingSwitch - 1;
    },
    { passive: true },
  );
  window.addEventListener("keyup", (e) => held.delete(e.code));
  window.addEventListener("blur", () => held.clear());

  // The host sends the match to its guests a few times a second.
  setInterval(() => {
    if (host && started && host.members.length > 0) {
      const s = game.snapshot();
      host.broadcast({ t: "snap", s });
    } else if (host && started) {
      game.snapshot(); // drop the events nobody will see
    }
  }, SNAPSHOT_MS);

  const room = new URLSearchParams(location.search).get("room");
  if (room) {
    codeInput.value = cleanCode(room);
    // Someone who has played before joins straight away; a newcomer picks a name first.
    if (localStorage.getItem("afterglow-name")) joinRoom(game, room);
    else {
      error.textContent = `You're invited to room ${codeInput.value}: set your callsign (top right), then press Join.`;
      nameInput.focus();
      nameInput.select();
    }
  }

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
      playing && held.has("Space"),
      playing && (held.has("ShiftLeft") || held.has("ShiftRight")),
      playing && (held.has("KeyC") || held.has("ControlLeft")),
      turnRight,
      turnUp,
      playing && (firing || clicked),
      playing && reloadPressed,
      playing && aiming,
      playing ? pendingSwitch : 0,
    );
    game.set_lean(playing ? axis(["KeyE"], ["KeyQ"]) : 0);
    game.set_interact(playing && held.has("KeyF"));
    game.set_ability(!playing ? 0 : held.has("KeyX") ? 3 : held.has("KeyV") ? 2 : held.has("KeyZ") ? 1 : 0);
    game.press(playing ? pendingBuy : 0, playing && callStrike);
    turnRight = turnUp = 0;
    reloadPressed = clicked = false;
    pendingSwitch = pendingBuy = 0;
    callStrike = false;
    const [w, h] = size();
    game.frame(w, h, dt);
    const [lx, ly, lz, lyaw, lpitch] = Array.from(game.listener());
    audio.listen(lx, ly, lz, lyaw, lpitch);
    audio.play(game.take_sounds());
    if (guest && started) guest.send({ t: "c", c: game.controls_json() });
    const hudNow = game.hud();
    zoom = hudNow[18] || 1;
    const where = host ? ` · room ${host.code} · ${host.members.length + 1} players` : guest ? ` · room ${guest.code}` : "";
    readout.textContent = `${game.backend()} · ${fps.toFixed(0)} fps${where}`;
    if (playing) drawHud(game);
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
}

start().catch((e) => {
  console.error(e);
  error.textContent = `The game could not start: ${e instanceof Error ? e.message : String(e)}`;
  setGo(buttons.play, "UNAVAILABLE");
});
