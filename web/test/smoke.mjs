// Smoke test of the built game in headless Chromium (WebGL2 through SwiftShader): it starts, draws, and the
// player walks forward when W is held. Writes screenshots to the folder given as the first argument.
//
//   bash build.sh && node test/smoke.mjs [out-dir]
import { createRequire } from "node:module";
import http from "node:http";
import fs from "node:fs";
import path from "node:path";

const require = createRequire(import.meta.url);
const { chromium } = require("playwright");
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
const url = `http://localhost:${server.address().port}/`;

const browser = await chromium.launch({ args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist"] });
const page = await browser.newPage({ viewport: { width: 960, height: 540 } });
// The software GPU here is slow at full resolution: run the checks on the Performance setting (QUALITY=n to change).
await page.addInitScript((q) => localStorage.setItem("afterglow-quality", q), process.env.QUALITY ?? "0");
const errors = [];
page.on("pageerror", (e) => errors.push(String(e)));
page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
let failed = false;
const check = (ok, what) => {
  console.log(`${ok ? "ok  " : "FAIL"} ${what}`);
  failed ||= !ok;
};
try {
  await page.goto(url);
  await page.waitForFunction(() => !document.getElementById("play").disabled, null, { timeout: 120000 });
  check(true, `game started on ${await page.evaluate(() => window.afterglow.backend)}`);
  await page.screenshot({ path: path.join(out, "menu.png") });
  await page.evaluate(() => { window.afterglow.setup("tdm", "neon"); window.afterglow.play(); });
  await page.waitForTimeout(1500);
  const before = await page.evaluate(() => Array.from(window.afterglow.game.status()));
  await page.screenshot({ path: path.join(out, "spawn.png") });
  await page.keyboard.down("KeyW");
  await page.keyboard.down("ShiftLeft");
  await page.waitForTimeout(2500);
  const moving = await page.evaluate(() => Array.from(window.afterglow.game.status()));
  await page.keyboard.up("ShiftLeft");
  await page.keyboard.up("KeyW");
  await page.screenshot({ path: path.join(out, "walked.png") });
  console.log(`     from x=${before[0].toFixed(2)} to x=${moving[0].toFixed(2)}, speed ${moving[3].toFixed(2)} m/s`);
  check(before[2] > -0.01 && before[2] < 0.2, "player stands on the street");
  check(moving[0] - before[0] > 3, "holding W (and Shift) walks the player down the street");
  // Shooting: hold the trigger for a second; the magazine empties shot by shot.
  await page.evaluate(() => window.afterglow.trigger(true));
  await page.waitForTimeout(700);
  await page.screenshot({ path: path.join(out, "firing.png") });
  await page.evaluate(() => window.afterglow.trigger(false));
  const ammo = await page.evaluate(() => window.afterglow.game.hud()[1]);
  check(ammo < 30, `holding the trigger fires (${ammo} rounds left)`);
  check(await page.evaluate(() => !document.getElementById("hud").hidden), "the HUD shows while playing");
  // Guns: change to the sniper (slot 4) and aim down its scope.
  await page.evaluate(() => window.afterglow.select(4));
  await page.waitForTimeout(600);
  await page.evaluate(() => window.afterglow.aim(true));
  await page.waitForTimeout(300);
  const gun = await page.evaluate(() => Array.from(window.afterglow.game.hud()));
  await page.screenshot({ path: path.join(out, "scoped.png") });
  await page.evaluate(() => window.afterglow.aim(false));
  check(gun[17] === 3 && gun[2] === 5, `key 4 changes to the Rail Sniper (slot ${gun[17]}, magazine ${gun[2]})`);
  check(gun[18] > 3, `right mouse zooms the sniper (zoom ${gun[18]})`);
  await page.evaluate(() => window.afterglow.select(3));
  await page.waitForTimeout(600);
  await page.evaluate(() => window.afterglow.trigger(true));
  await page.waitForTimeout(150);
  await page.evaluate(() => window.afterglow.trigger(false));
  await page.waitForTimeout(100);
  await page.screenshot({ path: path.join(out, "scattergun.png") });
  const sg = await page.evaluate(() => Array.from(window.afterglow.game.hud()));
  console.log(`     health ${sg[0]}, respawn ${sg[13]}`);
  check(sg[17] === 2 && sg[1] === 5, `the Scattergun fires once per pull (${sg[1]} of ${sg[2]} shells left)`);
  await page.evaluate(() => window.afterglow.select(1));
  // The bots fight on their own: within half a minute somebody scores.
  await page.waitForFunction(() => { const h = window.afterglow.game.hud(); return h[4] + h[5] > 0; }, null, { timeout: 60000 }).catch(() => {});
  const hud = await page.evaluate(() => Array.from(window.afterglow.game.hud()));
  check(hud[4] + hud[5] > 0, `bots fight and score (${hud[4]} : ${hud[5]})`);
  await page.screenshot({ path: path.join(out, "match.png") });
  // The frame is not blank: plenty of distinct colours.
  const shot = await page.screenshot();
  check(shot.length > 60000, `frame has detail (${shot.length} byte PNG)`);
  // Rounds: buying first (held in spawn, the buy menu open), then the fight.
  await page.evaluate(() => { window.afterglow.setup("rounds", "plaza"); window.afterglow.play(); });
  await page.waitForTimeout(800);
  const r0 = await page.evaluate(() => Array.from(window.afterglow.game.hud()));
  check(r0[19] === 2 && r0[22] === 0 && r0[21] === 800, `Rounds starts with buying and 800 credits (mode ${r0[19]}, phase ${r0[22]}, credits ${r0[21]})`);
  check(await page.evaluate(() => !document.getElementById("buy").hidden), "the buy menu opens");
  await page.screenshot({ path: path.join(out, "buy-menu.png") });
  await page.evaluate(() => window.afterglow.buy(7));
  await page.waitForTimeout(300);
  const r1 = await page.evaluate(() => [Array.from(window.afterglow.game.slots()), window.afterglow.game.hud()[21]]);
  check(r1[0].includes(7) && r1[1] === 100, `buying the Hand Cannon (slots ${r1[0]}, credits ${r1[1]})`);
  await page.waitForFunction(() => window.afterglow.game.hud()[22] === 1, null, { timeout: 40000 }).catch(() => {});
  check(await page.evaluate(() => window.afterglow.game.hud()[22] === 1 && document.getElementById("buy").hidden), "the fight starts and the buy menu closes");
  await page.waitForTimeout(4000);
  await page.screenshot({ path: path.join(out, "rounds-fight.png") });
  // Every map loads and the player stands on it.
  for (const id of ["terminal", "freight", "plaza", "underpass", "rooftops", "neon"]) {
    await page.evaluate((id) => { window.afterglow.setup("ffa", id); window.afterglow.play(); }, id);
    await page.waitForTimeout(800);
    const st = await page.evaluate(() => Array.from(window.afterglow.game.status()));
    await page.screenshot({ path: path.join(out, `map-${id}.png`) });
    check(Math.abs(st[2]) < 0.5, `${id} loads and the player stands on it (z ${st[2].toFixed(2)})`);
  }
  check(errors.length === 0, `no page errors${errors.length ? ": " + errors.join(" | ") : ""}`);
} catch (e) {
  check(false, String(e));
  if (errors.length) console.log(errors.join("\n"));
} finally {
  await browser.close();
  server.close();
}
process.exit(failed ? 1 : 0);
