# Tasks

## 1. Digest

- [x] 1.1 SHA-256 in the SDK with the standard library; verify with the NIST short and long message vectors in a test
- [x] 1.2 Build-folder digest over sorted `<path>\0<file digest>\n` lines, refusing links, non-regular files, control characters in paths and the size limits; verify with tests named for each refusal and a same-digest-after-copy test

## 2. Protocol messages

- [ ] 2.1 Request and answer types for `describe` (with `versions`, `publish`, `access`, `agent`, `limits`), `status`, `publish` (with `from`) and `pull`, every request but `describe` carrying `site`, `copy` and `record`, parsed with the strict JSON reader and refusing unknown keys, an `address` that is not a plain `https` URL, and a `host_id` outside its pattern; verify with a test per answer shape and a hostile test per refusal (unknown key, over 16 MiB, depth over 32, no `ok` line, two `ok` lines, output after `ok`, signed URL or fragment in `address`)
- [ ] 2.4 One function that makes adapter-supplied text safe to print: removes escape sequences, C0 and C1 controls and bidirectional overrides; verify with a test per kind
- [ ] 2.3 Map pull rows (`id`, `at`, `author`, `fields`) to the merge's input; verify a row round-trips to the same `data/` line as the file-fed pull
- [ ] 2.2 A scripted fake adapter binary used only by tests, which answers from a script file; verify that the protocol tests drive every request through it

## 3. Running an adapter

- [ ] 3.1 Read the adapters file (`--adapters`, then `$XDG_CONFIG_HOME`, then `~/.config`), with `<absolute site folder>#<copy>` overriding `<copy>`, refusing a file or program inside the working tree, behind a link, writable by others, or not absolute; verify with a test per refusal
- [ ] 3.2 Start the adapter with no shell, exactly the entry's environment, a working folder outside the checkout, one request on input, both pipes drained on threads, standard error capped at 64 KiB, and a monotonic time limit that kills it; verify with an environment test, a non-zero-exit test, and a hostile adapter that never answers being stopped

## 4. Agent step

- [ ] 4.1 `needs` answers are checked against the adapter's `tools` allowlist (write tools only in `publish` under `apply`; 20 calls, 10 rounds), then written as a work order under `.sitesync/work/<id>/` with its hash kept in `.sitesync/orders/`; exit 4; verify with tests for a disallowed tool, a write tool in `status`, and the round limit
- [ ] 4.2 `sitesync result ORDER N [--failed]` saves one call's raw output once; `sitesync resume ORDER` checks the hash, reports missing results, repeats `apply`'s checks for a publish, sends a `status` round before repeating a write whose result is missing, and sends the request with results capped at 16 MiB each; verify with the fake adapter, an edited-order test, an oversized-result test, a half-finished-order test, and a pull that needs the agent on its first page and still merges every page once

## 5. Records

- [ ] 5.1 Copy record type with fixed keys (`v`, `site`, `copy`, `address`, `host_id`, `digest`, `commit`), read by `check`, written through a temporary file under a `records/` folder that is not a link; `check --adapters` also compares the manifest's access with each adapter's `describe`; verify `check` fails a record with an unknown key, passes a site with no records, and never starts an adapter without `--adapters`

## 6. Plan and apply

- [ ] 6.1 `sitesync plan` writes the plan file with steps and the informational `pulls`, refuses uncommitted changes, treats `live: null` as a publish step, an unreachable host as an error, and a copy that shows `to` with a missing or stale record as a `record` step, and exits 3 only with `--detailed-exitcode`; verify against the fake adapter with nothing to do, one changed copy, a missing copy and an unreachable host
- [ ] 6.2 `sitesync apply` with its refusals (HEAD, changes other than its records and `.sitesync/`, HEAD not the default branch's tip by `--default-branch` or `origin/HEAD`, build digest), `git` run with a cleared environment, staging of the checked files, `status` before and after each publish, and a record written only when the live digest matches; verify with a test that stops after each step, a rerun that reaches the planned state, a crash-before-record test, and a test per refusal

## 7. Pull through an adapter

- [ ] 7.1 `pull --from COPY` without a file asks only for collections with `write` or `form` access on that copy, gathers every page of every collection before one merge, treats a read as complete only on a last answer with no cursor and `complete`, refuses a repeated cursor and the page, row and byte limits, and writes all row files together; verify the rows match a file-fed pull, and tests for an incomplete `state` read, a repeated cursor and a contradictory last page
- [ ] 7.2 Every `pull` refuses the default branch (#16); verify with a test on a repository whose current branch is the default

## 8. Documentation

- [ ] 8.1 `docs/adapters.md` explains the adapters file, the protocol and the agent step for an adapter author; `sitesync help plan`, `apply`, `resume` and `pull` describe the new behavior; run rumdl on changed Markdown
