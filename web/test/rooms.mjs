// Two players in one room: a host and a guest in two headless Chromium pages, joined peer to peer through a local
// PeerJS broker. Checks the guest joins by link, the host starts a free-for-all, both see the other, the guest
// moves and fires, and the host's match counts it.
//
//   bash build.sh && node test/rooms.mjs [out-dir]
import { createRequire } from "node:module";
import http from "node:http";
import fs from "node:fs";
import path from "node:path";

const require = createRequire(import.meta.url);
const { chromium } = require("playwright");
const { ExpressPeerServer } = require("peer");
const express = require("express");
const dist = path.resolve(path.dirname(new URL(import.meta.url).pathname), "../dist");
const out = path.resolve(process.argv[2] ?? "test-shots");
fs.mkdirSync(out, { recursive: true });

const types = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm" };
const server = http.createServer((req, res) => {
  const file = path.join(dist, decodeURIComponent(new URL(req.url, "http://x").pathname).replace(/\/$/, "/index.html"));
  if (!file.startsWith(dist) || !fs.existsSync(file)) return res.writeHead(404).end();
  res.writeHead(200, { "content-type": types[path.extname(file)] ?? "application/octet-stream" });
  fs.createReadStream(file).pipe(res);
});
await new Promise((r) => server.listen(0, r));
const app = express();
const brokerHttp = http.createServer(app);
app.use("/", ExpressPeerServer(brokerHttp, { path: "/" }));
await new Promise((r) => brokerHttp.listen(0, "127.0.0.1", r));
const peerPort = brokerHttp.address().port;
const broker = brokerHttp;
const url = `http://localhost:${server.address().port}/?peer=localhost:${peerPort}`;

const browser = await chromium.launch({
  args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist", "--disable-features=WebRtcHideLocalIpsWithMdns"],
});
let failed = false;
const check = (ok, what) => {
  console.log(`${ok ? "ok  " : "FAIL"} ${what}`);
  failed ||= !ok;
};
const errors = [];
async function open(name, at) {
  const ctx = await browser.newContext({ viewport: { width: 800, height: 450 } });
  const page = await ctx.newPage();
  await page.addInitScript(() => localStorage.setItem("afterglow-quality", "0"));
  page.on("pageerror", (e) => errors.push(`${name}: ${e}`));
  // Quick Play probes empty public rooms first; PeerJS logs each miss as an error.
  page.on("console", (m) => m.type() === "error" && !/Could not connect to peer afterglow-QP/.test(m.text()) && errors.push(`${name}: ${m.text()}`));
  await page.goto(at);
  await page.waitForFunction(() => window.afterglow, null, { timeout: 120000 });
  await page.fill("#name", name);
  await page.dispatchEvent("#name", "change");
  return page;
}
try {
  const host = await open("Hosty", url);
  await host.evaluate(() => window.afterglow.setup("ffa", "neon"));
  await host.evaluate(() => window.afterglow.create());
  await host.waitForFunction(() => window.afterglow.room().length === 4, null, { timeout: 20000 });
  const code = await host.evaluate(() => window.afterglow.room());
  check(true, `host opened room ${code}`);
  const link = await host.inputValue("#link");
  check(link.endsWith(`?room=${code}`), `invite link ${link}`);

  const guest = await open("Guesty", `${url}&room=${code}`);
  check(await guest.inputValue("#code") === code, "the link fills in the room code");
  await guest.evaluate(() => document.getElementById("join").click());
  await host.waitForFunction(() => document.querySelectorAll("#players li:not(.bots)").length === 2, null, { timeout: 30000 });
  check(true, "guest joined from the link and shows in the host's lobby");
  await guest.waitForFunction(() => document.querySelector("#players").textContent.includes("Hosty"), null, { timeout: 10000 });
  check(true, "guest's lobby lists the host");
  await guest.screenshot({ path: path.join(out, "guest-lobby.png") });
  await host.screenshot({ path: path.join(out, "host-lobby.png") });

  await host.evaluate(() => window.afterglow.startRoom());
  await guest.waitForFunction(() => window.afterglow.started(), null, { timeout: 10000 });
  check(true, "host started the match and the guest got it");
  await guest.evaluate(() => window.afterglow.enter());
  await guest.waitForTimeout(1500);
  const names = (p) => p.evaluate(() => window.afterglow.game.scoreboard().split("\n").map((l) => l.split("|")[0]));
  const hn = await names(host);
  const gn = await names(guest);
  check(hn.includes("Guesty") && gn.includes("Hosty") && hn.length === 8, `both scoreboards hold both players (${gn.join(", ")})`);

  // The guest walks: the host's match moves the guest's fighter.
  const where = (p, who) => p.evaluate((who) => {
    const g = window.afterglow.game;
    const i = g.scoreboard().split("\n").findIndex((l) => l.startsWith(who + "|"));
    return { i, me: Array.from(g.status()) };
  }, who);
  await guest.waitForFunction(() => { const h = window.afterglow.game.hud(); return h[13] === 0 && h[0] > 50; }, null, { timeout: 45000 });
  const g0 = (await where(guest, "Guesty")).me;
  await guest.keyboard.down("KeyW");
  await guest.waitForTimeout(2000);
  await guest.keyboard.up("KeyW");
  await guest.waitForTimeout(500);
  const g1 = (await where(guest, "Guesty")).me;
  const moved = Math.hypot(g1[0] - g0[0], g1[1] - g0[1]);
  check(moved > 1.5, `guest walks ${moved.toFixed(1)} m on their own screen`);
  // The host's view of the guest's fighter is close to where the guest is.
  const hostSees = await host.evaluate(() => {
    // Read via the snapshot JSON the host sends.
    const s = JSON.parse(window.afterglow.game.snapshot());
    return s.fighters.find((f) => f.name === "Guesty").pos;
  });
  const gap = Math.hypot(hostSees[0] - g1[0], hostSees[1] - g1[1]);
  check(gap < 1.5, `host has the guest where the guest is (${gap.toFixed(2)} m apart)`);

  // The guest fires: their magazine (counted by the host) goes down.
  await guest.waitForFunction(() => { const h = window.afterglow.game.hud(); return h[13] === 0 && h[0] > 50; }, null, { timeout: 45000 });
  await guest.evaluate(() => window.afterglow.trigger(true));
  await guest.waitForTimeout(800);
  await guest.evaluate(() => window.afterglow.trigger(false));
  await guest.waitForTimeout(400);
  const ammo = await guest.evaluate(() => window.afterglow.game.hud()[1]);
  check(ammo < 30, `guest's shots count on the host (${ammo} rounds left)`);
  await guest.screenshot({ path: path.join(out, "guest-playing.png") });
  await host.evaluate(() => window.afterglow.enter());
  await host.waitForTimeout(500);
  await host.screenshot({ path: path.join(out, "host-playing.png") });

  // Guest leaves: a bot takes the place.
  await guest.close();
  await host.waitForFunction(() => document.querySelector("#readout").textContent.includes("1 players"), null, { timeout: 30000 });
  const after = await names(host);
  check(!after.includes("Guesty") && after.length === 8, "when the guest leaves, a bot takes their place");

  // Quick Play: the first opens the public room and starts against bots; the second joins it in place of a bot.
  const qa = await open("Quicka", url);
  await qa.waitForFunction(() => !document.getElementById("quick").disabled, null, { timeout: 120000 });
  await qa.evaluate(() => window.afterglow.quick());
  await qa.waitForFunction(() => window.afterglow.room() === "QPAA" && window.afterglow.started(), null, { timeout: 30000 });
  check(true, "the first to press Quick Play opens room QPAA and starts at once");
  const qb = await open("Quickb", url);
  await qb.waitForFunction(() => !document.getElementById("quick").disabled, null, { timeout: 120000 });
  await qb.evaluate(() => window.afterglow.quick());
  await qb.waitForFunction(() => window.afterglow.started(), null, { timeout: 30000 });
  await qb.waitForTimeout(1500);
  const qn = await names(qb);
  check(qn.includes("Quicka") && qn.includes("Quickb") && qn.length === 10, `the second joins the same Breach match (${qn.join(", ")})`);
  check(await qb.evaluate(() => window.afterglow.inQuick() && document.getElementById("menu").hidden), "and goes straight into play");
  check(errors.length === 0, `no page errors${errors.length ? ": " + errors.join(" | ") : ""}`);
} catch (e) {
  check(false, String(e));
  if (errors.length) console.log(errors.join("\n"));
} finally {
  await browser.close();
  server.close();
  broker.close?.();
}
process.exit(failed ? 1 : 0);
