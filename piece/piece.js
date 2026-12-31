// The canal lock piece: draws the lock, takes the reader's moves and
// plays the sounds. The rules are in lock.js and the sounds in sound.js.
//
// <body data-piece> says how loading went: "loading", "ready" once the
// boat image and both sounds decoded, or "failed:<file>" naming the first
// file that did not load. <body data-sounds> lists each sound the piece
// asked to play, in order.
import { HIGH, LOW, act, start } from "./lock.js";
import { loadSounds } from "./sound.js";

const KEYS = { f: "fill", d: "drain", l: "lower", u: "upper", r: "row" };

const $ = (id) => document.getElementById(id);
const body = document.body;
const scene = $("scene");
const boat = $("boat");
const say = $("say");
const movesOut = $("moves");

// The drawing's coordinates: water at mark m sits at y = 140 - 18m, and
// the boat stands in one of three places along x.
const waterY = (mark) => 140 - 18 * mark;
const BOAT_X = { below: 52, chamber: 160, above: 268 };

let state = start();
let player = null;
const asked = [];

function draw() {
  $("water-low").setAttribute("y", waterY(LOW));
  $("water-high").setAttribute("y", waterY(HIGH));
  const chamber = $("water-chamber");
  chamber.setAttribute("y", waterY(state.chamber));
  chamber.setAttribute("height", 150 - waterY(state.chamber));
  for (const g of ["lower", "upper"]) {
    $(`gate-${g}`).classList.toggle("open", state[g] === "open");
    $(`btn-${g}`).textContent = state[g] === "open" ? `Shut ${g} gate` : `Open ${g} gate`;
  }
  const level = state.boat === "below" ? LOW : state.boat === "above" ? HIGH : state.chamber;
  // The boat is 16% of the drawing wide, 51.2 by 25.6 units; its hull sits
  // on the water line.
  boat.style.left = `${((BOAT_X[state.boat] - 25.6) / 320) * 100}%`;
  boat.style.top = `${((waterY(level) - 21) / 160) * 100}%`;
  movesOut.textContent = String(state.moves);
  scene.setAttribute("aria-label", describe());
  body.dataset.boat = state.boat;
  body.dataset.done = state.done ? "yes" : "no";
}

function describe() {
  const where = { below: "below the lock", chamber: "in the chamber", above: "above the lock" }[state.boat];
  return `The boat is ${where}. The chamber's water is at mark ${state.chamber} of ${LOW} to ${HIGH}. The lower gate is ${state.lower}; the upper gate is ${state.upper}.`;
}

function move(name) {
  const r = act(state, name);
  state = r.state;
  say.textContent = r.say;
  if (r.sound && player) {
    asked.push(r.sound);
    body.dataset.sounds = asked.join(",");
    player.play(r.sound);
  }
  draw();
}

function restart() {
  state = start();
  say.textContent = "A new boat waits below the lock.";
  draw();
}

for (const b of document.querySelectorAll("[data-move]")) {
  b.addEventListener("click", () => move(b.dataset.move));
}
$("again").addEventListener("click", restart);
$("mute").addEventListener("click", () => {
  if (!player) return;
  player.muted = !player.muted;
  $("mute").setAttribute("aria-pressed", String(player.muted));
  $("mute").textContent = player.muted ? "Sound off" : "Sound on";
});
document.addEventListener("keydown", (e) => {
  if (e.ctrlKey || e.metaKey || e.altKey || e.target.closest("button, input, textarea")) return;
  const m = KEYS[e.key.toLowerCase()];
  if (m) {
    e.preventDefault();
    move(m);
  }
});

async function load() {
  body.dataset.piece = "loading";
  draw();
  try {
    try {
      await boat.decode();
    } catch (e) {
      throw new Error("assets/boat.png", { cause: e });
    }
    player = await loadSounds(["chime", "knock"]);
  } catch (e) {
    body.dataset.piece = `failed:${e.message}`;
    say.textContent = `The piece could not load ${e.message}.`;
    return;
  }
  for (const b of document.querySelectorAll(".lock-controls button")) b.disabled = false;
  body.dataset.piece = "ready";
}

load();
