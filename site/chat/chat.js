// The chat demo. Reads the site's rows with the shared sitesync module and
// shows, for each control, what the manifest allows on this copy.
// Row text is inserted with textContent only.

import { openSite, el, fallback, keepDraft, modelTable, mutationId, timeElement } from "../shared/sitesync.js";

const EMOJI = {
  "thumbs-up": "\u{1F44D}",
  heart: "❤️",
  laugh: "\u{1F604}",
  party: "\u{1F389}",
  eyes: "\u{1F440}",
  check: "✅",
};

const $ = (id) => document.getElementById(id);

const state = {
  site: null,
  channel: null,
  // Rows added on this page in a copy that can write. They last until the
  // page reloads unless `writer` also saves them.
  localMessages: [],
  // The writer for the reader's own messages: on a Claude artifact, into
  // the reader's document; on a ChatGPT Site, through the outbox to the
  // Site's write route. The browser module gives none on a published copy,
  // so it is null there; see "How a page saves a row" in docs/adapters.md.
  writer: null,
  localReactions: [],
  // The message whose reaction fallback is open, on a copy that cannot write.
  reactionNoteFor: null,
  // The composer's unsent text, kept across a reload for a newer build.
  draft: null,
};

function channels() {
  return state.site.rows("channels");
}

function messages() {
  return [...state.site.rows("messages"), ...state.localMessages]
    .filter((m) => m.channel === state.channel);
}

function reactionsFor(messageId) {
  const counts = new Map();
  for (const r of [...state.site.rows("reactions"), ...state.localReactions]) {
    if (r.message !== messageId || !(r.emoji in EMOJI)) continue;
    if (!counts.has(r.emoji)) counts.set(r.emoji, []);
    counts.get(r.emoji).push(r.author_name || "someone");
  }
  return counts;
}

function pickChannel(id, focus = false) {
  if (!channels().some((c) => c.id === id)) id = channels()[0]?.id || null;
  state.channel = id;
  state.reactionNoteFor = null;
  const row = channels().find((c) => c.id === id);
  if (row && location.hash !== `#${row.name}`) history.replaceState(null, "", `#${row.name}`);
  render();
  if (focus) $("room-name").focus();
}

function renderChannels() {
  const list = $("channel-list");
  list.replaceChildren(...channels().map((c) => {
    const here = c.id === state.channel;
    const b = el("button", {
      type: "button",
      class: "chat-channel",
      onclick: () => pickChannel(c.id, true),
    }, el("span", { "aria-hidden": "true", text: "# " }), el("span", { text: c.name }));
    if (here) b.setAttribute("aria-current", "true");
    return el("li", {}, b);
  }));
}

function renderReactions(m) {
  const site = state.site;
  const access = site.access("reactions");
  const box = el("div", { class: "chat-reactions" });
  const counts = reactionsFor(m.id);
  for (const [emoji, who] of counts) {
    box.append(el("button", {
      type: "button",
      class: "chat-reaction",
      title: `${emoji}: ${who.join(", ")}`,
      "aria-label": `${emoji}, ${who.length}: ${who.join(", ")}`,
      "data-focus": `${m.id} ${emoji}`,
      onclick: () => react(m, emoji),
    }, el("span", { "aria-hidden": "true", text: EMOJI[emoji] }), el("span", { text: ` ${who.length}` })));
  }
  const add = el("button", {
    type: "button",
    class: "chat-reaction chat-react-add",
    "aria-expanded": String(state.reactionNoteFor === m.id),
    "data-focus": `${m.id} add`,
    onclick: () => react(m, null),
  }, "React");
  box.append(add);
  if (access.mode !== "write" && state.reactionNoteFor === m.id) {
    box.append(fallback(site, "reactions"));
  } else if (access.mode === "write" && state.reactionNoteFor === m.id) {
    const picker = el("div", { class: "chat-picker", role: "group", "aria-label": "Pick a reaction" });
    for (const [name, glyph] of Object.entries(EMOJI)) {
      picker.append(el("button", {
        type: "button", class: "chat-reaction", "aria-label": name, "data-focus": `${m.id} pick ${name}`,
        onclick: () => { state.reactionNoteFor = null; react(m, name); },
      }, glyph));
    }
    box.append(picker);
  }
  return box;
}

function react(m, emoji) {
  const access = state.site.access("reactions");
  if (access.mode !== "write" || emoji === null) {
    state.reactionNoteFor = state.reactionNoteFor === m.id ? null : m.id;
    renderMessages();
    return;
  }
  // A copy that can write: toggle this reader's reaction, in memory.
  const mine = state.localReactions.findIndex((r) => r.message === m.id && r.emoji === emoji);
  if (mine >= 0) state.localReactions.splice(mine, 1);
  else state.localReactions.push({ id: `local:${Date.now()}`, host: state.site.copy, message: m.id, emoji, author_name: "you" });
  renderMessages();
}

// Re-rendering replaces the buttons, so keep keyboard focus on the button
// that stands for the same message and reaction.
function renderMessages() {
  const key = document.activeElement?.dataset?.focus;
  drawMessages();
  if (!key) return;
  const again = [...document.querySelectorAll("[data-focus]")].find((e) => e.dataset.focus === key)
    || [...document.querySelectorAll("[data-focus]")].find((e) => e.dataset.focus === `${key.split(" ")[0]} add`);
  if (again) again.focus();
}

// A round badge with the author's first letter. Its tone comes from the
// name, so one author keeps one color; the name itself is shown beside it.
function avatar(name) {
  let n = 0;
  for (const ch of name) n = (n * 31 + ch.codePointAt(0)) % 6;
  return el("span", { class: "chat-avatar", "data-tone": String(n), "aria-hidden": "true", text: [...name][0].toUpperCase() });
}

function drawMessages() {
  const list = $("messages");
  const rows = messages();
  if (rows.length === 0) {
    list.replaceChildren(el("li", { class: "sitesync-muted", text: "No messages in this channel yet." }));
    return;
  }
  list.replaceChildren(...rows.map((m) => el("li", { class: "chat-message" },
    avatar(m.author_name || "someone"),
    el("div", { class: "chat-meta" },
      el("strong", { class: "chat-author", text: m.author_name || "someone" }),
      timeElement(m.created_at),
      el("span", { class: "origin", text: state.site.origin(m) })),
    el("p", { class: "chat-text", text: m.text }),
    renderReactions(m))));
}

function composerValues() {
  return { channel: state.channel, text: $("composer-text").value };
}

function renderComposerNote() {
  const access = state.site.access("messages");
  const note = $("composer-note");
  if (access.mode === "write" && state.writer) {
    const where = state.site.host === "chatgpt" ? "on the Site" : "in the artifact";
    note.replaceChildren(el("p", { class: "sitesync-muted", text: `This copy saves your messages ${where}.` }));
  } else if (access.mode === "write") {
    note.replaceChildren(el("p", { class: "sitesync-muted", text: "This copy stores messages. In this demo they last until the page reloads." }));
  } else {
    note.replaceChildren(fallback(state.site, "messages", composerValues()) || "");
  }
}

function render() {
  const row = channels().find((c) => c.id === state.channel);
  $("room-name").textContent = row ? `# ${row.name}` : "No channels";
  $("room-topic").textContent = row?.topic || "";
  $("composer-channel").textContent = row ? `in # ${row.name}` : "";
  renderChannels();
  renderMessages();
  renderComposerNote();
}

function send(event) {
  event.preventDefault();
  const site = state.site;
  const text = $("composer-text").value.trim();
  if (!text || !state.channel) return;
  const access = site.access("messages");
  if (access.mode === "form") {
    const url = site.formUrl("messages", { channel: state.channel, text });
    if (url) window.open(url, "_blank", "noopener");
    return;
  }
  if (access.mode === "write") {
    // One id per message, kept for any retry, so a repeat stores it once.
    const id = `m-${mutationId()}`;
    const message = {
      id: `local:${id}`,
      host: site.copy,
      channel: state.channel,
      text,
      author_name: "you",
      created_at: new Date().toISOString().replace(/\.\d+Z$/, "Z"),
    };
    state.localMessages.push(message);
    $("composer-text").value = "";
    state.draft.clear();
    render();
    if (state.writer) save(id, message);
  }
}

// Save a message with the copy's writer. On failure the message stays on
// the page, marked as not saved. On a ChatGPT Site a write the Site has not
// confirmed yet stays in the reader's outbox and is sent again later.
async function save(id, message) {
  try {
    const kept = await state.writer.write({ channel: message.channel, text: message.text }, { id, at: message.created_at });
    if (state.writer.sent && !(await state.writer.sent(kept.mutation))) {
      message.author_name = "you (not sent yet)";
      renderMessages();
    }
  } catch {
    message.author_name = "you (not saved)";
    renderMessages();
  }
}

async function main() {
  let site;
  try {
    site = await openSite();
  } catch (e) {
    const p = $("load-error");
    p.textContent = `The chat could not load its rows: ${e.message}`;
    p.hidden = false;
    return;
  }
  state.site = site;
  state.writer = (await site.readerWriter("messages")) || (await site.hostWriter("messages"));

  $("channels-note").replaceChildren(fallback(site, "channels") || "");
  $("presence").replaceChildren(
    fallback(site, "presence") || el("p", { class: "sitesync-muted", text: "Nobody else is here right now." }));
  $("model").replaceChildren(modelTable(site));

  const access = site.access("messages");
  if (access.mode === "none" || access.mode === "link") {
    $("composer-text").disabled = true;
    $("composer").querySelector("button[type=submit]").disabled = true;
  } else if (access.mode === "form") {
    $("composer").querySelector("button[type=submit]").textContent = "Send through the issue form";
  }

  // When the page offers a newer version, the reader's unsent message is
  // kept in this tab first, and put back after the reload.
  state.draft = keepDraft($("composer-text"), "sitesync:chat:draft");
  site.saveBeforeUpdate(() => state.draft.save());

  $("composer").addEventListener("submit", send);
  $("composer-text").addEventListener("input", renderComposerNote);
  $("composer-text").addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      $("composer").requestSubmit();
    }
  });
  window.addEventListener("hashchange", () => {
    const c = channels().find((r) => `#${r.name}` === location.hash);
    if (c && c.id !== state.channel) pickChannel(c.id);
  });

  const fromHash = channels().find((r) => `#${r.name}` === location.hash);
  pickChannel(fromHash ? fromHash.id : channels()[0]?.id);
}

main();
