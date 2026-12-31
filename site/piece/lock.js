// The canal lock's rules, with no page and no sound, so node --test can
// play them. A move returns the next state, the sound to play and a line
// for the reader; a refused move leaves the state as it was.

/** The water level below the lock and above it. */
export const LOW = 1;
export const HIGH = 5;

/** The moves a reader can make. */
export const MOVES = ["fill", "drain", "lower", "upper", "row"];

/** A new game: the boat waits below, the chamber is low, both gates shut. */
export function start() {
  return { chamber: LOW, lower: "shut", upper: "shut", boat: "below", moves: 0, done: false };
}

function refuse(state, say) {
  return { state, sound: "knock", say };
}

function ok(state, say, sound = null) {
  return { state: { ...state, moves: state.moves + 1 }, sound, say };
}

/** Make `move` on `state`. */
export function act(state, move) {
  if (state.done) return refuse(state, "The boat is through. Start again to bring another.");
  const gatesShut = state.lower === "shut" && state.upper === "shut";
  switch (move) {
    case "fill":
      if (!gatesShut) return refuse(state, "Shut both gates first, or the water runs straight through.");
      if (state.chamber >= HIGH) return refuse(state, "The chamber is as high as the water above.");
      return ok({ ...state, chamber: state.chamber + 1 }, levelSay(state.chamber + 1));
    case "drain":
      if (!gatesShut) return refuse(state, "Shut both gates first, or the water runs straight through.");
      if (state.chamber <= LOW) return refuse(state, "The chamber is as low as the water below.");
      return ok({ ...state, chamber: state.chamber - 1 }, levelSay(state.chamber - 1));
    case "lower":
      return gate(state, "lower", LOW, "below");
    case "upper":
      return gate(state, "upper", HIGH, "above");
    case "row":
      return row(state);
    default:
      throw new Error(`no move ${move}`);
  }
}

function levelSay(level) {
  if (level === HIGH) return "The chamber is level with the water above.";
  if (level === LOW) return "The chamber is level with the water below.";
  return `The chamber's water is at mark ${level}.`;
}

// A gate opens only when the water on both sides of it is level, and
// shuts at any time.
function gate(state, which, level, side) {
  const name = which === "lower" ? "lower gate" : "upper gate";
  if (state[which] === "open") {
    return ok({ ...state, [which]: "shut" }, `The ${name} swings shut.`);
  }
  if (state.chamber !== level) {
    return refuse(state, `The water ${side} pushes the ${name} shut; bring the chamber level with it first.`);
  }
  return ok({ ...state, [which]: "open" }, `The ${name} swings open.`, "chime");
}

function row(state) {
  if (state.boat === "below") {
    if (state.lower !== "open") return refuse(state, "The boat bumps the lower gate.");
    return ok({ ...state, boat: "chamber" }, "The boat rows into the chamber.");
  }
  if (state.upper !== "open") return refuse(state, "The boat bumps the upper gate.");
  const next = ok({ ...state, boat: "above", done: true }, "");
  next.say = `The boat rows out above the lock in ${next.state.moves} moves.`;
  next.sound = "chime";
  return next;
}

/** The fewest moves that bring the boat through. */
export const BEST = ["lower", "row", "lower", "fill", "fill", "fill", "fill", "upper", "row"];
