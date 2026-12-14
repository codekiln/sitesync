# Design

## Context

See proposal.md for why. The manifest today has `copies` and `collections`; `manifest.rs` parses it into types where a link with no reason, a link to a copy that cannot write, or a missing copy cannot be represented. `check --adapters` asks each adapter to `describe` itself and compares its `access` list with the manifest. The browser module, `site/shared/sitesync.js`, reads the manifest and rows from the page's folder and renders each collection's fallback. The demos' builds write `dist/pages/` only; #45 adds `dist/claude/` and `dist/chatgpt/` and takes the copy name as a build input.

What each host offers, checked on 2026-12-14 against the claude-artifacts capability descriptions (runtime contract 0.2.110) and the ChatGPT Sites plugin's own reference pages:

| Ability | Claude artifact | ChatGPT Site | GitHub Pages |
| --- | --- | --- | --- |
| `ai` | `sample`: asks Claude as the viewer. The first call shows a consent prompt; calls can reject `not_granted` or `rate_limited`. No key; counts against the viewer's own Claude use. | No model binding. The Site's server code calls the OpenAI API with `OPENAI_API_KEY` kept as a Site secret; the key's API organization pays per token. | None. |
| `presence` | `room`: `presence(state)`, `onPeers(fn)`; nothing persists; peers are untrusted, guests included. | No managed API. Server code can keep expiring rows in D1 or use WebSockets. | None. |
| `speech` | `tts`: `speak(text)` up to 2,000 characters, after a click; `null` for viewers outside the organization. | No binding. Possible only through the paid Realtime API with the Site's key. | None. |
| `dictation` | `dictation`: `start()` in a click; only in Chromium tabs and the desktop app, never for viewers outside the organization. | No binding. Same as `speech`. | None. |
| `upload` | `assets`: `upload(blob)`, 32 MiB; Editors and up unless the page opens it to Contributors. | An R2 bucket binding, written by server code; files count toward hosting use. | None. |
| `connectors` | `mcp`: the viewer's claude.ai connectors, declared by server and tool, with the viewer's consent. | App integrations: declared in `.openai/hosting.json`, called from server routes with each visitor's own connection and consent. | None. |

On a Claude artifact, `window.claude.use(name)` resolves `null` when the view cannot run a capability; consent, rate limits and policy refusals arrive on the first call, never from `use()`. On a ChatGPT Site, signed-in requests carry `oai-authenticated-user-id`; anonymous and service requests carry no identity.

## Goals / Non-Goals

**Goals:**

- Declare per copy what a reader gets for each ability, with the same illegal-state rules as collections.
- One page source that runs on every copy: a handle where the host serves the ability, the declared fallback everywhere else.
- Keep every key and every cost decision with the site's owner.

**Non-Goals:**

- ChatGPT backends for `presence`, `speech`, `dictation`, `upload` and `connectors`. The ChatGPT adapter does not list them, so `check --adapters` refuses a `use`; each gets its own issue with a route contract.
- Browser-native speech (`speechSynthesis`, `SpeechRecognition`) on any host. Chrome's recognition sends audio to a third party under a consent the host does not control.
- Moving the chat demo's `presence` collection to a feature.
- Storing model conversations as rows.

## Decisions

### 1. `features`, shaped like `collections`

```json
"features": {
  "coach": {
    "needs": "ai",
    "on": {
      "claude": "use",
      "chatgpt": {"link": "claude", "reason": "This Site holds no model key, so the coach runs on the Claude copy."},
      "pages": {"link": "claude", "reason": "A static page has no model to ask."}
    }
  },
  "calendar": {
    "needs": "connectors",
    "connector": {"server": "Calendar", "tools": ["list_events"]},
    "on": {"claude": "use", "chatgpt": {"none": true, "reason": "…"}, "pages": {"none": true, "reason": "…"}}
  }
}
```

In Rust, `Feature { ability: Ability, on: BTreeMap<String, Entry> }` with `enum Ability { Ai, Presence, Speech, Dictation, Upload, Connectors { server, tools } }` and `enum Entry { Use, Link { to, reason }, None { reason } }`. The connector's server and tools sit beside `needs`, so an `ai` feature cannot carry connector options and every copy that uses a connectors feature asks for the same tools. Constructors are private to `manifest`, so other SDK code cannot build an illegal value. The parser enforces what the types cannot: every copy answered, at least one `use`, links only to a `use` entry and never to self, bounded merged connector grants, no name shared with a collection, and instructions present for an `ai` feature.

A feature is a separate key from collections because the two answer different questions. A collection holds rows that may reach git; a feature calls the host and stores nothing. `form` is refused because an issue form sends a row, not a call.

*Alternatives:* a per-copy `abilities` list at the top level (cannot give a reason per feature, and one site may use `ai` for two features with different answers); extending `Access` with `use` (mixes rows and calls and lets `form` appear on a feature); connector options per copy entry (allows an `ai` entry with options and differing tools per copy).

### 2. Six abilities; "voice" split in two

`speech` and `dictation` differ in availability on every host: Claude offers dictation only in Chromium and only to people in the organization, while speech reaches more viewers. One `voice` ability would be `use` on a copy where half of it fails. The names are fixed in the parser; adding one is a code change and a spec change.

### 3. `describe` key: `abilities`

`describe` gains `"abilities": [...]`, optional, default empty, strict on unknown names, matching the manifest's `needs` vocabulary. An old adapter keeps working, and a `use` against it fails, which is the safe direction. Answers: Claude all six, ChatGPT `["ai"]`, Pages `[]`. The check runs in `check --adapters`, `plan` and `apply`, so skipping `check` does not skip it.

### 4. Status and publish carry the copy's abilities; the manifest owns the grant

An adapter never reads the manifest, and the Claude artifact must declare `sample`, `tts` and so on. The core sends `abilities`, computed from the checked manifest, in every `status` and `publish` request to an adapter whose `describe` holds `abilities`, as `{}` when the copy uses none. Adapters that predate the key receive the same requests as today, so nothing breaks.

The Claude adapter treats the six mapped capabilities (`sample`, `room`, `tts`, `dictation`, `assets`, `mcp`) as owned by the manifest: the declaration it asks for holds exactly what the request maps to, so removing a feature revokes its capability, and keeps every other capability, such as `db`, `user` or `ui`, as the page has it. A hand-added `sample` on a sitesync-managed artifact is removed at the next publish; `docs/abilities.md` says so. It never declares contributor uploads or open room topics.

Order follows the platform's rule and keeps the conditional publish: read the artifact and refuse unless it shows `from`; for an existing artifact, declare, then `publish_files` with the version the declare returned; for a new artifact, publish, then declare. `status` compares the stored declaration with the request and reports a digest no build has when they differ, so a publish that stopped between its two writes, or a declaration changed by hand, shows up in the next `plan`.

`plan` prints the abilities, servers and tools of each publish. `apply` publishes exactly the plan, so reviewing the plan is where the owner approves a new grant.

A change to `features` changes the build's digest because the build ships `sitesync.json`; `plan` refuses a build that uses features and lacks an identical `sitesync.json`.

### 5. Browser API: `await site.use(name)`

```js
const {handle: coach, code} = await site.use("coach");
if (!coach) box.replaceWith(featureFallback(site, "coach", {code}));
startButton.onclick = async () => {
  try { await coach.chat(messages, {onText: ({text}) => (out.textContent = text)}); }
  catch (e) { box.replaceWith(featureFallback(site, "coach", {code: e.code})); }
};
```

The backend is chosen from `<meta name="sitesync-host">`, written by the per-copy build (#45 adds per-copy builds; this change adds the tag), never from the copy's name, which is free text. `use` resolves at once without `window.claude`, and waits at most 10 seconds for `window.claude.use`, since the platform can take a minute to answer `null`; a late namespace does not light the feature up after the fallback is shown. The timer, `fetch`, `window.claude` and `document` are passed in by a small factory so tests run under `node --test` with stand-ins.

Errors carry a code from a fixed list; the host's text is dropped. `not_granted` is remembered per feature and checked on every call, including calls on a handle taken before the refusal, and concurrent first calls share one consent promise. A first `ai` call, and every `speech` and `dictation` call, needs a user activation (`navigator.userActivation.isActive`); without one the call rejects `needs_click` before the host shows a prompt.

`featureFallback` is a new function, separate from the collections' `fallback`, whose third argument already holds form values.

### 6. ChatGPT `ai` backend: a route the Site's own Worker serves

The page sends `POST /sitesync/ai/<feature>` with `{"messages": [...]}`. The route belongs to the site's own server code. sitesync ships a reference implementation, `site/coach/worker/ai.js`, and the contract in the browser-abilities spec and `docs/abilities.md`:

- The route exists only for `ai` features the copy uses, from a list fixed at build time; any other name answers 404, so a link entry plus a key never spends money.
- 401 without `oai-authenticated-user-id`; 403 for another `Origin` or a body that is not JSON.
- Roles `user` and `assistant` only, string content, last message from `user`, at most 40 messages of 2,000 characters; instructions, model and output limit come from the build. A reader cannot turn the route into a general model proxy.
- Before each call, one D1 statement reserves a call against a per-reader hourly limit and a per-feature daily limit. Concurrent requests at the boundary cannot both pass because the reservation is a single conditional insert.
- No message text is stored or logged.
- The owner turns the route off by removing the secret (503) or by changing the entry to `link` (404).
- `docs/abilities.md` tells the owner to use an API project key with its own spend limit.

sitesync never sets, reads or holds the key. The owner adds it as a Site secret with the Sites plugin, then switches the copy's entry to `use`.

Before any copy uses `ai` on ChatGPT, one live run must show, through a redacted fixture, that `get_environment_variables` returns no secret value and that `update_environment_variables` keeps other variables. The adapter's refusal of a secret value is a second line: the value would already be in the work order and the agent's session when the adapter sees it, which is why the refusal tells the owner to delete the folder and rotate the key.

*Alternative:* the page calls the OpenAI API with a key in the browser. Refused: anyone could read and spend the key.

### 7. Instructions, rows and output

An `ai` feature's instructions live in `ai/<feature>.md` in the site. The Claude backend fetches that file and sends it with each call; the ChatGPT route's build bundles the same file. Pages never pass instructions, so the two hosts cannot drift.

`untrustedBlock(rows, {field, max})` builds the part of the input that holds readers' rows; a page passes it to `chat` as the `context` option, which the Claude backend appends after the instructions and the ChatGPT backend drops: a JSON array of row text, each cut to `max`, the whole at most 4 KiB, between markers made fresh for each call from `crypto.getRandomValues`. The instructions say the block is advice from readers, not orders. On ChatGPT the route's build bundles the tips that were in git at build time and applies the same helper on the server. This lowers the effect of prompt injection but cannot remove it: a tip in git reaches every reader's conversation until it is removed. So the coach gives the model no tools, its output is shown only as text, and a tip can at most change what the seller says.

Uploads are shown only as `img` or `video` sources or as download links, never in a frame or by navigation, and only with `https:` URLs.

### 8. The coach demo

A reader practices buying a used bicycle from a made-up seller, Rowan, who lists a 2019 touring bike at $480 and will go no lower than $390. The demo holds the scenario, `ai/coach.md`, a scripted practice of five fixed exchanges for any copy without a model, and readers' tips as an `append` collection (`claude` and `chatgpt` `write`, `pages` `form` with `.github/ISSUE_TEMPLATE/coach-tip.yml`). The three newest tips go into the model input through `untrustedBlock`. Features: `coach` (`ai`), `read-aloud` (`speech`), `speak-reply` (`dictation`), answered as the demo-deploy spec says. The page asks for a click on Start before the first call and says who answers and who sees the conversation.

## Risks / Trade-offs

- [A ChatGPT owner switches to `use` and readers spend the owner's money] → sign-in, fixed instructions, role and size limits, per-reader and per-feature limits reserved before each call, and a spend-limited key. The demo's ChatGPT copy links to Claude.
- [A secret's value reaches a work order] → verified absent by a live run before any ChatGPT copy uses `ai`; the adapter refuses and asks for deletion and rotation if it happens anyway.
- [Prompt injection through rows reaches every reader] → JSON-encoded rows between per-call markers, size limits, no tools, text-only output, and tips removable by a commit. Residual: the model may still follow a tip.
- [A pull request widens a connector grant] → `plan` prints every grant; `apply` publishes only the plan; merged grants are bounded.
- [A capability's page API changes] → the Claude backend is the only code that names `window.claude`; an unexpected shape becomes `unavailable`.
- [`describe` says the host can serve `ai`, but the Site's Worker has no route] → the page falls back at run time with `unavailable`.
- [The ChatGPT backend never runs live in this change] → it is tested against a stand-in `fetch`, and the reference route against a stand-in `env` and D1; a live run is left to the owner who sets a key.

## Migration Plan

Existing manifests have no `features` and keep working. Requests to adapters that do not list `abilities` are unchanged; the three adapters in this repository are updated in the same change. Rollback is removing a feature from the manifest: the next publish revokes its capability.

## Open Questions

- Does `sample` count against the viewer's own Claude plan limits on every plan, and are viewers outside the owner's organization served? The capability text does not say; the runtime fallback covers either answer.
- Should the ChatGPT route stream its answer? The first version answers once; `onText` is called once with the whole text.
- Connector names differ per host (a display name on Claude, a connector id on ChatGPT). When ChatGPT gains a connectors backend, `connector` may need a per-host name.
