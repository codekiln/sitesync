# Design

## Context

See proposal.md for why. The facts this design rests on come from one publish through the built-in `Artifact` tool, reported in issue #83:

- The published `index.html` is exactly `PREFIX + "\n" + staged + "\n</body></html>"`, with no newline at its end. `PREFIX` is one line: `<!doctype html><html><head><meta charset=utf8><meta name=viewport content="width=device-width,initial-scale=1"><style>…</style></head><body>`, quoted in full in the issue.
- A staged page that ended with `</html>\n` was stored ending with `</html>\n\n</body></html>`.
- Every other file was stored unchanged.

The core compares digests only. `plan` asks each adapter for `status`, the digest the host shows, and compares it with the build's digest. `apply` asks for `status` after every publish and writes a record only when it shows the step's digest. A `status` request carries the site, the copy, the record and the abilities, but not the build.

With the built-in tools, `status` learns each file's full SHA-256 from `read_artifact_files`. It does not read file content, and a SHA-256 cannot be undone, so the adapter cannot remove the wrapper from what the host reports.

## Goals / Non-Goals

**Goals:**

- After a built-in publish, `status`, the check before the next publish and the confirming read all see the build's digest.
- Only the exact wrapped build matches. A page that only looks wrapped never does.
- A change to the wrapper fails safe, as a mismatch, and the error says so.

**Non-Goals:**

- Changing the record format or the build digest.
- Changing what the connector tool set compares.
- Reading file content in `status`.

## Decisions

### The build's host form, from one constant

The adapter keeps the wrapper as one constant pair, the line before the page and the text after it, with a comment that names issue #83 as where they were observed. For a build folder it computes the host form's digest: the build digest with `index.html`'s SHA-256 replaced by the SHA-256 of `WRAP_HEAD + index.html + WRAP_TAIL`. Every other file keeps its own SHA-256.

The adapter reads each file of the folder once and computes both digests from the same bytes: the build digest, which must equal the request's `digest`, and the host form's. So the host form always belongs to the bytes whose digest was checked, even when the folder changes while it is read. The folder's walk keeps the core's rules (no symbolic link, no file that is not a regular file).

The wrapper is fixed, so wrapping is one-to-one: a stored `index.html` whose SHA-256 equals that of the wrapped build page holds exactly the build page. A page that only looks wrapped, such as the wrapper around other content, or the wrapper with text before, inside or after the build page, has another SHA-256 and does not match. The adapter never takes the wrapper off; it only compares SHA-256 values.

With the built-in tools, the adapter reports the build's digest when the artifact's digest is the host form's digest, and otherwise the artifact's own digest, as before. When the artifact holds the build unwrapped, for example after a connector publish, its own digest is the build's and matches too; both mean the artifact holds the build's page, wrapped or not.

Alternative: the build emits the page in the shape the tool leaves alone (option 2 in the issue). Rejected: it changes every site's build and depends on a shape the tool's guidance describes but no publish has shown.

Alternative: take the wrapper off the page's text that `read_artifact_files` returns. Rejected: the result includes a file's text only while it is small, the text passes through line handling in the agent's output, and `status` would depend on content the adapter otherwise never parses.

### status gets the build: `status_build`

`status` cannot compute the host form without the build. A `describe` answer may say `status_build: true`; the core then adds `dir` and `digest` to every `status` request it sends that adapter. In `plan` the folder is the copy's build folder, `<dist>/<copy>/`, as an absolute path, and the digest is the one `plan` compares with. In `apply` it is the staged folder and the step's `to`, the same pair the `publish` request carries. Only the Claude adapter says `status_build: true`; the Pages and ChatGPT adapters keep their requests unchanged. A `describe` without the key means `false`, as with `checks_from`.

In `plan` the core canonicalizes the build folder after it digests it and stops when that fails, so the adapter always gets an absolute path. A resumed `plan` compares the saved request's `digest` with the build it digests again and asks for a new plan when they differ.

The adapter refuses a `status` request that has only one of `dir` and `digest`, whose `dir` is not a plain absolute path or is a symbolic link, or whose folder's digest is not `digest`, with a test named for each. These checks run on every round and for both tool sets, because the tool set is known only after the first round. A build with no `index.html` has no host form; `status` answers the artifact's own digest, and `publish` explains what is missing, as today. `status` does not check the title or the publish limits. A `status` request without either key, such as one saved in an older work order, gets the artifact's own digest.

The shared request reader in `sitesync-agent-step` keeps refusing `dir` and `digest` in `status`; the Claude adapter reads its requests with a variant that allows them, so another agent-step adapter stays strict unless it asks.

Alternative: keep the host form's digest in the record. Rejected: the record's keys are fixed and shared by every adapter, and the record says what the core published, not how one host stores it.

Alternative: send per-file SHA-256 values instead of a folder. Rejected: the host form needs the bytes of `index.html`, and the adapter already reads and checks a staged folder for `publish`.

### How the record, plan and the digest fit together

The core's digest and the record keep meaning the build. Only the adapter knows the host form, and it maps the host form back to the build's digest before it answers. Three checks use the mapping:

One helper maps the files' digest first and then applies the capability check of `shown_digest`, which turns a digest into one no build has when the declaration differs from the manifest. All three checks call it, so they agree whenever a wrapped build has a stale declaration.

1. `status` (in `plan` and in `apply`, before a `record` step and after every publish) answers the build's digest for the host form.
2. `publish`'s read before its write: when the artifact shows the request's build in host form it writes nothing; otherwise the artifact's digest must be `from`. `from` came from `status` in `plan`, mapped against the same build, so an artifact that shows an older build in host form shows its raw digest in both places and still matches `from`.
3. The confirming read after a built-in publish requires the host form's digest, or the build's own.

So a plan after a built-in publish lists no step, and `apply` writes the record with the build's digest.

### The wrapper fails safe

When the tool's wrapper changes, the artifact's digest is neither the build's nor the host form's. `status` reports it as it is, `plan` lists a publish, and the confirming read refuses: the error says the page is neither the build nor its host form, gives the SHA-256 of the stored `index.html` and of the wrapped build page, and names the adapter's wrapper constant as the likely cause. Nothing is recorded.

### The connector keeps its comparison

The connector stores the page as sent. Its comparison does not change. An artifact published through the built-in tool and later read with the connector shows the host form's raw digest, so `plan` lists one publish, which stores the build unwrapped.

## Risks / Trade-offs

- [The wrapper was observed in one publish] → One constant, one place to change; a change fails safe as a mismatch with an error that names the wrapper.
- [The adapter reads the whole build in every `status`] → The same read `publish` already makes; a build is at most 64 MiB, and `plan` reads it already.
- [A `status` request now names a local folder] → The adapter only reads it, checks it is a plain absolute path, and checks its digest against the request's before it uses it.
- [Switching between tool sets] → A copy published with one set and read with the other is published once more, then stable. A `record` step planned with one set and applied with the other asks for a new plan.
- [The wrapper may depend on the publish] → It was observed in one publish. Whether a create and an update, or a page with and without declared capabilities, get the same wrapper is not recorded, and this change makes no publish to find out. If it differs, every built-in publish writes and then fails its confirming read, with the two SHA-256 values in the error, as before this change. A supervised publish of each kind, recorded through `mise run fixtures:redact`, would settle it.
- [An older core and the new adapter] → An older `sitesync` refuses a `describe` answer with an unknown key, so it refuses the new adapter, as it did when `checks_from` was added. Install both from the same release.
- [A work order saved before the upgrade] → Its last `status` has no build, so the adapter answers the raw digest and `apply` stops once with "after the publish the host shows …"; a new plan then sees the build and writes the record.
- [A saved order can name any folder] → Someone who can edit a work order can point `dir` at another readable folder, as `publish` already allows. The adapter only hashes it, and its errors name no file content.

## Reviews

One read-only review by `claude-fable-5-2` read the proposal, design, deltas, tasks and the code before implementation. It found no simpler correct design. Its findings, and what this change did with each:

- The host form could be computed from bytes other than the ones checked, since the core's folder digest returns no per-file SHA-256 (high). Adopted: the adapter reads each file once and computes both digests from the same bytes.
- The order of the host-form mapping and the capability check was not stated (high). Adopted: one helper maps first, then applies the capability check, at all three places, with a test for a wrapped build with a stale declaration.
- The wrapper rests on one publish (high). Not settled: this change makes no publish. The confirm error prints both SHA-256 values; listed under Risks.
- The `plan` folder may be relative (medium). Adopted: canonicalized, and `plan` stops when that fails.
- A resumed `plan` reuses a saved build digest (medium). Adopted: the core compares it with the build and asks for a new plan.
- `status` should not refuse what `publish` explains (medium). Adopted: no title or limit checks in `status`; a build with no `index.html` has no host form.
- The folder is read on every round and for both sets (medium). Stated in the design.
- `dir` in a saved order is a new local read (low). Errors name no content; tests for a relative path, `..` and a symbolic link.
- An older core refuses the new `describe` key (low). Documented.
- The shared request reader would accept the keys for every agent-step adapter (low). Adopted: only the Claude adapter's reader allows them; the ChatGPT adapter needs no change.
- An order saved before the upgrade fails once after its publish (low). Listed under Risks.
- Wording about what both forms serve (low). Fixed.
