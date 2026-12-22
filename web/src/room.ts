// Rooms: friends' browsers connected peer to peer (WebRTC data channels through PeerJS). The host's browser runs
// the match; guests send their controls and take the host's snapshots. PeerJS's public broker only introduces
// the browsers; game traffic goes directly between them (or through PeerJS's relay when a network blocks that).
import { Peer, type DataConnection, type PeerOptions } from "peerjs";

/** Most people in one room (the host included). */
export const MAX_PLAYERS = 8;
const PREFIX = "afterglow-";
const LETTERS = "ABCDEFGHJKLMNPQRSTUVWXYZ";

/** Where the broker is: the public one, or `?peer=host:port` (a local server, for tests). */
function options(): PeerOptions {
  const custom = new URLSearchParams(location.search).get("peer");
  if (!custom) return { debug: 1 };
  const [host, port] = custom.split(":");
  return { host, port: Number(port) || 9000, path: "/", secure: false, debug: 1, config: { iceServers: [] } };
}

export function newCode(): string {
  let s = "";
  for (let i = 0; i < 4; i++) s += LETTERS[Math.floor(Math.random() * LETTERS.length)];
  // Codes starting QP are kept for Quick Play.
  return s.startsWith("QP") ? newCode() : s;
}

/** Quick Play's public rooms, tried in this order: the first with room takes you, or you open the first free one. */
export const QUICK_SLOTS = ["QPAA", "QPAB", "QPAC", "QPAD", "QPAE", "QPAF", "QPAG", "QPAH"];

/** Why opening or joining a room failed: "taken" (a fixed code is in use), "missing" (no such room) or other. */
export class RoomError extends Error {
  constructor(message: string, readonly why: "taken" | "missing" | "other") {
    super(message);
  }
}

export function cleanCode(s: string): string {
  return s.toUpperCase().replace(/[^A-Z]/g, "").slice(0, 4);
}

/** Messages between browsers. */
export type Msg =
  | { t: "hello"; name: string }
  | { t: "lobby"; players: string[]; map: string; mode: string; started: boolean }
  | { t: "start"; map: string; mode: string; seed: number; me: number; people: string[] }
  | { t: "snap"; s: string }
  | { t: "c"; c: string }
  | { t: "full" }
  | { t: "ping" };

/** Seconds of silence after which the other side counts as gone. */
const SILENCE = 8;

export interface Member {
  conn: DataConnection;
  name: string;
  /** When we last heard from them (performance.now ms). */
  heard: number;
  /** Their fighter in the running match, or -1 before it starts. */
  fighter: number;
}

/** A room seen from its host. */
export class HostRoom {
  peer: Peer;
  code = "";
  members: Member[] = [];
  onChange: () => void = () => {};
  onControls: (fighter: number, json: string) => void = () => {};
  onJoin: (m: Member) => void = () => {};
  onLeave: (m: Member) => void = () => {};

  private timer = 0;

  private constructor(peer: Peer, code: string) {
    this.peer = peer;
    this.code = code;
    // Keep-alive both ways: guests that fall silent are dropped.
    this.timer = window.setInterval(() => {
      const now = performance.now();
      for (const m of [...this.members]) {
        if (now - m.heard > SILENCE * 1000) m.conn.close();
      }
      this.broadcast({ t: "ping" });
    }, 1000);
  }

  /** Open a room under a fresh code (trying again if the code is taken), or under `fixed` (failing if taken). */
  static open(tries = 4, fixed?: string): Promise<HostRoom> {
    return new Promise((resolve, reject) => {
      const code = fixed ?? newCode();
      const peer = new Peer(PREFIX + code, options());
      peer.on("open", () => {
        const room = new HostRoom(peer, code);
        peer.on("connection", (conn) => room.accept(conn));
        resolve(room);
      });
      peer.on("error", (e: { type?: string }) => {
        if (e.type === "unavailable-id" && fixed) {
          peer.destroy();
          reject(new RoomError(`Room ${code} is taken.`, "taken"));
        } else if (e.type === "unavailable-id" && tries > 0) {
          peer.destroy();
          HostRoom.open(tries - 1).then(resolve, reject);
        } else reject(new RoomError(describe(e), "other"));
      });
    });
  }

  private accept(conn: DataConnection) {
    let member: Member | undefined;
    conn.on("data", (raw) => {
      const m = raw as Msg;
      if (member) member.heard = performance.now();
      if (m.t === "hello" && !member) {
        if (this.members.length + 1 >= MAX_PLAYERS) {
          conn.send({ t: "full" } satisfies Msg);
          setTimeout(() => conn.close(), 500);
          return;
        }
        member = { conn, name: String(m.name).slice(0, 16) || "Player", fighter: -1, heard: performance.now() };
        this.members.push(member);
        this.onJoin(member);
        this.onChange();
      } else if (m.t === "c" && member && member.fighter >= 0) {
        this.onControls(member.fighter, m.c);
      }
    });
    const gone = () => {
      if (!member) return;
      this.members = this.members.filter((x) => x !== member);
      this.onLeave(member);
      member = undefined;
      this.onChange();
    };
    conn.on("close", gone);
    conn.on("error", gone);
    // PeerJS can miss a peer's page closing: notice the channel going too.
    conn.on("iceStateChanged", (state) => {
      if (state === "disconnected" || state === "failed" || state === "closed") conn.close();
    });
  }

  send(m: Member, msg: Msg) {
    if (m.conn.open) m.conn.send(msg);
  }

  broadcast(msg: Msg) {
    for (const m of this.members) this.send(m, msg);
  }

  close() {
    clearInterval(this.timer);
    this.peer.destroy();
  }
}

/** A room seen from a guest. */
export class GuestRoom {
  peer: Peer;
  conn: DataConnection;
  code: string;
  onMessage: (m: Msg) => void = () => {};
  onClose: (why: string) => void = () => {};
  private closed = false;
  private heard = performance.now();
  private timer = 0;

  private constructor(peer: Peer, conn: DataConnection, code: string) {
    this.peer = peer;
    this.conn = conn;
    this.code = code;
    this.timer = window.setInterval(() => {
      if (performance.now() - this.heard > SILENCE * 1000) this.end("Lost the connection to the host.");
      else this.send({ t: "ping" });
    }, 1000);
  }

  static join(code: string, name: string, wait = 20000): Promise<GuestRoom> {
    return new Promise((resolve, reject) => {
      const peer = new Peer(options());
      let room: GuestRoom | undefined;
      const timer = setTimeout(() => {
        if (!room) {
          peer.destroy();
          reject(new RoomError("Could not reach the room. Check the code, or the host's network may block direct connections.", "other"));
        }
      }, wait);
      peer.on("open", () => {
        const conn = peer.connect(PREFIX + code, { reliable: true });
        conn.on("open", () => {
          clearTimeout(timer);
          room = new GuestRoom(peer, conn, code);
          conn.on("data", (raw) => {
            room!.heard = performance.now();
            room!.onMessage(raw as Msg);
          });
          conn.on("close", () => room!.end("The host left, so the room has closed."));
          conn.on("iceStateChanged", (state) => {
            if (state === "failed" || state === "closed") room!.end("Lost the connection to the host.");
          });
          conn.send({ t: "hello", name } satisfies Msg);
          resolve(room);
        });
      });
      peer.on("error", (e: { type?: string }) => {
        if (room) room.end(describe(e));
        else {
          clearTimeout(timer);
          peer.destroy();
          reject(e.type === "peer-unavailable" ? new RoomError(`There is no room ${code}.`, "missing") : new RoomError(describe(e), "other"));
        }
      });
    });
  }

  send(msg: Msg) {
    if (this.conn.open) this.conn.send(msg);
  }

  end(why: string) {
    if (this.closed) return;
    this.closed = true;
    clearInterval(this.timer);
    this.peer.destroy();
    this.onClose(why);
  }
}

function describe(e: { type?: string; message?: string }): string {
  switch (e.type) {
    case "network":
    case "server-error":
    case "socket-error":
    case "socket-closed":
      return "Lost the connection to the room service. Check your internet connection and try again.";
    case "browser-incompatible":
      return "This browser cannot make peer-to-peer connections.";
    default:
      return e.message || String(e.type || e);
  }
}
