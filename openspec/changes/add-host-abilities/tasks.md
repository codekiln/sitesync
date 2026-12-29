# Tasks

## 1. Manifest features and check

- [x] 1.1 Add `Ability`, `Feature` and `Entry` to `crates/sitesync-sdk/src/manifest.rs` with private constructors, and parse `features` including `connector`; verify with tests for a full manifest and for a manifest without `features`.
- [x] 1.2 Refuse a missing copy, an unknown copy, an unknown ability, a link or none without a reason, an entry with options, a `form`, a link to a copy that does not `use`, a link to self, a feature no copy uses, a `connectors` feature without `connector`, `connector` on another ability, bad or repeated server and tool names, a merged grant over 8 servers or 32 tools per server, and a feature named like a collection; verify with one test named for each attack in `crates/sitesync-sdk/tests/`.
- [x] 1.3 Report a missing or oversized `ai/<feature>.md` for each `ai` feature in `check`; verify with a test on a fixture site without the file.
- [x] 1.4 Print each feature in `sitesync check` output; verify with a CLI test whose output names the ability and each copy's answer.
- [x] 1.5 Document `features`, the six abilities, `connector`, the entry forms and the instructions file in `docs/manifest.md`; verify `rumdl check docs/manifest.md` passes and every rule in 1.2 and 1.3 is described.

## 2. Adapter protocol

- [x] 2.1 Parse an optional `abilities` list in `describe` answers in `crates/sitesync-sdk/src/protocol.rs`, refusing unknown or repeated names; verify with protocol tests for a missing list, an unknown name and a repeat.
- [x] 2.2 Report a `use` whose adapter lacks the ability in `check --adapters`, `plan` and `apply`, and publish no such copy; verify with fake-adapter tests for each command.
- [x] 2.3 Send `abilities` in `status` and `publish` requests to adapters whose `describe` holds the key, `{}` when empty, with sorted merged connector servers and tools, and no key to older adapters; verify with fake-adapter tests that record the requests for a copy with two features, a copy with none, and an adapter without the key.
- [x] 2.4 Print each publish's abilities, servers and tools in `plan`; verify with a CLI test where an added tool appears in the plan output.
- [x] 2.5 Refuse in `plan` a build that uses features and lacks an identical `sitesync.json`; verify with a test named for the missing manifest.
- [x] 2.6 Accept and check `abilities` in status and publish requests in `crates/sitesync-agent-step/src/request.rs`; verify with request tests for a valid object and an unknown ability.
- [x] 2.7 Document `abilities` in the requests and answers table of `docs/adapters.md` and the new flow in `docs/architecture.md`; verify `rumdl check` passes on both.

## 3. Adapters

- [x] 3.1 Pages adapter: answer `"abilities": []`, accept `{}` and refuse any named ability in status and publish; verify with tests in `crates/sitesync-pages`.
- [x] 3.2 ChatGPT adapter: answer `"abilities": ["ai"]`, refuse other abilities, and keep `update_environment_variables` limited to the two plain marker variables in a form that keeps the others; verify with tests that a publish with `ai` names no `OPENAI_API_KEY` call and that the update arguments hold only the markers.
- [x] 3.3 ChatGPT adapter: refuse a saved environment result that holds a secret's value, name the work order folder, ask for deletion and rotation, and never repeat the value; verify with a test named for the attack, using a fixture made with `mise run fixtures:redact`.
- [x] 3.4 Claude adapter: answer all six abilities; map them to capabilities; build a declaration holding exactly the mapped capabilities plus every other capability the page has, with no contributor uploads or open topics; verify with stand-in-host tests for a removed feature, exact `mcp` tools and a request with only `ai`.
- [x] 3.5 Claude adapter: check `from` before any write, declare before `publish_files` with the returned version for an existing artifact, and after it for a new one; update the existing database-declaration tests; verify with tests for both orders and for a changed artifact that gets no write.
- [x] 3.6 Claude adapter: in `status`, answer a digest no build has when the stored declaration differs from the request; verify with a test for a publish stopped between its two writes.
- [x] 3.7 Update the three adapters' sections of `docs/adapters.md` with what each describes, declares or refuses; verify `rumdl check` passes.

## 4. Browser module

- [x] 4.1 Restructure `site/shared/sitesync.js` around a factory that takes `fetch`, `window.claude`, `document` and a timer, and add a Node version to `mise.toml` and `node --test` to `mise run ci` without any JavaScript package; verify `mise run ci` runs an empty module test.
- [x] 4.2 Add `site.use(name)` resolving `{handle, code}`, the per-ability call shapes, the fixed error codes and `needs_click`, choosing the backend from `sitesync-host`; verify with tests for an undeclared feature, an undeclared connector tool, a `link` entry, and a page without the tag.
- [x] 4.3 Claude backend: map each ability to `window.claude.use`, send `ai/<feature>.md` with each `ai` call, treat `null`, a missing `window.claude` and a 10 second wait as `unavailable`, map host errors to codes, remember `not_granted` across handles and share one consent promise; verify with tests for each case using the injected timer.
- [x] 4.4 ChatGPT backend for `ai`: same-origin `POST /sitesync/ai/<feature>` with only `messages`; map 401, 404, 413, 429 and 503; verify with tests that check the body and each status's code.
- [x] 4.5 Add `featureFallback` and extend `modelTable` to features, with a message per code and a link to another copy that uses the feature; verify with tests against a stand-in document that a `link`, a `none` and a `not_granted` render text only.
- [x] 4.6 Add `untrustedBlock` with per-call markers and size limits, and accept only `https:` host URLs; verify with tests named for a tip that gives orders, a tip holding a marker, and a `javascript:` upload URL.
- [x] 4.7 Write the `sitesync-host` tag in the per-copy build that #45 adds; verify each build's `index.html` holds the tag for its host. `mise run site:build-test` checks that every page of the `claude`, `chatgpt` and `pages` builds, and of a copy named for no host, holds exactly one tag naming its host.
- [x] 4.8 Wire `site/coach/worker/ai.js` into the coach's ChatGPT build: `site:build --copy chatgpt` writes a Worker Sites project for a site with `worker/ai.js`, `.openai/hosting.json` with `"d1": "DB"` and one module at `dist/server/index.js` that serves the pages and the route, built from `ai/<feature>.md` and the owner's `worker/ai.json`; verify locally. `tests/js/coach-chatgpt-build.test.mjs`, in `mise run js:test`, runs the built Worker on 127.0.0.1 through `tests/browser/sample-worker/serve-build.mjs` with the D1 stand-in, no key and no outgoing request: the coach's own build answers 404 for `POST /sitesync/ai/coach`, since its chatgpt entry links to claude, and a copy whose entry is `use` answers 503 `not_configured` and 401 without sign-in. Leaving the route out of the build, dropping the Worker's `/sitesync/ai/` dispatch, or dropping the route's key check each turns the check red.
- [ ] 4.9 Live check: on a test Site with no `OPENAI_API_KEY`, publish a build of a copy that uses the coach and verify `POST /sitesync/ai/coach` answers 503, and that the Site serves the pages from the Worker and gives it the `DB` binding with no migration.

## 5. ChatGPT route

- [x] 5.1 Write the reference route `site/coach/worker/ai.js`: feature list and instructions from the build, sign-in, `Origin` and content type, role and size checks, a D1 reservation per call against hourly and daily limits, no stored text, key only from `env.OPENAI_API_KEY`; verify with `node --test` against a stand-in `fetch`, `env` and D1 for 401, 403, 400 for a `system` role, 404 for an unused feature, 413, 429 at the daily limit with concurrent requests, and 503 without a key.
- [x] 5.2 Write `docs/abilities.md`: what a feature is, each host's answer per ability with cost and who pays, consent and refusal, the browser API, the route contract, a spend-limited key, how to turn the route off, and that the manifest owns the six Claude capabilities; verify `rumdl check docs/abilities.md` passes.
- [x] 5.3 Add prompt injection through rows, model cost, the never-held key, and the secret-in-work-order response to `docs/security.md`; verify `rumdl check` passes.

## 6. Coach demo

- [x] 6.1 Create `site/coach/` with `sitesync.json` (features `coach`, `read-aloud`, `speak-reply`; collection `tips`), `ai/coach.md`, made-up tips in `data/tips.jsonl`, the scenario and the scripted practice; verify `sitesync check site/coach` ends `check coach: ok`.
- [x] 6.2 Add `.github/ISSUE_TEMPLATE/coach-tip.yml` with the `sitesync row`, `site:coach` and `collection:tips` labels; verify the Pages adapter's template test accepts it.
- [x] 6.3 Build the chat page with a Start button, the note on who answers, `site.use`, `textContent` for every answer, `untrustedBlock` for the three newest tips, speaker and microphone controls only when their handles exist, and the runtime fallback with the scripted practice; verify in a browser on the pages build that the link fallback shows and no speaker or microphone control appears.
- [x] 6.4 Link the coach from the home page and include it in `mise run site:build`; verify `site/coach/dist/pages/` is self-contained and the home page lists it.
- [ ] 6.5 After #45 lands, publish the coach to a Claude artifact through `plan` and `apply`, outside the repository, and run a negotiation, read-aloud, dictation in Chromium and a declined consent; verify the reply shows as text, speech plays, and the declined run shows the runtime fallback.

## 7. README and integration

- [x] 7.1 Add a row per ability to the README's compatibility table with each host's answer, and link `docs/abilities.md`; run `assess-readme-style` and `assess-readme-purpose` and resolve what they report.
- [x] 7.2 Run `sitesync check site/coach --adapters` with all three adapters, and `mise run ci`; verify both pass.

## Workflow follow-up

- Before any ChatGPT copy uses `ai`, one live run outside the repository confirms through a redacted fixture that `get_environment_variables` returns no secret value and `update_environment_variables` keeps other variables.
- Archive the change after the pull request merges.
