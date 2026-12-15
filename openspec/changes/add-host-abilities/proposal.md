# Proposal

## Why

A page can do more than read and write rows: it can ask an AI model, show who else has it open, speak, listen, take an upload, or call the reader's connectors. Hosts differ widely here. A Claude artifact can ask Claude as the viewer; a ChatGPT Site's server code can call a model only with an API key that its owner stores as a Site secret and pays for; GitHub Pages runs no server code at all. Today the manifest describes collections only, so a page that uses one of these abilities has no declared answer for the copies that lack it, and `check` cannot see a copy that would show a broken control.

## What Changes

- The manifest gains `features`. Each feature names the one host ability it `needs` and, for every copy, says `use`, `{"link": COPY, "reason": …}` or `{"none": true, "reason": …}`, the same shape collections use. The abilities are `ai`, `presence`, `speech`, `dictation`, `upload` and `connectors`. The issue's "voice" is split into `speech` (text read aloud) and `dictation` (speech to text), because hosts offer them separately.
- The parser refuses a feature that has no answer for a copy, a link to a copy that does not `use` the feature, a feature no copy uses, an unknown ability, a `connectors` feature without its server and tools beside `needs`, an oversized merged connector grant, and a feature named like a collection. `check` also requires each `ai` feature's instructions in `ai/<feature>.md`.
- `check` lists each feature and what a reader gets on each copy. `check --adapters`, `plan` and `apply` refuse a `use` on a copy whose adapter does not list that ability, and `plan` prints every ability and connector tool each publish grants.
- The adapter protocol's `describe` answer gains an optional `abilities` list; an adapter that leaves it out supports none. `status` and `publish` requests to an adapter that lists `abilities` carry the abilities this copy uses; older adapters get unchanged requests. The Claude adapter answers with all six abilities and declares exactly the matching artifact capabilities when it publishes, so removing a feature revokes its capability. The ChatGPT adapter answers `["ai"]`. The Pages adapter answers `[]`.
- The browser module gains one provider-neutral handle per feature, `await site.use(name)`, with one call shape per ability, such as `chat(messages, {onText, signal})` for `ai`. It chooses a backend from a `sitesync-host` tag the build writes: one for Claude artifacts (`window.claude.use`), one for ChatGPT Sites (a same-origin request to a route the Site's own server code serves, for `ai` only), and a fallback renderer used when the manifest says `link` or `none`, when the host offers nothing, and when the reader refuses consent or the host refuses a call at run time.
- sitesync never holds, reads or sets a model key. A ChatGPT Site owner who wants `use` sets the key with the Sites plugin. The route's contract requires sign-in, takes only a conversation, and reserves each call against per-reader and per-feature limits before spending; it answers "not configured" without a key, and the page falls back.
- A new demo, `site/coach/`: practice negotiating the price of a used bicycle with an AI seller, built on `ai`, `speech` and `dictation`, with readers' tips as rows. It uses the abilities on a Claude artifact, links to it from Pages and ChatGPT, and shows the runtime fallback. Model output is shown as text, and rows passed to the model are JSON inside a block marked as untrusted data.
- The README's compatibility table gains a row per ability with each host's answer; a new guide, `docs/abilities.md`, explains features, each host's ability, its cost, and the ChatGPT route.

## Capabilities

### New Capabilities

- `browser-abilities`: the browser module's per-feature handles, their call shapes, the Claude and ChatGPT backends, the fallback at load and at run time, and the rule that model and peer output is data.

### Modified Capabilities

- `site-check`: the manifest's `features` and the parser's and `check`'s rules for them.
- `adapter-protocol`: `describe` lists abilities, `publish` carries the copy's abilities, and `check --adapters` compares the two.
- `claude-adapter`: describes all six abilities, owns the six matching artifact capabilities, declares them around a publish without losing the conditional check, and reports a declaration that differs from the request.
- `chatgpt-adapter`: describes `ai`, never reads, writes or names a secret variable's value, and stops when a saved result shows one.
- `pages-adapter`: describes no ability and refuses one in a request.
- `demo-deploy`: the coach demo and the fallback it shows on each copy.

## Impact

- Code: `crates/sitesync-sdk/src/manifest.rs`, `protocol.rs`, `site.rs`, `sync.rs`, `publish.rs`; `crates/sitesync/src/main.rs` (check and plan output); `crates/sitesync-agent-step` (request keys); the three adapter crates; `site/shared/sitesync.js`; new `site/coach/` with its reference Worker route `site/coach/worker/ai.js`; `.github/ISSUE_TEMPLATE/coach-tip.yml`.
- Tooling: a Node version in `mise.toml` for `node --test`; no JavaScript package.
- Docs: `docs/manifest.md`, `docs/adapters.md`, `docs/security.md`, `docs/architecture.md`, new `docs/abilities.md`, `README.md`.
- No new crate. The core still opens no network connection and holds no credential.
- Cost: a ChatGPT copy that uses `ai` spends the Site owner's OpenAI API money on every reader's message. The demo's ChatGPT copy links to Claude instead, so the project spends nothing.
- Depends on #45 for per-copy builds (`dist/claude/`, `dist/chatgpt/`) of the demos.
