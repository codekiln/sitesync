# Design

## Context

See proposal.md for why. The facts this design rests on come from read-only calls to a throwaway artifact made by the live test, in a Claude Code 2.1.346 session:

- `Artifact` `list` prints one line per artifact, `- (mine, web page, not a Doc) <title> — https://claude.ai/artifact/<id> — updated <date> …`, after a line that counts them, and a `(More exist: pass page_token "…" …)` line when more remain. It takes no title filter.
- `Artifact` `list` with `scope: "files"` and `url` prints `Published files of <url> (version <v>) (the user owns it; …), <N> files by path …:`, then one line per file, `- "<path>"  <type>  <n> bytes  sha256 <32 hex digits>…`, then a `[Stored for the live version …]` line and the declaration JSON inside `<artifact-stored-declaration>` tags, then notes.
- `Artifact` `read` with `url` prints `[Artifact <slug> (version <v>) — owned by you, private (…); …]`, more bracketed lines, the declaration block, a sentence, and the page's HTML. The slug is the UUID the connector's `get_artifact` called `slug`; the URL's id is a different, 22-character id.
- `Artifact` `read` with `url` and `paths` prints `Files saved under "<dir>" from version <v> of <url>. …`, then per file `- "<path>" saved (<n> bytes, "<type>", sha256 <64 hex digits>)`, optionally followed by `— full text below`, then each small text file's content.
- `ArtifactData` `list` prints `<N> document(s) from collection "<c>":`, a `=== BEGIN ARTIFACT DB <tag> … ===` line, one JSON document per line, and `=== END ARTIFACT DB <tag> ===`; an empty collection prints `No documents matched in collection "<c>".`
- `Artifact` `publish` takes `url`, `file_path` (the page), `files` (published path to source path; `null` removes a file; files left out are kept) and `capabilities`. It refuses to publish over an artifact this agent session has not read since its last change. No publish was made for this design, so the publish result's text is not recorded.

## Goals / Non-Goals

**Goals:**

- One work order that a Claude Code session with either tool set can carry out.
- The same record format for both sets, so a copy can move between them.
- Strict reading of the text results, with a refusal test named for each attack.

**Non-Goals:**

- Moving the live harness's own calls (`db_whoami`, `db_write`, `delete_artifact`) to the built-in tools; that is a follow-up issue.
- Reading a second page of rows through `ArtifactData`, whose cursor text is not yet recorded.

## Decisions

### An order names operations, and carries the arguments for each set

Each Claude call is `{"tool":"<operation>","args":{"connector":{…},"builtin":{…}}}`. The agent picks the set its session has and passes that object unchanged. The table below is the single mapping; the SDK holds it, `order show` prints each call's two tools from it, and `docs/adapters.md` and the skill repeat it.

| Operation | Write | claude-artifacts tool | Built-in tool and action |
| --- | --- | --- | --- |
| `find_artifact` | no | `list_artifacts` | `Artifact` `list` |
| `read_artifact` | no | `get_artifact` | `Artifact` `read` with `url` |
| `list_artifact_files` | no | `list_files` | `Artifact` `list` with `scope: "files"` |
| `read_artifact_files` | no | none | `Artifact` `read` with `url` and `paths` |
| `read_artifact_declaration` | no | `read_declaration` | none |
| `list_rows` | no | `db_list` | `ArtifactData` `list` |
| `declare_artifact_capabilities` | yes | `declare_capabilities` | none |
| `publish_artifact` | yes | `publish_files` | `Artifact` `publish` |

No operation shares a name with a connector tool, so an adapters file that still lists the old tool names is refused whole, at the first call, instead of passing for some calls.

Alternatives: the adapters file could name one tool set per copy, and the adapter would write orders for it (the issue's suggestion). That keeps each order in one set, but a copy's setting would break whenever the person moves between Claude Code releases or machines, and the person has to know which release they run. Letting the agent translate operation names to arguments itself was rejected: the adapter would no longer control the exact arguments.

### The allowlist names operations, and the core checks each operation's arguments

The `tools` allowlist keeps its role, now per operation: `read` and `write` list operation names, and `write` operations are still allowed only in a `publish` during `apply`. The table's write bit decides whether an operation writes, whatever list the adapters file puts it in, and the order's `write` flag comes from the same bit.

Because a `builtin` argument object carries an `action`, a read operation could otherwise carry `"action":"publish"`. The core therefore refuses a Claude operation call whose `args` has keys other than `connector` and `builtin`, whose `builtin.action` is not the table's, whose `builtin` holds a key the operation never takes (so no `out_dir`, `force`, `overwrite_unread`, `scope: "shared"` or file copied from another artifact), or whose `url` is not on `https://claude.ai/artifact/`. Each `files` value must be a path or `null`. The skill repeats the action check before any call.

### The adapter learns the set from the first round

Round one of `status`, `publish` and `pull` asks for calls both sets can answer: `read_artifact` and `list_artifact_files` (or `find_artifact`). A result whose JSON start the connector parser finds, at the start or after the connector's notice, is a connector result; any other text is read as a built-in result. All results of a round must come from one set. Every later round asks only in that set: the connector gets `read_artifact_declaration`, the built-in set gets `read_artifact_files`. A pull checks the database rules before it asks for `list_rows` in a round of its own. A pull's later pages exist only for the connector, so they ask only in the connector set. This costs the connector one more round than before.

Alternative: name the set per copy in the adapters file. Rejected for the reason in the first decision; the cost of detection is one round.

### Status computes the digest from full SHA-256 values that `read_artifact_files` reports

The build digest is a SHA-256 over each path and its file's full 64-digit SHA-256, so the listing's 32-digit prefix cannot reproduce it, and `status` has no build to compare prefixes with: the protocol sends it only the record. The adapter asks for `Artifact` `read` with `paths` naming every listed file, takes each file's full SHA-256 from that result, checks that the listing's prefix is its start and that sizes and versions agree, and computes the digest as before. Cost: `read` returns each small text file's content too, so with the built-in tools some file content passes through the agent's context; `read_artifact_files` results may be up to 16 MiB, and one call names at most 256 files, the limit the publish already keeps.

### A built-in publish is one write, then a confirming read

`Artifact` `publish` declares capabilities in the same call, so the built-in set needs no `declare_capabilities`. It has no `base_version`; the tool refuses to overwrite a version the session has not read, and the adapter's own read comes right before. Because the publish result's text is not recorded, the adapter does not rely on it to say what happened. The publish is asked for leniently, so a failed result still reaches the confirming read; after the write the adapter asks for `read_artifact`, `list_artifact_files` and `read_artifact_files` again and answers `ok` only when the version changed, the files show the request's digest and the whole declaration equals the one it sent.

For a new artifact the adapter needs the address from the publish result. The built-in list has no title filter, so the lookup before the create reads every artifact address on the user's list; the create's result must name exactly one distinct artifact address, and not one the lookup showed. An echoed address of an existing artifact is refused. Any error after the write names the new address and `SITESYNC_CLAUDE_URL`, so the person can pin it.

### The address joins the slug

The built-in tools address an artifact by URL. The record already holds the URL as `address`; `SITESYNC_CLAUDE_URL` pins it for a copy without a record. When only `SITESYNC_CLAUDE_SLUG` is set, calls carry only `connector` arguments, and the skill tells the person to set `SITESYNC_CLAUDE_URL`.

### Line-by-line parsing, positioned

Each built-in result is read from its first line: the header must match exactly, then exactly the counted lines, then the declaration block where the result puts it. A file path is a JSON string read with the strict reader, then checked with the adapter's path rule. A title in an artifact list is taken between the type in parentheses and the last dash-separated `https://claude.ai/artifact/` address that is followed by an id and `— updated`. The declaration's JSON object is found by bracket matching from its opening tag and must be followed by the closing tag. For a page read, the title comes from the HTML after the header, bracketed lines and declaration, with the same strict title rule the publish uses, and the first 64 KiB must hold exactly one `<title`, so a title in a comment cannot stand in for the real one. A declaration block's object is found with the string-aware reader and must be followed by its closing tag on the next line; a second line that is the opening tag refuses a files listing. A file line is anchored whole: JSON path, two-space separators, a printable content type, `<n> bytes`, and `sha256` with 32 digits and `…`. The listing's 32 digits are required for every file.

## Risks / Trade-offs

- [The built-in tools' wording changes in a later release] → The adapter refuses rather than guesses, and the error names the operation; fixtures recorded from the release make a change a test update.
- [The publish result's wording is unknown, and no publish was recorded] → The confirming read decides the answer; only the new artifact's address comes from the result. The Artifact tool's description says it wraps a page in a document skeleton at publish time; if that ever changes a build's `index.html`, which already has its own `<!doctype html>`, the confirming read refuses every built-in publish with "shows digest …, not the build's". A supervised publish to a throwaway artifact, recorded through `mise run fixtures:redact`, should precede relying on built-in publishes; it was out of scope here because this change made no write to any artifact.
- [The built-in title check trusts editors] → With the built-in tools the title comes from the page, which editors of the artifact can change; with the connector it was owner metadata. An editor who could point a forged record's check at their artifact could already overwrite that artifact, so the harm is small. Documented in `docs/adapters.md`.
- [Large results through the agent] → `read_artifact` returns the page's HTML and `read_artifact_files` small files' text; results may be up to 16 MiB. The skill tells the agent to save a result its client stored in a file with `sitesync result ORDER N FILE` instead of retyping it.
- [More than 1,000 reader documents, or a reader who grows their document past the 4 MiB result limit] → A built-in pull answers `ok:false` with a message, also when a page holds exactly 1,000 documents or any text follows the end line; the connector still pages. Recording `ArtifactData`'s next-page text would let the built-in set page too.
- [Old adapters files list tool names] → **BREAKING**; the core's refusal names the operation, and the docs give the new list. `mise run adapters:init` writes the new list.
- [Small text file content passes through the agent's context with the built-in tools] → Documented; the content is never parsed for instructions, only hashed lines are read.

## Migration Plan

Replace the `tools` lists of each `sitesync-claude` entry in the adapters file with the operation names, or run `mise run adapters:init` again. Records need no change.

## Reviews

Two read-only reviews read the proposal, design, deltas and the adapter's code before implementation: one by `claude-fable-5-2` and one by `gpt-6.2-sol`. Their findings, and what this change did with each:

- `read_files` had no stated end for its file lines, and file content follows them (both). Adopted: exactly one line per asked path, directly after the header, then nothing more is read; a missing, extra or unnamed path refuses the result.
- The core's argument check named only `action` (both). Adopted: exact key sets per operation, typed values, `url` on `claude.ai/artifact/`, `files` values a path or `null`, and tests named for `out_dir`, `force`, `overwrite_unread`, a file copied from another artifact, and `scope: "shared"`.
- A write operation listed under `read` would pass (gpt-6.2-sol). Adopted: the table's write bit decides.
- A create could confirm the wrong artifact by an echoed address (gpt-6.2-sol). Adopted: the address must be the only one in the result and absent from the lookup's list.
- A failed publish would stop before the confirming read (claude-fable-5-2). Adopted: the publish is asked for leniently, and an error after a create names the new address.
- The title comes from editor-controlled HTML and the first `<title` could sit in a comment (both). Adopted: exactly one `<title` in the first 64 KiB; the weaker guarantee is documented.
- The confirming read checked only the ability capabilities (gpt-6.2-sol). Adopted: the whole declaration must equal the one sent.
- A pull should check the rules before it reads rows, and needs positive proof of its last page (gpt-6.2-sol, claude-fable-5-2). Adopted: rules before a separate `list_rows` round; any text after the end line refuses, and a full page of 1,000 refuses.
- A mixed first round, and calls that carry no arguments for the agent's set (claude-fable-5-2). Adopted: one set per round; the skill says to stop.
- Three operation names were also connector tool names (claude-fable-5-2). Adopted: every operation has its own name.
- Check the connector's `url` against the record's `address` (claude-fable-5-2). Adopted.
- Do not add `Artifact` or `ArtifactData` to the skill's `allowed-tools` (claude-fable-5-2). Kept out; the skill says to pass `capabilities` as given and never to republish after a refusal.
- Record a real publish before relying on it (both), and whether `ArtifactData` takes a limit of 1,000. Not done: this change made no write to any artifact. Listed under Risks.
- Choose the tool set explicitly per copy (gpt-6.2-sol), or drop the connector (claude-fable-5-2). Not adopted: the issue asks for both sets, and detection keeps one record format across them.
- Pass the build's per-file hashes to `status` instead of reading full SHA-256 values (claude-fable-5-2). Not adopted: it changes the protocol; `read_artifact_files` keeps the digest exact.
- Require an atomic version precondition for the built-in publish (gpt-6.2-sol). Not available in the tool; the same-session read guard and the confirming read are what the tool offers.
