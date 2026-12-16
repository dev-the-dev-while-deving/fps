// The page: starts the WebAssembly game on the canvas, runs the menus and rooms, captures the mouse and keys, and
// runs the frame loop.
import init, { Game } from "./pkg/afterglow_web.js";
import { cleanCode, GuestRoom, HostRoom, MAX_PLAYERS, type Member, type Msg } from "./room";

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
const nameInput = $<HTMLInputElement>("#name");
const modeSelect = $<HTMLSelectElement>("#mode");
const mapSelect = $<HTMLSelectElement>("#map");
const codeInput = $<HTMLInputElement>("#code");
const setup = $(".setup");
const buttons = {
  play: $<HTMLButtonElement>("#play"),
  create: $<HTMLButtonElement>("#create"),
  join: $<HTMLButtonElement>("#join"),
  start: $<HTMLButtonElement>("#start"),
  resume: $<HTMLButtonElement>("#resume"),
  leave: $<HTMLButtonElement>("#leave"),
  copy: $<HTMLButtonElement>("#copy"),
  back: $<HTMLButtonElement>("#back"),
  quit: $<HTMLButtonElement>("#quit"),
};

/** Mouse radians per pixel (divided by the zoom when aiming). */
const SENSITIVITY = 0.0022;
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

/** Show the menu with one of its sections. */
function showMenu(section: "home" | "lobby" | "paused") {
  for (const s of ["home", "lobby", "paused"]) $(`#${s}`).hidden = s !== section;
  menu.hidden = false;
  hud.hidden = true;
  scope.hidden = true;
  playing = false;
  held.clear();
  firing = aiming = false;
  if (section === "lobby") drawLobby();
}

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

function drawLobby() {
  const code = host?.code ?? guest?.code ?? "";
  $("#room-code").textContent = code;
  $<HTMLInputElement>("#link").value = `${location.origin}${location.pathname}?room=${code}`;
  const players = host ? [myName(), ...host.members.map((m) => m.name)] : lobbyState.players;
  $("#players").innerHTML =
    players.map((p, i) => `<li>${esc(p)}${i === 0 ? " <small>host</small>" : ""}</li>`).join("") +
    (players.length < MAX_PLAYERS ? `<li class="bots">${MAX_PLAYERS - players.length} more places, bots fill them</li>` : "");
  const isHost = !!host;
  // The host picks the mode and map in the lobby.
  if (isHost && setup.parentElement !== $("#lobby")) $("#lobby").insertBefore(setup, $("#settings"));
  if (!isHost && setup.parentElement !== $("#home")) $("#home").insertBefore(setup, $("#home .row"));
  const mapName = (id: string) => maps.find(([m]) => m === id)?.[1] ?? id;
  const mode = (id: string) => (id === "tdm" ? "Team deathmatch" : "Free-for-all deathmatch");
  $("#settings").textContent = isHost ? "" : `${mode(lobbyState.mode)} on ${mapName(lobbyState.map)}`;
  $("#lobby-hint").textContent = isHost
    ? "Send your friends the link (or the code). Start when everyone is in; people can also join mid-match."
    : started
      ? "The match is on."
      : "Waiting for the host to start the match.";
  buttons.start.hidden = !isHost;
  buttons.start.textContent = started ? "Restart match" : "Start match";
  buttons.resume.hidden = !started;
  buttons.resume.textContent = isHost ? "Back to the match" : "Play";
  buttons.leave.textContent = isHost ? "Close room" : "Leave room";
}

function setBusy(busy: boolean) {
  for (const b of [buttons.play, buttons.create, buttons.join]) b.disabled = busy;
}

/** Back to a match against bots behind the menu, out of any room. */
function leaveRoom(game: Game, why = "") {
  host?.close();
  guest?.end("");
  host = guest = undefined;
  started = false;
  game.start(mapSelect.value, modeSelect.value, myName(), Math.random() * 1e9, 0, true);
  showMenu("home");
  error.textContent = why;
  history.replaceState(null, "", location.pathname + location.search.replace(/([?&])room=[^&]*&?/, "$1").replace(/[?&]$/, ""));
}

function hostLobbyMessage(): Msg {
  return { t: "lobby", players: [myName(), ...(host?.members.map((m) => m.name) ?? [])], map: mapSelect.value, mode: modeSelect.value, started };
}

async function createRoom(game: Game) {
  setBusy(true);
  error.textContent = "Opening a room...";
  try {
    host = await HostRoom.open();
  } catch (e) {
    error.textContent = `Could not open a room: ${e instanceof Error ? e.message : e}`;
    setBusy(false);
    return;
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
  showMenu("lobby");
}

/** Host: start (or restart) the match for everyone in the room. */
function startRoomMatch(game: Game) {
  if (!host) return;
  const people = [myName(), ...host.members.map((m) => m.name)];
  const seed = Math.floor(Math.random() * 1e9);
  started = true;
  game.start(mapSelect.value, modeSelect.value, people.join("\n"), seed, 0, true);
  host.members.forEach((m, i) => {
    m.fighter = i + 1;
    host!.send(m, { t: "start", map: mapSelect.value, mode: modeSelect.value, seed, me: i + 1, people });
  });
  host.broadcast(hostLobbyMessage());
  enterPlay();
}

async function joinRoom(game: Game, code: string) {
  code = cleanCode(code);
  if (code.length !== 4) {
    error.textContent = "A room code is four letters.";
    return;
  }
  setBusy(true);
  error.textContent = `Joining room ${code}...`;
  let room: GuestRoom;
  try {
    room = await GuestRoom.join(code, myName());
  } catch (e) {
    error.textContent = e instanceof Error ? e.message : String(e);
    setBusy(false);
    return;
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
        game.start(m.map, m.mode, m.people.join("\n"), m.seed, m.me, false);
        lobbyState.map = m.map;
        lobbyState.mode = m.mode;
        started = true;
        if (!menu.hidden) drawLobby();
        break;
      case "snap":
        if (started) game.apply(m.s);
        break;
      case "full":
        leaveRoom(game, "That room is full.");
        break;
    }
  };
  room.onClose = (why) => {
    if (guest === room) leaveRoom(game, why);
  };
  history.replaceState(null, "", `?room=${code}`);
  showMenu("lobby");
}

/** Draw the HUD from the game's numbers (see Game.hud in crates/web). */
function drawHud(game: Game) {
  const h = game.hud();
  const [health, ammo, mag, reload, us, them, to, , , sinceHit, head, sinceKill, sinceHurt, respawn, result, nextIn] = h;
  const [weapon, zoom, ffa] = [h[17], h[18], h[19]];
  slot = weapon;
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
  $("#ammo .slots").innerHTML = weapons.map((_, i) => `<span${i === weapon ? ' class="on"' : ""}>${i + 1}</span>`).join("");
  const scoped = zoom > 2;
  scope.hidden = !scoped;
  crosshair.hidden = scoped;
  hitmark.style.opacity = String(Math.max(0, 1 - sinceHit / 0.18));
  hitmark.classList.toggle("head", head > 0);
  hitmark.classList.toggle("kill", sinceKill < 0.3);
  hurt.style.opacity = String(Math.max(0, 0.7 - sinceHurt * 1.4));
  if (result >= 0) {
    const title = result === 1 ? "VICTORY" : ffa ? `${game.winner_name().toUpperCase()} WINS` : "DEFEAT";
    banner.innerHTML = `${esc(title)}<small>Next match in ${Math.ceil(nextIn)}</small>`;
    banner.style.color = result === 1 ? "var(--cyan)" : "var(--magenta)";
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
  weapons = Game.weapons().split("\n").map((l) => l.split("|")[0]);
  mapSelect.innerHTML = maps.map(([id, name]) => `<option value="${id}">${esc(name)}</option>`).join("");
  nameInput.value = localStorage.getItem("afterglow-name") || `Player${Math.floor(10 + Math.random() * 90)}`;
  nameInput.addEventListener("change", () => {
    localStorage.setItem("afterglow-name", myName());
    if (host) host.broadcast(hostLobbyMessage());
  });
  for (const s of [modeSelect, mapSelect]) s.addEventListener("change", () => host?.broadcast(hostLobbyMessage()));
  setBusy(false);
  buttons.play.textContent = "PLAY VS BOTS";
  game.start(mapSelect.value, modeSelect.value, myName(), Math.random() * 1e9, 0, true);

  buttons.play.addEventListener("click", () => {
    game.start(mapSelect.value, modeSelect.value, myName(), Math.random() * 1e9, 0, true);
    enterPlay();
  });
  buttons.create.addEventListener("click", () => createRoom(game));
  buttons.join.addEventListener("click", () => joinRoom(game, codeInput.value));
  codeInput.addEventListener("input", () => (codeInput.value = cleanCode(codeInput.value)));
  codeInput.addEventListener("keydown", (e) => e.key === "Enter" && joinRoom(game, codeInput.value));
  buttons.start.addEventListener("click", () => startRoomMatch(game));
  buttons.resume.addEventListener("click", () => enterPlay());
  buttons.leave.addEventListener("click", () => leaveRoom(game));
  buttons.back.addEventListener("click", () => enterPlay());
  buttons.quit.addEventListener("click", () => leaveRoom(game));
  buttons.copy.addEventListener("click", async () => {
    const link = $<HTMLInputElement>("#link");
    try {
      await navigator.clipboard.writeText(link.value);
      buttons.copy.textContent = "Copied";
    } catch {
      link.select();
      buttons.copy.textContent = "Press Ctrl+C";
    }
    setTimeout(() => (buttons.copy.textContent = "Copy link"), 1500);
  });

  // For automated checks: the game and ways to drive it without a real mouse.
  (window as unknown as { afterglow: unknown }).afterglow = {
    game,
    backend: game.backend(),
    play: () => {
      game.start(mapSelect.value, modeSelect.value, myName(), Math.random() * 1e9, 0, true);
      enterPlay(false);
    },
    create: () => createRoom(game),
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
    aim: (on: boolean) => {
      aiming = on;
    },
    select: (n: number) => {
      slot = n - 1;
      pendingSwitch = n;
    },
    setup: (mode: string, map: string) => {
      modeSelect.value = mode;
      mapSelect.value = map;
      host?.broadcast(hostLobbyMessage());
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
    turnRight += (e.movementX * SENSITIVITY) / zoom;
    turnUp -= (e.movementY * SENSITIVITY) / zoom;
  });
  let pendingSwitch = 0;
  window.addEventListener("keydown", (e) => {
    if (!playing) return;
    held.add(e.code);
    if (e.code === "KeyR") reloadPressed = true;
    const digit = /^Digit([1-5])$/.exec(e.code);
    if (digit) pendingSwitch = Number(digit[1]);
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
      const n = weapons.length || 5;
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
      error.textContent = `You're invited to room ${codeInput.value}: pick a name, then press Join room.`;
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
    turnRight = turnUp = 0;
    reloadPressed = clicked = false;
    pendingSwitch = 0;
    const [w, h] = size();
    game.frame(w, h, dt);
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
  buttons.play.textContent = "UNAVAILABLE";
});
