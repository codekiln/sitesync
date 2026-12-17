# sitesync

[![CI](https://github.com/codekiln/sitesync/actions/workflows/ci.yml/badge.svg)](https://github.com/codekiln/sitesync/actions/workflows/ci.yml)

sitesync is a lightweight agent-neutral web application utility: a small command-line tool that works the same whether a person, a CI job or any AI agent runs it. It is designed to publish one web application to several hosts, such as GitHub Pages, Claude artifacts and ChatGPT Sites, and to keep the data its readers write in git.

It is for people who publish a small interactive site in more than one place and want the readers' comments, scores or votes from every published copy kept in a repository they control. Each site declares its rules in one file, the manifest. sitesync checks a site against its manifest and merges rows that readers wrote on a host into the site's files; you commit them on a branch and merge them through a pull request.

**Status:** early. `check` works today, and so does `pull` from a rows file you save yourself. GitHub Pages, Claude artifacts and ChatGPT Sites have adapters: `plan` and `apply` publish a site to each host, and `pull` reads the rows readers send through GitHub issue forms or write to an artifact's or a Site's database. The demo pages cannot yet save a row on a Claude artifact or a ChatGPT Site; see [What works and what does not](#what-works-and-what-does-not).

[See the demo site](https://codekiln.github.io/sitesync/): a chat app, a game, a document editor and a negotiation coach, each built as a sitesync site and published to GitHub Pages by `sitesync apply`.

## Try it

You need git and [Rust](https://rustup.rs/). The first build downloads the Rust version pinned in `rust-toolchain.toml`. Build the CLI and check a demo site:

```sh
git clone https://github.com/codekiln/sitesync
cd sitesync
cargo build --release --locked
./target/release/sitesync check site/chat
```

`check` prints each collection of rows the site declares, what a reader can do with it on each copy, and how many rows git holds from each host, or from git. Its last line is `check chat: ok`, where `chat` is the site's name from its manifest. When rows break the manifest, it prints one `problem:` line for each, ends with a count such as `check chat: 2 problems`, and exits with status 1. A file it cannot read at all, such as a rows file with a malformed line, stops it with a `sitesync:` error and status 2.

To check your own site, pass its folder: a folder with `sitesync.json`, and `data/` once it holds rows. [The manifest](docs/manifest.md) lists every key `sitesync.json` may hold.

`pull` merges one host's rows of one collection from a JSON file into the site's `data/` folder. Until an adapter for the host exists, you save that file yourself in the format [Rows in git](docs/rows.md#how-pull-merges) describes:

```sh
cat > rows.json <<'JSON'
[{"id": "c-201", "channel": "git:general", "text": "Hello from a pulled row.", "author_name": "Sam", "created_at": "2026-12-14T10:00:00Z"}]
JSON
git switch -c try-pull
./target/release/sitesync pull site/chat --from chatgpt --collection messages rows.json
```

Each row needs an `id`; a row without one is skipped. The example switches to a branch first because `pull` refuses to run on the default branch: rows reach it only through a pull request.

Run `sitesync help pull` for the options.

## How it works

Each site has one manifest, `sitesync.json`. It lists the site's copies and each collection of rows readers write. For every collection and every copy, it says what a reader can do there:

- `write`: the copy stores the row.
- `form`: the copy opens a GitHub issue form; a later pull brings the row into git.
- `link`: the copy sends the reader to another copy that can store the row, with a reason.
- `none`: the reader cannot use the feature on this copy, with a reason.

The manifest can also declare features: things a page asks its host to do, such as asking a model or reading text aloud. For each copy, a feature's answer is `use`, `link` or `none`; the page uses the host where the answer is `use` and shows the reason or the link everywhere else.

Rows live in git as `data/<collection>.jsonl`, one row per line, each keyed by the host it came from and its id there. Only a pull from a host can add or change that host's rows, so `pull` never has to choose between two hosts' versions of one row.

sitesync reaches each host through an adapter: a separate program that publishes to and reads from one host and holds that host's credentials. The library and CLI open no network connection and hold no credential, and adding a host means adding an adapter, not changing them. `plan` lists the copies whose host does not show their current build, `apply` publishes them, and `pull --from COPY` reads a copy's rows. The GitHub Pages adapter, `sitesync-pages`, publishes with `git` and reads issue forms with the GitHub CLI, `gh`. The Claude artifact adapter, `sitesync-claude`, and the ChatGPT Sites adapter, `sitesync-chatgpt`, work through an AI agent's session: sitesync stops and lists the tool calls to make, for Claude Code's artifact tools or for Codex's Sites plugin, and continues when the agent has saved their results.

- [The manifest](docs/manifest.md): every key a manifest may hold.
- [Rows in git](docs/rows.md): the row format and how `pull` merges.
- [Adapters](docs/adapters.md): set up the GitHub Pages, Claude artifact or ChatGPT Sites adapter, or write one.
- [Host abilities](docs/abilities.md): let a page ask its host for a model, speech, dictation, uploads, presence or connectors, and see what each host offers and who pays.
- [Security](docs/security.md): what sitesync refuses, and why it uses no third-party Rust packages.
- [Make your own copy](docs/make-your-own-copy.md): publish the demos to your own GitHub Pages, Claude artifacts and ChatGPT Sites, and run the live test there.
- [Architecture](docs/architecture.md): the crates and library modules, and how each command flows through them, for contributors who read or change the code.

## What works and what does not

| Part | State |
| --- | --- |
| Manifest checks and `sitesync check` | Works |
| `sitesync pull` from a saved rows file | Works |
| Demo site on GitHub Pages | Works; `sitesync apply` publishes it after `check` passes |
| The adapter protocol, and `plan`, `apply` and `pull --from COPY`, which publish and read rows through adapters | Works; see [Adapters](docs/adapters.md) |
| GitHub Pages adapter: publish, and rows from issue forms | Works; see [Set up the GitHub Pages adapter](docs/adapters.md#set-up-the-github-pages-adapter) |
| Claude artifact adapter: publish through an agent, and rows from the artifact's database | Works; see [Set up the Claude artifact adapter](docs/adapters.md#set-up-the-claude-artifact-adapter). The demo pages cannot yet save a row to an artifact's database |
| ChatGPT Sites adapter: publish through Codex, and rows from the Site's database | Works; see [Set up the ChatGPT Sites adapter](docs/adapters.md#set-up-the-chatgpt-sites-adapter). Tested end to end against a stand-in host; a live run read a Site's status and rows, but has not yet published. The demo pages cannot yet save a row to a Site's database |
| Publishing the demos to your own copies, and a live test of each host in your accounts | Works; see [Make your own copy](docs/make-your-own-copy.md). On ChatGPT the test's rows come from the Site's database migration, because no Sites tool writes rows |
| Feature `ai`: ask a model | Claude artifact: yes, as the reader, counted against the reader's own Claude use. ChatGPT Site: through a route in the Site's own code, with a key the owner keeps and pays for; tested against stand-ins only. GitHub Pages: no. See [Host abilities](docs/abilities.md) |
| Feature `presence`: who else has the page open | Claude artifact only |
| Feature `speech`: read text aloud | Claude artifact only, for readers in the owner's organization |
| Feature `dictation`: turn speech into text | Claude artifact only, in Chromium, for readers in the owner's organization |
| Feature `upload`: a reader uploads a file | Claude artifact only, for readers who can edit the artifact |
| Feature `connectors`: call a reader's own connector tools | Claude artifact only, for the declared tools |
| Features on a live Claude artifact | Tested against a stand-in host and browser only; not yet run on a live artifact |
| Keeping uploaded images in git, and restoring a copy's lost rows to its host | Not usable yet: no shipped adapter sends images or restores rows ([#7](https://github.com/codekiln/sitesync/issues/7)). `sitesync pull` already checks and keeps the images an adapter sends, and `sitesync plan --restore COPY` with `apply` puts a copy's lost rows back; see [Restore a copy's rows](docs/adapters.md#restore-a-copys-rows) |

The design behind the parts in this table is the report [A Rust CLI to publish and sync database-backed sites across ChatGPT Sites, Claude Artifacts and GitHub Pages](https://codekiln.github.io/logseq-encode-garden/ChatGPT/Sites/Report/26/12/A-Rust-CLI-to-Publish-and-Sync-Database-Backed-Sites-Across-ChatGPT-Sites-Claude-Artifacts-and-GitHub-Pages/).

## Dependencies

Every part of sitesync uses the Rust standard library and no third-party packages, which Rust calls crates: the library (`crates/sitesync-sdk`), the command-line tool (`crates/sitesync`), the three adapters (`crates/sitesync-pages`, `crates/sitesync-claude`, `crates/sitesync-chatgpt`), the code the Claude and ChatGPT adapters share (`crates/sitesync-agent-step`), and the program that deploys the demos and runs the live test (`crates/sitesync-live`). So no outside code runs when sitesync is built or run. [CI](https://github.com/codekiln/sitesync/actions/workflows/ci.yml) fails when the dependency tree holds any other package. [Security](docs/security.md) explains why.

## Contributing

Work starts from a [GitHub issue](https://github.com/codekiln/sitesync/issues). With [mise](https://mise.jdx.dev/) installed, `mise run ci` runs every check CI runs. [AGENTS.md](AGENTS.md) holds the conventions, for people and for coding agents.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your choice.
