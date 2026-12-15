// Ember Ferry: steer a ferry down a night river, catch embers to keep the
// lamp burning, dodge logs. The game runs entirely in the browser; the score
// table and tips come from the site's rows through ../shared/sitesync.js.
import { openSite, fallback, modelTable } from "../shared/sitesync.js";

// ---------- The game ----------

const W = 480;
const H = 400;
const BANK = 28; // width of each river bank
const FERRY_W = 56;
const FERRY_H = 22;
const FERRY_Y = H - 52;
const FERRY_SPEED = 280; // px per second
const LEVEL_SECONDS = 15;
const MAX_SCORE = 99999; // the manifest's cap for a score

const canvas = document.getElementById("river");
const ctx = canvas.getContext("2d");
const statusEl = document.getElementById("status");
const startBtn = document.getElementById("start");
const saveEl = document.getElementById("save");
const finalEl = document.getElementById("final");

const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)");

let state = "ready"; // ready | running | paused | over
let game = null;
let lastTime = 0;
let frame = 0;
const held = { left: false, right: false };
let dragX = null; // the pointer's x on the river while dragging, or null

function newGame() {
  return {
    x: W / 2,
    fuel: 100,
    embers: 0, // points from embers
    elapsed: 0,
    level: 1,
    things: [],
    spawnIn: 0.6,
    flash: 0,
    ripples: Array.from({ length: 18 }, () => ({ x: BANK + Math.random() * (W - 2 * BANK), y: Math.random() * H })),
  };
}

function score(g) {
  return Math.min(MAX_SCORE, g.embers + Math.floor(g.elapsed) * 5);
}

function riverSpeed(level) {
  return 110 + 20 * (level - 1);
}

function setStatus(text) {
  statusEl.textContent = text;
}

function start() {
  game = newGame();
  state = "running";
  saveEl.hidden = true;
  startBtn.textContent = "Pause";
  setStatus("Level 1. Catch the embers, dodge the logs.");
  lastTime = performance.now();
  canvas.focus({ preventScroll: true });
  loop();
}

function pause(reason) {
  if (state !== "running") return;
  state = "paused";
  startBtn.textContent = "Resume";
  setStatus(reason || "Paused. Press space or Resume to go on.");
  draw();
}

function resume() {
  if (state !== "paused") return;
  state = "running";
  startBtn.textContent = "Pause";
  setStatus(`Level ${game.level}.`);
  canvas.focus({ preventScroll: true });
  lastTime = performance.now();
  loop();
}

function end() {
  state = "over";
  startBtn.textContent = "Play again";
  const s = score(game);
  setStatus(`The lamp went out. Score ${s}, level ${game.level}. Press space or Play again.`);
  finalEl.textContent = `Your score: ${s} at level ${game.level}.`;
  saveEl.hidden = false;
  draw();
}

function primary() {
  if (state === "ready" || state === "over") start();
  else if (state === "running") pause();
  else resume();
}

function spawn(g) {
  const lo = BANK + 12;
  const hi = W - BANK - 12;
  const r = Math.random();
  if (r < 0.34) {
    // A log; from level 4 logs come in pairs with a gap between them.
    const w = 60 + Math.random() * 40;
    if (g.level >= 4 && Math.random() < 0.6) {
      const gap = 90;
      const gx = lo + w + Math.random() * (hi - lo - 2 * w - gap);
      g.things.push({ kind: "log", x: gx - w / 2, y: -20, w, h: 16 });
      g.things.push({ kind: "log", x: gx + gap + w / 2, y: -20, w, h: 16 });
    } else {
      g.things.push({ kind: "log", x: lo + w / 2 + Math.random() * (hi - lo - w), y: -20, w, h: 16 });
    }
  } else if (r < 0.42) {
    g.things.push({ kind: "gold", x: lo + Math.random() * (hi - lo), y: -14, r: 10 });
  } else {
    g.things.push({ kind: "ember", x: lo + Math.random() * (hi - lo), y: -10, r: 7 });
  }
}

function hits(g, t) {
  const fx = g.x - FERRY_W / 2;
  const fy = FERRY_Y - FERRY_H / 2;
  if (t.kind === "log") {
    return t.x - t.w / 2 < fx + FERRY_W && t.x + t.w / 2 > fx && t.y - t.h / 2 < fy + FERRY_H && t.y + t.h / 2 > fy;
  }
  const cx = Math.max(fx, Math.min(t.x, fx + FERRY_W));
  const cy = Math.max(fy - 14, Math.min(t.y, fy + FERRY_H)); // the lamp reaches above the hull
  return (t.x - cx) ** 2 + (t.y - cy) ** 2 < t.r ** 2;
}

function update(dt) {
  const g = game;
  g.elapsed += dt;
  const level = 1 + Math.floor(g.elapsed / LEVEL_SECONDS);
  if (level !== g.level) {
    g.level = level;
    setStatus(`Level ${level}. The river runs faster.`);
  }

  // Steering: keys and buttons move at a fixed speed; a drag follows the pointer.
  let dir = (held.right ? 1 : 0) - (held.left ? 1 : 0);
  if (dragX !== null && dir === 0) {
    const d = dragX - g.x;
    dir = Math.abs(d) < 4 ? 0 : Math.sign(d) * Math.min(1, Math.abs(d) / 30);
  }
  g.x = Math.max(BANK + FERRY_W / 2, Math.min(W - BANK - FERRY_W / 2, g.x + dir * FERRY_SPEED * dt));

  // The lamp burns down, a little faster each level.
  g.fuel -= (6 + 0.6 * (g.level - 1)) * dt;

  const v = riverSpeed(g.level);
  g.spawnIn -= dt;
  if (g.spawnIn <= 0) {
    spawn(g);
    g.spawnIn = Math.max(0.35, 0.9 - 0.06 * (g.level - 1)) * (0.7 + Math.random() * 0.6);
  }
  for (const t of g.things) t.y += v * dt;
  g.things = g.things.filter((t) => {
    if (t.y > H + 30) return false;
    if (!hits(g, t)) return true;
    if (t.kind === "ember") { g.embers += 10; g.fuel += 12; }
    else if (t.kind === "gold") { g.embers += 50; g.fuel += 45; }
    else { g.fuel -= 30; g.flash = 0.25; }
    return false;
  });
  g.fuel = Math.min(100, g.fuel);
  g.flash = Math.max(0, g.flash - dt);
  for (const r of g.ripples) {
    r.y += v * 0.6 * dt;
    if (r.y > H) { r.y = -4; r.x = BANK + Math.random() * (W - 2 * BANK); }
  }
  if (g.fuel <= 0) { g.fuel = 0; end(); }
}

function loop() {
  cancelAnimationFrame(frame);
  frame = requestAnimationFrame(function tick(now) {
    if (state !== "running") return;
    const dt = Math.max(0, Math.min(0.05, (now - lastTime) / 1000));
    lastTime = now;
    update(dt);
    draw();
    if (state === "running") frame = requestAnimationFrame(tick);
  });
}

// ---------- Drawing ----------

function fitCanvas() {
  const ratio = Math.min(2, window.devicePixelRatio || 1);
  canvas.width = W * ratio;
  canvas.height = H * ratio;
  ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
  draw();
}

function drawRiver(g) {
  const water = ctx.createLinearGradient(0, 0, 0, H);
  water.addColorStop(0, "#081521");
  water.addColorStop(1, "#10304a");
  ctx.fillStyle = water;
  ctx.fillRect(0, 0, W, H);
  ctx.fillStyle = "#16261a";
  ctx.fillRect(0, 0, BANK, H);
  ctx.fillRect(W - BANK, 0, BANK, H);
  // Ripples drift with the current; with reduced motion they stay still.
  ctx.strokeStyle = "rgba(160, 200, 230, 0.18)";
  ctx.lineWidth = 2;
  const rs = g ? g.ripples : [];
  for (const r of rs) {
    const y = reducedMotion.matches ? (r.x * 7) % H : r.y;
    ctx.beginPath();
    ctx.moveTo(r.x - 8, y);
    ctx.lineTo(r.x + 8, y);
    ctx.stroke();
  }
}

function drawThing(t) {
  if (t.kind === "log") {
    ctx.fillStyle = "#6b4a2e";
    ctx.strokeStyle = "#3d2a19";
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.roundRect(t.x - t.w / 2, t.y - t.h / 2, t.w, t.h, 7);
    ctx.fill();
    ctx.stroke();
    ctx.fillStyle = "#8a6440";
    ctx.beginPath();
    ctx.ellipse(t.x + t.w / 2 - 6, t.y, 4, 6, 0, 0, Math.PI * 2);
    ctx.fill();
    return;
  }
  const gold = t.kind === "gold";
  const glow = ctx.createRadialGradient(t.x, t.y, 1, t.x, t.y, t.r * 2.4);
  glow.addColorStop(0, gold ? "rgba(255, 230, 120, 0.9)" : "rgba(255, 150, 60, 0.85)");
  glow.addColorStop(1, "rgba(255, 120, 40, 0)");
  ctx.fillStyle = glow;
  ctx.beginPath();
  ctx.arc(t.x, t.y, t.r * 2.4, 0, Math.PI * 2);
  ctx.fill();
  ctx.fillStyle = gold ? "#ffe27a" : "#ff9a3c";
  ctx.beginPath();
  ctx.arc(t.x, t.y, t.r, 0, Math.PI * 2);
  ctx.fill();
}

function drawFerry(g) {
  const x = g.x;
  const y = FERRY_Y;
  const lit = g.fuel / 100;
  // Lamp glow, larger with more fuel.
  const glow = ctx.createRadialGradient(x, y - 16, 2, x, y - 16, 20 + 50 * lit);
  glow.addColorStop(0, `rgba(255, 210, 120, ${0.25 + 0.45 * lit})`);
  glow.addColorStop(1, "rgba(255, 210, 120, 0)");
  ctx.fillStyle = glow;
  ctx.beginPath();
  ctx.arc(x, y - 16, 20 + 50 * lit, 0, Math.PI * 2);
  ctx.fill();
  // Hull.
  ctx.fillStyle = "#c9b48a";
  ctx.strokeStyle = "#5c4a2c";
  ctx.lineWidth = 2;
  ctx.beginPath();
  ctx.moveTo(x - FERRY_W / 2, y - FERRY_H / 2);
  ctx.lineTo(x + FERRY_W / 2, y - FERRY_H / 2);
  ctx.lineTo(x + FERRY_W / 2 - 8, y + FERRY_H / 2);
  ctx.lineTo(x - FERRY_W / 2 + 8, y + FERRY_H / 2);
  ctx.closePath();
  ctx.fill();
  ctx.stroke();
  // Lamp post and lamp.
  ctx.strokeStyle = "#3a3a3a";
  ctx.beginPath();
  ctx.moveTo(x, y - FERRY_H / 2);
  ctx.lineTo(x, y - 20);
  ctx.stroke();
  ctx.fillStyle = lit > 0 ? "#ffd27a" : "#555";
  ctx.fillRect(x - 5, y - 28, 10, 10);
}

// On a narrow screen the canvas is drawn smaller than 480px, so its text is
// drawn larger to stay readable: about 12px or more on a phone.
function textScale() {
  const shown = canvas.clientWidth || W;
  return Math.min(1.3, Math.max(1, (W / shown) * 0.9));
}

function drawHud(g) {
  const k = textScale();
  ctx.fillStyle = "rgba(0, 0, 0, 0.45)";
  ctx.fillRect(BANK + 6, 6, W - 2 * BANK - 12, 26);
  ctx.fillStyle = "#f3f0e6";
  ctx.font = `600 ${Math.round(14 * k)}px system-ui, sans-serif`;
  ctx.textBaseline = "middle";
  ctx.textAlign = "left";
  ctx.fillText(`Score ${score(g)}`, BANK + 14, 19);
  ctx.fillText(`Level ${g.level}`, BANK + 120, 19);
  ctx.textAlign = "right";
  ctx.fillText("Lamp", W - BANK - 116, 19);
  ctx.strokeStyle = "#f3f0e6";
  ctx.strokeRect(W - BANK - 110, 12, 96, 14);
  ctx.fillStyle = g.fuel > 25 ? "#ffc65c" : "#ff6b4a";
  ctx.fillRect(W - BANK - 108, 14, 92 * (g.fuel / 100), 10);
}

function drawBanner(title, line) {
  const k = textScale();
  ctx.fillStyle = "rgba(4, 10, 18, 0.72)";
  ctx.fillRect(BANK + 20, H / 2 - 54, W - 2 * BANK - 40, 108);
  ctx.fillStyle = "#f3f0e6";
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.font = `700 ${Math.round(26 * k)}px system-ui, sans-serif`;
  ctx.fillText(title, W / 2, H / 2 - 18);
  ctx.font = `${Math.round(15 * k)}px system-ui, sans-serif`;
  ctx.fillText(line, W / 2, H / 2 + 20);
}

function draw() {
  const g = game || newGame();
  drawRiver(g);
  for (const t of g.things) drawThing(t);
  drawFerry(g);
  drawHud(g);
  if (g.flash > 0 && !reducedMotion.matches) {
    ctx.fillStyle = `rgba(255, 80, 60, ${g.flash})`;
    ctx.fillRect(0, 0, W, H);
  }
  if (state === "ready") drawBanner("Ember Ferry", "Press space or Start");
  else if (state === "paused") drawBanner("Paused", "Press space or Resume");
  else if (state === "over") drawBanner(`Score ${score(g)}`, "The lamp went out. Space plays again.");
}

// ---------- Input ----------

const KEYS_LEFT = new Set(["ArrowLeft", "a", "A"]);
const KEYS_RIGHT = new Set(["ArrowRight", "d", "D"]);

function within(target, selector) {
  return target instanceof HTMLElement && target.closest(selector);
}

document.addEventListener("keydown", (e) => {
  // Leave keys alone while the reader types, and leave space and Enter to a focused control.
  if (within(e.target, "input, textarea, select")) return;
  if ((e.key === " " || e.key === "Enter") && within(e.target, "button, a, summary")) return;
  if (KEYS_LEFT.has(e.key)) { held.left = true; if (state === "running" || e.key === "ArrowLeft" && e.target === canvas) e.preventDefault(); }
  else if (KEYS_RIGHT.has(e.key)) { held.right = true; if (state === "running" || e.key === "ArrowRight" && e.target === canvas) e.preventDefault(); }
  else if (e.key === " " || (e.key === "Enter" && e.target === canvas)) { e.preventDefault(); if (!e.repeat) primary(); }
  else if ((e.key === "p" || e.key === "P") && state === "running") pause();
});
document.addEventListener("keyup", (e) => {
  if (KEYS_LEFT.has(e.key)) held.left = false;
  if (KEYS_RIGHT.has(e.key)) held.right = false;
});

startBtn.addEventListener("click", primary);

function holdButton(btn, side) {
  const on = (e) => { e.preventDefault(); held[side] = true; btn.classList.add("held"); if (state === "ready" || state === "over") start(); };
  const off = () => { held[side] = false; btn.classList.remove("held"); };
  btn.addEventListener("pointerdown", on);
  for (const ev of ["pointerup", "pointerleave", "pointercancel"]) btn.addEventListener(ev, off);
  btn.addEventListener("contextmenu", (e) => e.preventDefault());
}
holdButton(document.getElementById("left"), "left");
holdButton(document.getElementById("right"), "right");

function riverX(e) {
  const box = canvas.getBoundingClientRect();
  return ((e.clientX - box.left) / box.width) * W;
}
canvas.addEventListener("pointerdown", (e) => {
  canvas.setPointerCapture(e.pointerId);
  dragX = riverX(e);
  if (state === "ready" || state === "over") start();
  else if (state === "paused") resume();
});
canvas.addEventListener("pointermove", (e) => { if (dragX !== null) dragX = riverX(e); });
for (const ev of ["pointerup", "pointercancel"]) canvas.addEventListener(ev, () => { dragX = null; });

// Stop when the reader looks away: a hidden tab or a window that lost focus.
document.addEventListener("visibilitychange", () => { if (document.hidden) pause("Paused while the page was hidden."); });
window.addEventListener("blur", () => {
  held.left = held.right = false;
  pause("Paused while the window was in the background.");
});
window.addEventListener("resize", fitCanvas);
reducedMotion.addEventListener("change", draw);

fitCanvas();

// ---------- Rows through sitesync ----------

function el(tag, props = {}, ...children) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === "class") e.className = v;
    else e.setAttribute(k, v);
  }
  for (const c of children) e.append(c); // strings become text nodes
  return e;
}

function originLabel(site, row) {
  return el("span", { class: "origin" }, site.origin(row));
}

function renderScores(site) {
  const box = document.getElementById("scores");
  const rows = site.rows("scores")
    .filter((r) => Number.isInteger(r.score))
    .sort((a, b) => b.score - a.score || a.created_at.localeCompare(b.created_at))
    .slice(0, 10);
  if (rows.length === 0) {
    box.replaceChildren(el("p", { class: "sitesync-muted" }, "No scores yet."));
    return;
  }
  const head = el("tr", {},
    el("th", { scope: "col", class: "num" }, "#"),
    el("th", { scope: "col" }, "Player"),
    el("th", { scope: "col", class: "num" }, "Score"),
    el("th", { scope: "col", class: "num" }, "Level"),
    el("th", { scope: "col" }, "Origin"));
  const body = rows.map((r, i) => el("tr", {},
    el("td", { class: "num" }, String(i + 1)),
    el("td", {}, String(r.player)),
    el("td", { class: "num" }, String(r.score)),
    el("td", { class: "num" }, r.level == null ? "" : String(r.level)),
    el("td", {}, originLabel(site, r))));
  box.replaceChildren(el("table", { class: "score-table" }, el("thead", {}, head), el("tbody", {}, ...body)));
}

function renderTips(site) {
  const list = document.getElementById("tips");
  const rows = site.rows("tips").reverse(); // newest first
  if (rows.length === 0) {
    list.replaceChildren(el("li", { class: "sitesync-muted" }, "No tips yet."));
    return;
  }
  list.replaceChildren(...rows.map((r) => el("li", {},
    el("p", {}, String(r.text)),
    el("span", { class: "sitesync-muted" }, `${r.author_name || "someone"} `),
    originLabel(site, r))));
}

// The tip box: on a `form` copy, the shared fallback's issue form link is
// kept up to date with the text typed so far.
function setUpTipBox(site) {
  const text = document.getElementById("tip-text");
  const count = document.getElementById("tip-count");
  const box = document.getElementById("tip-box");
  const access = site.access("tips");
  const shown = fallback(site, "tips", {});
  if (shown) box.replaceChildren(shown);
  else box.replaceChildren(el("p", { class: "sitesync-muted" }, "This copy stores tips itself; this build of the demo has no store connected."));
  const link = box.querySelector("a.sitesync-button");
  if (link) link.textContent = "Open the issue form with this tip";
  const sync = () => {
    count.textContent = `${text.value.length} / 280`;
    if (access.mode === "form" && link) {
      const t = text.value.trim();
      const url = site.formUrl("tips", t ? { text: t } : {});
      if (url) link.href = url;
    }
  };
  text.addEventListener("input", sync);
  sync();
}

function setUpSaveBox(site) {
  const shown = fallback(site, "scores");
  const box = document.getElementById("save-box");
  if (shown) box.replaceChildren(shown);
  else box.replaceChildren(el("p", { class: "sitesync-muted" }, "This copy stores scores itself; this build of the demo has no store connected."));
}

openSite()
  .then((site) => {
    renderScores(site);
    renderTips(site);
    setUpTipBox(site);
    setUpSaveBox(site);
    document.getElementById("model").replaceChildren(modelTable(site));
  })
  .catch((err) => {
    const msg = `The site's rows could not be loaded (${err.message}). The game still plays.`;
    for (const id of ["scores", "tip-box", "save-box", "model"]) {
      document.getElementById(id).replaceChildren(el("p", { class: "sitesync-muted" }, msg));
    }
    document.getElementById("tips").replaceChildren();
  });
