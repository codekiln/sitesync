// The canal lock's rules in site/piece/lock.js.
import { test } from "node:test";
import assert from "node:assert/strict";
import { BEST, HIGH, LOW, act, start } from "../../site/piece/lock.js";

function play(moves) {
  let s = start();
  const sounds = [];
  for (const m of moves) {
    const r = act(s, m);
    s = r.state;
    sounds.push(r.sound);
  }
  return { s, sounds };
}

test("the best line brings the boat through in nine moves", () => {
  const { s, sounds } = play(BEST);
  assert.equal(s.done, true);
  assert.equal(s.boat, "above");
  assert.equal(s.moves, 9);
  assert.equal(s.chamber, HIGH);
  assert.ok(!sounds.includes("knock"));
  assert.equal(sounds.at(-1), "chime");
});

test("a gate opens only when the water on both sides is level", () => {
  const r = act(start(), "upper");
  assert.equal(r.sound, "knock");
  assert.deepEqual(r.state, start());
  assert.equal(act(start(), "lower").state.lower, "open");
});

test("water moves only with both gates shut", () => {
  const open = act(start(), "lower").state;
  for (const m of ["fill", "drain"]) {
    const r = act(open, m);
    assert.equal(r.sound, "knock");
    assert.equal(r.state.chamber, LOW);
  }
});

test("the chamber stays between the two levels", () => {
  assert.equal(act(start(), "drain").sound, "knock");
  const { s } = play(["fill", "fill", "fill", "fill"]);
  assert.equal(s.chamber, HIGH);
  assert.equal(act(s, "fill").sound, "knock");
});

test("the boat rows only through an open gate", () => {
  assert.equal(act(start(), "row").sound, "knock");
  const { s } = play(["lower", "row", "lower"]);
  assert.equal(s.boat, "chamber");
  assert.equal(act(s, "row").sound, "knock");
});

test("a refused move costs no move", () => {
  const r = act(start(), "row");
  assert.equal(r.state.moves, 0);
});

test("a finished game refuses every move", () => {
  const { s } = play(BEST);
  assert.equal(act(s, "drain").sound, "knock");
});

test("an unknown move is an error", () => {
  assert.throws(() => act(start(), "jump"));
});
