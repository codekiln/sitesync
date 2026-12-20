# Design

## Context

A work order lives in `<state>/work/<id>/order.json`, and the core keeps its SHA-256 in `<state>/orders/<id>`. The order records the `--state` folder, and `resume` refuses a `--state` that names another one. It records nothing about the adapters file, so `sitesync resume` finds the file again from `--adapters`, then `$XDG_CONFIG_HOME`, then `$HOME` (`crates/sitesync/src/main.rs`, `load_adapters`). `sitesync-live resume` loads the run's own adapters file in `live:test` and `env.adapters_file()` in `demo:deploy`.

The state folder is `SITE/.sitesync/` unless `--state` names another, so a repository can hold an order and a hash that matches it. The hash shows an order changed after it was written; it does not show that sitesync wrote it.

## Goals / Non-Goals

**Goals:**

- `resume` uses the same adapters file as the command that wrote the order, whatever the agent's shell sets.
- An order cannot choose which adapters file, and so which program, runs.

**Non-Goals:**

- Checking who wrote an order. A forged order can still list calls that `order show` prints before `resume` runs; that is true today and is not changed here.

## Decisions

### The order records the path, and resume checks it

The order gains `adapters`, the path `Adapters::load` accepted. That path is already absolute and passes through no symbolic link, so it is recorded as loaded, as UTF-8; a path that is not UTF-8 is refused when the order is written. `resume` compares the file it was given with the recorded one in `agent::resume`, before it looks up an entry or starts a program, so `sitesync` and both `sitesync-live` continuations get the same check.

Alternative: `resume` loads the recorded file when no `--adapters` is given. The second opinions from Claude (Fable) and Codex both found that this lets a repository that holds a forged order and hash pick any adapters file the person owns outside the working tree, such as one in a sibling folder or `/tmp`. `check_trusted` checks mode bits and location, not ownership or the person's choice. An entry such as `program: /usr/bin/python3` with `env: {PYTHONPATH: …}` would then run code. Rejected.

Alternative: keep the order's hash outside any repository, under the person's state folder, so a forged order fails the hash. Codex suggested it. It protects `order show` too, but moves every order's hash, needs a location the SDK can be given without reading the environment, and brings back the same shell-mismatch problem for that location. Left for its own issue.

### The exit-4 line carries the file

`sitesync` already ends an agent stop with `{"order":"…"}` on its own standard output, which the person's or agent's command reads directly. It now prints `{"order":"…","adapters":"…"}`, the file it loaded. The skill passes that file to `resume --adapters`, so the path comes from the command the person ran and never from the order. `resume` prints the same line when it stops again, so every later round carries it.

When the skill continues an order with no exit-4 line in front of it, such as one the person points at later, it runs `sitesync resume ORDER` with no flag. If `resume` refuses because the files differ, the skill shows the person the message and stops. It does not take the path from the message, because that path came from the order.

### No digest of the adapters file

`resume` already checks every call against the allowlist in the file as it reads now, so narrowing a tool list between the stop and the resume takes effect. A digest would block that edit, and a digest inside a forgeable order would prove nothing. Both second opinions agreed.

### Order format version 3

`ORDER_VERSION` goes to 3, and a version 2 order gets the existing "run the command that wrote it again" refusal. Orders live minutes to hours, so no migration. `from_value` requires `adapters` to be a string exactly when `command` is not `harness`, as it ties `run` to `by`.

## Risks / Trade-offs

- [An agent drops the flag] → `resume` without the flag works when the default file is the one used, and refuses with both paths named otherwise; nothing runs from the wrong file.
- [The person moves or renames the adapters file between stop and resume] → `resume` refuses; running the command again writes a new order.
- [Forged orders can still show calls to the agent] → unchanged by this change; the skill still checks each call's tool against the operations it knows and refuses any other.

## Migration Plan

Ship the core, `sitesync-live` and the skill together. An order written before the upgrade is refused with the message to run the command again.
