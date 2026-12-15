// The bike price coach: practice negotiating with Rowan, a made-up seller.
// The seller is an AI model where the copy uses the `coach` feature, and a
// scripted practice everywhere else. Every answer, tip and transcript line
// is inserted as text, never as markup.
import { openSite, fallback, featureFallback, modelTable, untrustedBlock } from "../shared/sitesync.js";

/** The newest tips passed to the model, as advice from other buyers. */
const TIPS_TO_MODEL = 3;

function el(tag, props = {}, ...children) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === "class") e.className = v;
    else e.setAttribute(k, v);
  }
  for (const c of children) e.append(c);
  return e;
}

function line(cls, who, text) {
  return el("li", { class: cls }, el("span", { class: "who-line" }, who), String(text));
}

/** Who answers, said before the first message. */
function whoAnswers(site) {
  if (site.feature("coach").mode !== "use") return "";
  if (site.host === "claude") {
    return "Claude answers as you, under your own Claude account, after you agree when Claude asks. Your messages go to Claude; this site stores none of the conversation.";
  }
  if (site.host === "chatgpt") {
    return "This Site's own server sends your messages to OpenAI with the Site owner's API key, and the owner pays for each message. The Site stores none of the conversation.";
  }
  return "";
}

/** The scripted practice: five fixed exchanges, one at a time. */
async function practice(box) {
  let steps = [];
  try {
    const r = await fetch(new URL("practice.json", location.href));
    if (r.ok) steps = await r.json();
  } catch {
    // Shown below as an empty practice.
  }
  const list = el("ul", { class: "transcript", "aria-live": "polite" });
  const next = el("button", { type: "button" }, "Show the first exchange");
  let i = 0;
  next.addEventListener("click", () => {
    const s = steps[i++];
    if (!s) return;
    list.append(line("buyer", "Buyer", s.buyer), line("seller", "Rowan", s.seller), line("lesson", "Why it works", s.lesson));
    next.textContent = i < steps.length ? "Show the next exchange" : "That is the whole practice";
    next.disabled = i >= steps.length;
  });
  box.append(el("h3", {}, "Scripted practice"),
    el("p", { class: "sitesync-muted" }, "Five fixed exchanges with Rowan, written for this demo, with what each one teaches."),
    list, next);
}

/** Replace the chat with the coach's fallback and the scripted practice. */
async function showFallback(site, box, code) {
  box.replaceChildren(featureFallback(site, "coach", { code }));
  await practice(box);
}

async function setUpChat(site) {
  const box = document.getElementById("chat-box");
  document.getElementById("who").textContent = whoAnswers(site);
  const { handle: coach, code } = await site.use("coach");
  if (!coach) {
    await showFallback(site, box, code);
    return;
  }
  const { handle: speech } = await site.use("read-aloud");
  const { handle: dictation } = await site.use("speak-reply");

  const transcript = el("ul", { class: "transcript", "aria-live": "polite" });
  const status = el("p", { class: "status sitesync-muted" });
  const input = el("textarea", { id: "offer", rows: "2", maxlength: "2000", "aria-label": "Your message to Rowan" });
  const send = el("button", { type: "button" }, "Send");
  const compose = el("div", { class: "compose" }, input, send);
  const start = el("button", { type: "button" }, "Start");
  const messages = [];
  let lastReply = "";

  // The three newest tips, as a block the instructions call advice.
  const tips = site.rows("tips").reverse().slice(0, TIPS_TO_MODEL);
  const context = tips.length ? untrustedBlock(tips, { field: "text", max: 280 }).text : "";

  const ask = async (text) => {
    messages.push({ role: "user", content: text });
    transcript.append(line("buyer", "You", text));
    const reply = line("seller", "Rowan", "...");
    transcript.append(reply);
    send.disabled = true;
    status.textContent = "Rowan is thinking.";
    try {
      const r = await coach.chat(messages, {
        context,
        onText: ({ text: t }) => {
          reply.lastChild.textContent = t;
        },
      });
      reply.replaceChildren(el("span", { class: "who-line" }, "Rowan"), r.text);
      lastReply = r.text;
      messages.push({ role: "assistant", content: r.text });
      status.textContent = r.truncated ? "Rowan's reply was cut short." : "";
    } catch (e) {
      messages.pop();
      reply.remove();
      if (e.code === "needs_click" || e.code === "too_large") {
        status.textContent = e.code === "too_large" ? "That message is too long. Keep it under 2,000 characters." : "Click Send to talk to Rowan.";
      } else {
        await showFallback(site, box, e.code);
        return;
      }
    } finally {
      send.disabled = false;
    }
  };

  start.addEventListener("click", () => {
    start.remove();
    box.append(compose);
    ask("Hi, is the touring bike still for sale?");
  });
  send.addEventListener("click", () => {
    const t = input.value.trim();
    if (!t) return;
    input.value = "";
    ask(t);
  });

  const extras = el("div", { class: "compose" });
  // The speaker and microphone appear only where their handles exist.
  if (speech) {
    const say = el("button", { type: "button", class: "quiet" }, "Read Rowan's reply aloud");
    say.addEventListener("click", async () => {
      if (!lastReply) return;
      try {
        await speech.speak(lastReply.slice(0, 2000));
      } catch {
        say.remove();
      }
    });
    extras.append(say);
  }
  if (dictation) {
    const mic = el("button", { type: "button", class: "quiet" }, "Speak your offer");
    mic.addEventListener("click", async () => {
      try {
        await dictation.start({
          onPartial: (t) => (input.value = t),
          onFinal: (t) => (input.value = t),
        });
      } catch {
        mic.remove();
      }
    });
    extras.append(mic);
  }
  box.replaceChildren(transcript, status, start);
  if (extras.childElementCount) box.append(extras);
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
    el("span", { class: "sitesync-muted" }, `${r.author_name || "someone"}, ${site.origin(r)}`))));
}

// The tip box: on a `form` copy, the issue form link follows the text.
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

openSite()
  .then(async (site) => {
    renderTips(site);
    setUpTipBox(site);
    document.getElementById("model").replaceChildren(modelTable(site));
    await setUpChat(site);
  })
  .catch((err) => {
    const msg = `The site could not be loaded (${err.message}).`;
    for (const id of ["chat-box", "tip-box", "model"]) {
      document.getElementById(id).replaceChildren(el("p", { class: "sitesync-muted" }, msg));
    }
    document.getElementById("tips").replaceChildren();
  });
