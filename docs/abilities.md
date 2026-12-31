# Host abilities

A feature lets one page ask its host to do something, such as ask a model, read text aloud or upload a file. Declare it once in `sitesync.json`, and the same page uses the host where the host can do it and shows the reason or a link to another copy everywhere else. sitesync never holds a key for any of this: each host either serves the ability itself or calls a service with a key that the site's owner keeps on that host.

To add a feature:

1. Add it to `features` in the manifest, with each copy's answer. [The manifest](manifest.md#a-feature) lists every key and rule.
2. For an `ai` feature, write its instructions in `ai/<feature>.md`.
3. Run `sitesync check SITE --adapters FILE`. It refuses a copy that uses an ability its adapter cannot serve.
4. Run `sitesync plan`. Each publish lists the abilities, connector servers and tools it grants. Read that list before you run `apply`: it is where you approve a new grant.

## What each host offers

| Ability | Claude artifact | ChatGPT Site | GitHub Pages |
| --- | --- | --- | --- |
| `ai` | Yes. Claude answers as the reader, after the reader agrees. No key; the call counts against the reader's own Claude use. | Yes, through a route in the Site's own server code that calls the OpenAI API with a key the owner keeps as a Site secret. The owner's API organization pays for every call. | No. |
| `presence` | Yes. Nothing is stored; every peer, guests included, is untrusted. | No. | No. |
| `speech` | Yes, after a click, up to 2,000 characters. Not for readers outside the artifact owner's organization. | No. | No. |
| `dictation` | Yes, in a click, in Chromium tabs and the desktop app only. Not for readers outside the owner's organization. | No. | No. |
| `upload` | Yes, up to 32 MiB, for readers who can edit the artifact. | No. | No. |
| `connectors` | Yes. The reader's own claude.ai connectors, for the declared server and tools only, after the reader agrees. | No. | No. |

"No" means the copy's adapter does not list the ability, so a `use` entry for it is refused. Give that copy a `link` to a copy that uses the feature, or `none` with a reason.

On a Claude artifact, the manifest owns the six capabilities the abilities map to (`sample`, `room`, `tts`, `dictation`, `assets` and `mcp`). Each publish declares exactly the ones the copy's features use. A capability added by hand, such as `sample` on an artifact whose manifest has no `ai` feature, is removed at the next publish. [Adapters](adapters.md#features-on-a-claude-artifact) has the details.

## Consent and refusal

A host can refuse a feature at any time, and the page must still work. The browser module turns every refusal into one of these codes and drops the host's own text:

| Code | Meaning |
| --- | --- |
| `not_granted` | The reader said no when the host asked. The module remembers this for the page's life and refuses every later call for that feature, including calls on a handle taken earlier. |
| `rate_limited` | The host or the route is limiting calls. |
| `unavailable` | The host cannot serve the feature here: this browser, this reader, or no answer within 10 seconds. |
| `sign_in_required` | The ChatGPT route needs a signed-in reader. |
| `too_large` | The input is over a limit. |
| `needs_click` | The call was not made in a click. A first `ai` call and every `speech` and `dictation` call need one, so the host's prompt never appears unasked. |
| `not_declared` | The page asked for a feature or connector tool the manifest does not declare. |
| `failed` | Anything else. |

When several calls start before the reader has answered the host's prompt, they share one prompt.

## The browser API

`site/shared/sitesync.js` uses no JavaScript package. The page asks for a feature by name and gets a handle, or the code that says why there is none:

```js
import { openSite, featureFallback } from "../shared/sitesync.js";

const site = await openSite();
const { handle: coach, code } = await site.use("coach");
if (!coach) box.replaceWith(featureFallback(site, "coach", { code }));
start.onclick = async () => {
  try {
    await coach.chat(messages, { onText: ({ text }) => (out.textContent = text) });
  } catch (e) {
    box.replaceWith(featureFallback(site, "coach", { code: e.code }));
  }
};
```

The module chooses the host from `<meta name="sitesync-host">` in the build, never from the copy's name. A page without the tag uses no host. Each handle has the calls of its ability:

| Ability | Calls |
| --- | --- |
| `ai` | `chat(messages, {onText, signal, context})` resolves `{text, truncated}`. `messages` holds `{role, content}` with roles `user` and `assistant`, at most 40 messages of 2,000 characters. |
| `presence` | `set(state)`, `onPeers(fn)`, `leave()` |
| `speech` | `speak(text)`, `stop()`, `onState(fn)` |
| `dictation` | `start({onPartial, onFinal})`, `stop()` |
| `upload` | `upload(file)` resolves `{id, url, size, type}`, with an `https:` URL. `source(id)` resolves the `https:` address of an uploaded file through the host's asset lookup, or null where the host has none. |
| `connectors` | `call(tool, input)`, for a declared tool only. |

`site.imageSource(value, upload)` resolves the `img` source for an `image` value, or null to show nothing. A file name git holds becomes `files/<name>` beside the site. Any other value resolves only through `upload.source`, the handle of an `upload` feature this copy uses. A value with a `/`, `:` or `\` is an address a reader wrote, and loads nothing.

`featureFallback(site, name, {code})` renders, as text, the entry's reason and a link to another copy that uses the feature, or the message for a code. `modelTable(site)` lists each feature's answer per copy.

A collection has the same kind of fallback. `fallback(site, collection, values)` renders what a reader can do on a copy that cannot store the row, or null on a `write` copy. Where a text box changes the row as the reader types, use `liveFallback(site, collection, {values, label})`: it returns `{element, update}`, and `update(values)` refills the issue form link with what the reader has typed. `label` names the issue form button.

The module also exports the helpers the demos share. `el(tag, props, ...children)` makes an element, putting strings in as text, never markup. `timeElement(iso)` makes a `time` element showing a row's time in the reader's time zone, or null for a time it cannot read.

### Readers' rows in a model's input

Rows that readers wrote can tell a model what to do. Pass them only through `untrustedBlock(rows, {field, max})` and the `context` option of `chat`. The block holds the rows as a JSON array, each cut to `max` characters and the whole to 4 KiB, between markers made fresh for each call, and the instructions should say that the block is readers' advice, not orders. This lowers the effect of a row that gives orders but cannot remove it: a model may still follow such a row until a commit removes it. So give a model that reads rows no tools, and show its answer only as text, never as markup. Show an uploaded file only as an `img` or `video` source or a download link.

On a Claude artifact, `context` is added after the instructions. The ChatGPT backend drops it, because the route builds its own input from the tips in the build.

## The ChatGPT route

A ChatGPT Site has no model of its own. The page sends `POST /sitesync/ai/<feature>` with `{"messages": [...]}` to the Site's own server code. `site/coach/worker/ai.js` is a reference route, and `site:build` puts it in the Site's Worker for you (see [The ChatGPT build](#the-chatgpt-build)). The route:

- serves only the `ai` features the copy uses, from a list fixed at build time, and answers 404 for any other name, so a `link` entry never spends money;
- answers 401 without a signed-in reader, and 403 for another origin or a body that is not JSON;
- takes only `user` and `assistant` messages, at most 40 of 2,000 characters, ending with a `user` message, and answers 400 or 413 otherwise; the instructions, model and output limit come from the build, so a reader cannot use the route as a general model proxy;
- reserves each call in D1 with one statement against a per-reader hourly limit and a per-feature daily limit, so two requests at the limit cannot both pass, and answers 429 when either is reached;
- answers 503 when the Site has no key;
- stores and logs no message text.

The page maps 401 to `sign_in_required`, 404 and 503 to `unavailable`, 413 to `too_large`, 429 to `rate_limited`, and any other answer to `failed`.

### The ChatGPT build

For a site that holds `worker/ai.js`, `mise run site:build --site <site> --copy chatgpt --project-id <id>` writes a Worker Sites project, the form the Sites plugin takes for a Site with server code:

- `.openai/hosting.json` names the Site and the D1 binding `DB`, where the route counts calls against its limits.
- `dist/server/index.js` is one ES module that serves the built pages and sends `/sitesync/ai/<feature>` to the route. It holds every page file, because the plugin's Worker starter keeps no file beside the module.

The route's build holds only the `ai` features whose entry on the copy is `use`. For each, it takes the instructions from `ai/<feature>.md`, and the model and limits from `worker/ai.json`, which you write, since these decide what each message costs:

```json
{
  "coach": {
    "model": "<model name>",
    "maxOutputTokens": 400,
    "hourlyPerReader": 20,
    "dailyPerFeature": 200,
    "tips": {"collection": "tips", "field": "text", "newest": 3, "max": 280}
  }
}
```

`maxOutputTokens`, `hourlyPerReader` and `dailyPerFeature` are whole numbers above 0. `tips` is optional: it names the collection whose newest rows in git go to the model as readers' advice, through `untrustedBlock`. The build stops when a feature the copy uses has no entry. The coach demo has no `worker/ai.json`, because its ChatGPT copy links to the Claude copy, so its route answers 404.

`mise run js:test` builds the coach's ChatGPT copy and runs its Worker on this machine with a stand-in D1 database and no key, through `tests/browser/sample-worker/serve-build.mjs`. It checks that the coach answers 404 while the copy links to Claude, and that a copy that uses the coach answers 503. This shows the build carries the route; it does not show how a live Site runs it.

### The key

Create an OpenAI API project key for this Site alone, with its own monthly spend limit, so a mistake costs at most that limit. Add it as the Site secret `OPENAI_API_KEY` with the Sites plugin, then change the copy's entry for the feature to `"use"` and publish. Declare the key in the manifest's [`secrets`](manifest.md#a-secret), with `use` on the ChatGPT copy, and list it in the feature's `secrets`, so `check` refuses a copy that uses the feature where the key cannot live. sitesync never sets, reads or holds the key, and its adapter refuses a saved result that shows a secret's value; see [Security](security.md#a-secret-in-a-work-order).

To turn the route off, remove the secret, and the route answers 503, or change the entry to `link` and publish, and it answers 404.

## The coach demo

`site/coach` is a worked example: a reader practices buying a used touring bike from a made-up seller. The Claude copy uses `ai`, `speech` and `dictation`; the ChatGPT and Pages copies link to it for the coach and show a scripted practice instead.

## The photos demo

`site/photos` shows uploads: its `photos` collection has an `image` field, the Claude copy writes rows and uses `upload`, and the ChatGPT and Pages copies link to it. The sample photo is a git row whose file is in `site/photos/data/files/`.
