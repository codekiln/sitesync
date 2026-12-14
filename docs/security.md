# Security

sitesync reads rows that anyone who can open a copy may have written, and writes them into a git repository. It treats every row, every rows file and every manifest as possibly hostile.

## What the core refuses

- **Malformed or oversized JSON.** The reader refuses duplicate keys, lone surrogates, fractions, comments, nesting deeper than 32, and input over 16 MiB, before reading further.
- **Names shaped like paths.** Site, copy, collection and field names use lowercase letters, digits, `-` and `_`. Every path sitesync writes is built from names that passed that rule, so a collection named `../../etc/passwd` names no file.
- **Symbolic links** where the data folder, a rows file, a records folder or a build file belongs.
- **Writing rows on the default branch.** Every `pull` refuses to run there, so rows reach the default branch only through a pull request.
- **Rows that claim another host.** The core stamps the origin itself.
- **Undeclared fields, values outside their rules, and control characters,** including terminal escape sequences, so a row cannot change what the person running `pull` sees.
- **A read that would erase a host's rows.** See the removal guard in [Rows in git](rows.md#how-pull-merges).
- **Patterns that could run for minutes.** The field-pattern matcher's time grows with the value's length only.

Row text stays data from end to end. The writer escapes the characters that could close a `<script>` element, and the demo pages insert row text as text, never as markup.

## No crates

The SDK and the CLI use the Rust standard library and nothing else. A crate that a build pulls in runs with the developer's rights at build time, through build scripts and procedural macros, and with the user's rights at run time. With no crates, the code that reads and writes the git record of reader data has no such path.

The cost is that sitesync keeps its own JSON reader, pattern matcher and argument parsing. Each is small and has tests for hostile input.

CI enforces the rule: `mise run deps:check` fails when `cargo metadata` lists any package outside the workspace. Every crate forbids unsafe code, the compiler is pinned in `rust-toolchain.toml`, `Cargo.lock` is committed, and builds use `--locked`. CI workflows read the repository only and pin each action to a commit.

## No network and no credentials

The core opens no network connection, reads no credential, and never reads the clock. The one timer it reads is a monotonic time limit that stops an adapter that runs too long; nothing the core writes depends on it.

Network code and host credentials live in host adapters: separate programs that the core starts and whose answers it treats as hostile. The user chooses each adapter, and the environment it sees, in an adapters file outside the repository, so a pull request can change what is published but never which program runs. An adapter still runs as the user, so treat it as trusted code. [Adapters](adapters.md) lists what the core refuses from one.

## Personal data

A collection with `reach: git` puts its rows in the repository's history, where a later commit cannot fully remove them. Keep a collection on its host (`reach: host`) when its rows hold anything a reader may later want erased.

## Reporting a problem

Open a [GitHub issue](https://github.com/codekiln/sitesync/issues) for a bug. For a problem that could hurt users if published first, open an issue that says only that you have a security report, and the maintainer will arrange a private channel.
