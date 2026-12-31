// The piece's sounds: WAV files beside the page, decoded once on load and
// played through Web Audio.
//
// Decoding uses an OfflineAudioContext, which needs no gesture from the
// reader, so the page knows on load whether every sound arrived. The
// context that plays starts on the reader's first move; until a browser
// lets it run, a sound is asked for and stays silent.

/** Fetch and decode each sound; reject naming the first file that fails. */
export async function loadSounds(names) {
  const decoder = new OfflineAudioContext(1, 1, 44100);
  const sounds = {};
  for (const name of names) {
    const file = `assets/${name}.wav`;
    const url = new URL(file, import.meta.url);
    let buffer;
    try {
      const r = await fetch(url);
      if (!r.ok) throw new Error(`${r.status}`);
      buffer = await decoder.decodeAudioData(await r.arrayBuffer());
    } catch (e) {
      throw new Error(file, { cause: e });
    }
    sounds[name] = buffer;
  }
  return new Player(sounds);
}

class Player {
  constructor(sounds) {
    this.sounds = sounds;
    this.context = null;
    this.muted = false;
  }

  /** Play a decoded sound; returns whether it was asked for. */
  play(name) {
    const buffer = this.sounds[name];
    if (!buffer || this.muted) return false;
    this.context ??= new AudioContext();
    if (this.context.state === "suspended") this.context.resume().catch(() => {});
    const source = this.context.createBufferSource();
    source.buffer = buffer;
    source.connect(this.context.destination);
    source.start();
    return true;
  }
}
