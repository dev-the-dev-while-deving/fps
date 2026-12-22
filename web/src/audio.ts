// The game's sound, all made here with Web Audio (no sound files): guns with a crack, a body and an echo tail,
// footsteps by surface, hits and kills, reloads, landings, the sun-strike, and menu clicks. Sounds in the world
// are placed where they happen (HRTF panning, distance fall-off, distant ones duller and wetter).

let ctx: AudioContext | undefined;
let master: GainNode;
let wet: GainNode;
let noise: AudioBuffer;
let volume = Number(localStorage.getItem("afterglow-volume") ?? "0.8");

/** Make the sound system, on the first click or key (browsers only allow sound after one). */
export function wake() {
  if (ctx) {
    if (ctx.state === "suspended") void ctx.resume();
    return;
  }
  const AC = window.AudioContext ?? (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
  if (!AC) return;
  ctx = new AC();
  const comp = ctx.createDynamicsCompressor();
  comp.threshold.value = -14;
  comp.ratio.value = 4;
  comp.attack.value = 0.003;
  comp.release.value = 0.15;
  comp.connect(ctx.destination);
  master = ctx.createGain();
  master.gain.value = volume;
  master.connect(comp);
  // The street's echo: a long, dark, decaying noise impulse.
  const verb = ctx.createConvolver();
  verb.buffer = impulse(ctx, 2.2, 3.2);
  wet = ctx.createGain();
  wet.gain.value = 0.55;
  const tone = ctx.createBiquadFilter();
  tone.type = "lowpass";
  tone.frequency.value = 2600;
  wet.connect(tone).connect(verb).connect(master);
  noise = ctx.createBuffer(1, ctx.sampleRate * 2, ctx.sampleRate);
  const d = noise.getChannelData(0);
  for (let i = 0; i < d.length; i++) d[i] = Math.random() * 2 - 1;
}

export function setVolume(v: number) {
  volume = v;
  localStorage.setItem("afterglow-volume", String(v));
  if (ctx) master.gain.setTargetAtTime(v, ctx.currentTime, 0.02);
}
export const getVolume = () => volume;

function impulse(c: AudioContext, secs: number, decay: number): AudioBuffer {
  const n = Math.floor(c.sampleRate * secs);
  const b = c.createBuffer(2, n, c.sampleRate);
  for (let ch = 0; ch < 2; ch++) {
    const d = b.getChannelData(ch);
    for (let i = 0; i < n; i++) {
      const t = i / n;
      // Early reflections off the buildings, then the long tail.
      const early = t < 0.06 && Math.random() < 0.02 ? 2 : 1;
      d[i] = (Math.random() * 2 - 1) * Math.pow(1 - t, decay) * early;
    }
  }
  return b;
}

/** Where the listener is: game axes (metres, z up) and the way they look. */
export function listen(x: number, y: number, z: number, yaw: number, pitch: number) {
  if (!ctx) return;
  const l = ctx.listener;
  // Web Audio axes: x right, y up, z towards the listener. Game: x, y on the ground, z up. Map game (x, y, z) to
  // audio (x, z, -y).
  const fx = Math.cos(yaw) * Math.cos(pitch), fy = Math.sin(yaw) * Math.cos(pitch), fz = Math.sin(pitch);
  const t = ctx.currentTime;
  if (l.positionX) {
    l.positionX.setValueAtTime(x, t);
    l.positionY.setValueAtTime(z, t);
    l.positionZ.setValueAtTime(-y, t);
    l.forwardX.setValueAtTime(fx, t);
    l.forwardY.setValueAtTime(fz, t);
    l.forwardZ.setValueAtTime(-fy, t);
    l.upX.setValueAtTime(0, t);
    l.upY.setValueAtTime(1, t);
    l.upZ.setValueAtTime(0, t);
  } else {
    l.setPosition(x, z, -y);
    l.setOrientation(fx, fz, -fy, 0, 1, 0);
  }
  here = [x, y, z];
}
let here = [0, 0, 0];

/** An output for a sound at (x, y, z) in the world, or beside the head for our own. Returns the node to
 * connect to and how far away it is. */
function place(at: [number, number, number] | null, gain: number, echo: number): [AudioNode, number] {
  const c = ctx!;
  const g = c.createGain();
  g.gain.value = gain;
  if (!at) {
    g.connect(master);
    const s = c.createGain();
    s.gain.value = echo;
    g.connect(s).connect(wet);
    return [g, 0];
  }
  const dist = Math.hypot(at[0] - here[0], at[1] - here[1], at[2] - here[2]);
  const p = c.createPanner();
  p.panningModel = "HRTF";
  p.distanceModel = "inverse";
  p.refDistance = 3;
  p.rolloffFactor = 1.1;
  p.maxDistance = 400;
  if (p.positionX) {
    p.positionX.value = at[0];
    p.positionY.value = at[2];
    p.positionZ.value = -at[1];
  } else p.setPosition(at[0], at[2], -at[1]);
  // Far off: duller, and more of it is echo.
  const dull = c.createBiquadFilter();
  dull.type = "lowpass";
  dull.frequency.value = Math.max(900, 16000 / (1 + dist / 12));
  g.connect(dull).connect(p).connect(master);
  const s = c.createGain();
  s.gain.value = echo * Math.min(2.2, 0.6 + dist / 25) * gain;
  dull.connect(s).connect(wet);
  return [g, dist];
}

/** A burst of filtered noise. */
function hiss(out: AudioNode, when: number, len: number, type: BiquadFilterType, freq: number, q: number, peak: number, decay = len) {
  const c = ctx!;
  const src = c.createBufferSource();
  src.buffer = noise;
  src.playbackRate.value = 0.8 + Math.random() * 0.4;
  const f = c.createBiquadFilter();
  f.type = type;
  f.frequency.value = freq;
  f.Q.value = q;
  const g = c.createGain();
  g.gain.setValueAtTime(0.0001, when);
  g.gain.exponentialRampToValueAtTime(peak, when + 0.002);
  g.gain.exponentialRampToValueAtTime(0.0001, when + decay);
  src.connect(f).connect(g).connect(out);
  src.start(when, Math.random() * 1.5, len + 0.05);
}

/** A falling tone: the thump in a shot or a landing. */
function thump(out: AudioNode, when: number, from: number, to: number, len: number, peak: number, type: OscillatorType = "sine") {
  const c = ctx!;
  const o = c.createOscillator();
  o.type = type;
  o.frequency.setValueAtTime(from, when);
  o.frequency.exponentialRampToValueAtTime(Math.max(20, to), when + len);
  const g = c.createGain();
  g.gain.setValueAtTime(0.0001, when);
  g.gain.exponentialRampToValueAtTime(peak, when + 0.004);
  g.gain.exponentialRampToValueAtTime(0.0001, when + len);
  o.connect(g).connect(out);
  o.start(when);
  o.stop(when + len + 0.05);
}

/** A short bright tone (UI, hit ticks). */
function ping(out: AudioNode, when: number, freq: number, len: number, peak: number, type: OscillatorType = "sine") {
  thump(out, when, freq, freq * 0.98, len, peak, type);
}

/** Each gun's voice: crack (band, Hz), body (Hz from, to), how long, how loud, how much echo. */
const GUN: [number, number, number, number, number, number][] = [
  [2600, 170, 60, 0.16, 0.9, 0.5], // Pulse Rifle
  [3400, 220, 90, 0.11, 0.7, 0.4], // Vector SMG
  [1300, 110, 40, 0.28, 1.1, 0.7], // Scattergun
  [1900, 120, 35, 0.4, 1.2, 0.95], // Rail Sniper
  [3000, 260, 110, 0.12, 0.75, 0.45], // Sidearm
  [2200, 150, 50, 0.19, 1.0, 0.55], // Breach Rifle
  [2100, 140, 45, 0.24, 1.05, 0.7], // Marksman DMR
  [1700, 130, 45, 0.22, 1.1, 0.65], // Hand Cannon
];

/** Play the sounds the game asked for this frame, one "kind|..." line each. */
export function play(lines: string) {
  if (!ctx || !lines) return;
  const t = ctx.currentTime + 0.005;
  for (const line of lines.split("\n")) {
    if (!line) continue;
    const a = line.split("|");
    const at = (i: number): [number, number, number] => [Number(a[i]), Number(a[i + 1]), Number(a[i + 2])];
    switch (a[0]) {
      case "shot": {
        const [crack, from, to, len, loud, echo] = GUN[Number(a[1])] ?? GUN[0];
        const mine = a[5] === "1";
        const [out, dist] = place(mine ? null : at(2), (mine ? 0.55 : 0.9) * loud, echo);
        const v = 0.9 + Math.random() * 0.2;
        hiss(out, t, len * 0.5, "bandpass", crack * v, 0.9, 0.9, len * 0.45);
        hiss(out, t, len, "lowpass", 900 * v, 0.7, 0.8, len);
        thump(out, t, from * v, to, len * 1.3, 0.9);
        // A supersonic snap overhead for far shots, then the mechanism for our own.
        if (!mine && dist > 30) hiss(out, t, 0.03, "highpass", 4000, 0.7, 0.4, 0.03);
        if (mine) hiss(out, t + 0.03, 0.04, "bandpass", 5200, 4, 0.12, 0.04);
        break;
      }
      case "step": {
        const surface = a[1];
        const mine = a[5] === "1";
        const loud = Number(a[6]) || 0.5;
        const [out] = place(mine ? null : at(2), (mine ? 0.22 : 0.5) * loud, 0.15);
        if (surface === "metal") {
          hiss(out, t, 0.05, "bandpass", 2600, 3, 0.7, 0.05);
          ping(out, t, 700 + Math.random() * 300, 0.12, 0.08, "triangle");
        } else if (surface === "concrete") {
          hiss(out, t, 0.06, "bandpass", 1500, 1.2, 0.7, 0.05);
          thump(out, t, 120, 70, 0.06, 0.3);
        } else {
          hiss(out, t, 0.07, "lowpass", 1100, 0.8, 0.7, 0.06);
          hiss(out, t + 0.03, 0.04, "highpass", 3500, 0.5, 0.12, 0.03);
        }
        break;
      }
      case "land": {
        const hard = Number(a[2]) || 0.4;
        const [out] = place(null, 0.3 + hard * 0.4, 0.2);
        thump(out, t, 140, 50, 0.16, 0.8);
        hiss(out, t, 0.1, a[1] === "metal" ? "bandpass" : "lowpass", a[1] === "metal" ? 2400 : 900, 1, 0.6, 0.09);
        break;
      }
      case "jump": {
        const [out] = place(null, 0.15, 0.05);
        hiss(out, t, 0.12, "bandpass", 700, 0.8, 0.5, 0.12);
        break;
      }
      case "reload": {
        // Magazine out, magazine in, then the bolt, spread over the reload.
        const secs = Number(a[2]) || 1.8;
        const [out] = place(null, 0.3, 0.1);
        for (const [k, f] of [[0.18, 1800], [0.62, 1300], [0.86, 2600]] as const) {
          hiss(out, t + secs * k, 0.04, "bandpass", f, 5, 0.6, 0.04);
          ping(out, t + secs * k, f * 0.4, 0.05, 0.08, "square");
        }
        break;
      }
      case "switch": {
        const [out] = place(null, 0.25, 0.05);
        hiss(out, t, 0.06, "bandpass", 1500, 3, 0.5, 0.06);
        hiss(out, t + 0.12, 0.04, "bandpass", 2600, 5, 0.4, 0.04);
        break;
      }
      case "empty": {
        const [out] = place(null, 0.3, 0.02);
        hiss(out, t, 0.02, "bandpass", 3800, 8, 0.7, 0.02);
        break;
      }
      case "hit": {
        const [out] = place(null, 0.35, 0.02);
        if (a[1] === "1") {
          ping(out, t, 2900, 0.12, 0.5, "triangle");
          ping(out, t + 0.01, 4400, 0.18, 0.25);
        } else {
          hiss(out, t, 0.03, "bandpass", 2300, 6, 0.8, 0.03);
          ping(out, t, 1700, 0.05, 0.25, "triangle");
        }
        break;
      }
      case "kill": {
        const [out] = place(null, 0.4, 0.15);
        thump(out, t, 120, 45, 0.25, 0.7);
        ping(out, t + 0.02, a[1] === "1" ? 1320 : 990, 0.18, 0.3, "triangle");
        ping(out, t + 0.09, a[1] === "1" ? 1980 : 1480, 0.3, 0.25, "triangle");
        break;
      }
      case "hurt": {
        const [out] = place(null, 0.45, 0.05);
        thump(out, t, 90, 40, 0.22, 0.9);
        hiss(out, t, 0.08, "lowpass", 600, 1, 0.5, 0.08);
        break;
      }
      case "ricochet": {
        const [out] = place(at(1), 0.25, 0.3);
        if (Math.random() < 0.4) {
          const f = 2200 + Math.random() * 2400;
          thump(out, t, f, f * 0.6, 0.22, 0.12, "sine");
        }
        hiss(out, t, 0.05, "bandpass", 2600, 2, 0.5, 0.05);
        break;
      }
      case "beep": {
        // The planted charge: a bright two-tone chirp from where it lies.
        const [out] = place(at(1), 0.5, 0.4);
        ping(out, t, 1750, 0.09, 0.35, "square");
        ping(out, t + 0.05, 2330, 0.07, 0.2, "sine");
        break;
      }
      case "plant": {
        const [out] = place(at(1), 0.7, 0.5);
        thump(out, t, 220, 90, 0.25, 0.6, "triangle");
        for (let k = 0; k < 3; k++) ping(out, t + 0.12 + k * 0.1, 880 * (1 + k * 0.5), 0.12, 0.25, "square");
        break;
      }
      case "defused": {
        const [out] = place(null, 0.6, 0.3);
        ping(out, t, 1400, 0.4, 0.3, "sine");
        ping(out, t + 0.18, 700, 0.6, 0.3, "sine");
        break;
      }
      case "ability": {
        // An ability: a rising shimmer; an ultimate gets a deeper swell under it.
        const key = Number(a[1]);
        const [out] = place(at(2), 0.6, 0.5);
        ping(out, t, 520 + key * 140, 0.14, 0.3, "triangle");
        ping(out, t + 0.06, 780 + key * 210, 0.16, 0.25, "sine");
        if (key === 3) thump(out, t, 140, 60, 0.6, 0.6, "sine");
        break;
      }
      case "flare": {
        const [out] = place(at(1), 0.9, 0.8);
        hiss(out, t, 0.25, "highpass", 3000, 0.7, 0.8, 0.25);
        ping(out, t, 2600, 0.3, 0.3, "sine");
        break;
      }
      case "pickup": {
        const [out] = place(null, 0.35, 0.2);
        ping(out, t, 660, 0.08, 0.25, "triangle");
        ping(out, t + 0.07, 990, 0.1, 0.25, "triangle");
        break;
      }
      case "blast": {
        const [out] = place(at(1), 1.4, 1.2);
        thump(out, t, 80, 25, 1.4, 1);
        hiss(out, t, 1.2, "lowpass", 500, 0.7, 1, 1.2);
        hiss(out, t, 0.3, "bandpass", 1800, 0.8, 0.6, 0.3);
        break;
      }
    }
  }
}

/** Menu sounds: a hover tick and a click. */
export function ui(kind: "hover" | "click" | "start") {
  if (!ctx) return;
  const t = ctx.currentTime + 0.003;
  const [out] = place(null, 0.18, 0.1);
  if (kind === "hover") ping(out, t, 2200, 0.03, 0.12, "triangle");
  else if (kind === "click") {
    ping(out, t, 1400, 0.05, 0.3, "triangle");
    ping(out, t + 0.04, 2100, 0.06, 0.2, "triangle");
  } else {
    for (const [k, f] of [[0, 440], [0.07, 660], [0.14, 880]] as const) ping(out, t + k, f, 0.25, 0.25, "sawtooth");
    thump(out, t, 160, 50, 0.5, 0.5);
  }
}

/** Stingers for the match: round start, a round won or lost. */
export function sting(kind: "fight" | "won" | "lost") {
  if (!ctx) return;
  const t = ctx.currentTime + 0.003;
  const [out] = place(null, 0.22, 0.4);
  const notes = kind === "fight" ? [523, 784] : kind === "won" ? [523, 659, 784, 1046] : [392, 330, 262];
  notes.forEach((f, i) => ping(out, t + i * 0.09, f, 0.35, 0.3, "triangle"));
}
