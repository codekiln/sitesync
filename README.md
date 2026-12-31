# sitesync

[![CI](https://github.com/codekiln/sitesync/actions/workflows/ci.yml/badge.svg)](https://github.com/codekiln/sitesync/actions/workflows/ci.yml)

sitesync lets you publish one interactive web app from a git repository to several hosts, such as GitHub Pages, Claude artifacts and ChatGPT Sites, and bring what readers submit on each host back into git, where you review it in a pull request before it becomes part of the site.

It is a small command-line tool that works the same whether you, a CI job or an AI agent runs it. Each app declares in one file, the manifest, which reader submissions it keeps and what a reader can do on each host.

**Status:** early. Live runs have published the demos to all three hosts. Bringing submissions back has run live from a Claude artifact's and a ChatGPT Site's database, and is tested with stand-ins for GitHub Pages issue forms. The demo pages cannot yet save a submission on a Claude artifact or a ChatGPT Site. [What has been verified on each host](#what-has-been-verified-on-each-host) has the details.

## See the demo

[The demo site](https://codekiln.github.io/sitesync/) holds a chat app, a game, a document editor, a negotiation coach, a photo gallery and a canal-lock puzzle. Each is a sitesync app, kept in this repository under `site/` and published to GitHub Pages by `sitesync apply`. The messages in the [chat demo](https://codekiln.github.io/sitesync/chat/) are made-up rows kept in `site/chat/data/messages.jsonl`, labeled with the host each one came from. The canal-lock puzzle came after the live runs: CI plays its Claude artifact and ChatGPT Site builds from a local server, and neither host has served it yet.

## Try it

You need git and [Rust](https://rustup.rs/). The first build downloads the Rust version pinned in `rust-toolchain.toml`. Build the CLI and check the chat demo:

```sh
git clone https://github.com/codekiln/sitesync
cd sitesync
cargo build --release --locked
./target/release/sitesync check site/chat
```

`sitesync check` reads the app's manifest and the submissions saved in git, and reports every one that breaks the manifest's rules. For the chat demo it lists each kind of submission, what a reader can do with it on each host, and how many git holds from each host, and ends with `check chat: ok`. `sitesync help check` describes its exit statuses.

To check your own app, pass its folder: a folder with a `sitesync.json` manifest, and a `data/` folder once it holds submissions. [The manifest](docs/manifest.md) lists every key a manifest may hold.

You can also install sitesync and its adapters without building them: download them from the [latest GitHub release](https://github.com/codekiln/sitesync/releases/latest), `v0.1.1` or later, or pin them in your project's `mise.toml`. [Releases](docs/releases.md) shows both ways, and how to check a downloaded archive.

## Bring a submission back to git

On GitHub Pages, a reader of the chat demo posts a message through a GitHub issue form. `sitesync pull` reads the issue and adds the message to the app's files. You can try the merge without an issue by saving the submission yourself. The message below is a made-up sample:

```sh
cat > rows.json <<'JSON'
[{"id": "issue-201", "channel": "git:general", "text": "Sample submission: the seed swap moves to Saturday.", "author_name": "Sam", "created_at": "2026-12-14T10:00:00Z"}]
JSON
git switch -c try-pull
./target/release/sitesync pull site/chat --from pages --collection messages rows.json
git diff
```

`pull` runs only on a branch other than the default branch, so a submission reaches the site only through a pull request. `git diff` shows the one new line, stamped with the host it came from:

```diff
+{"author_name":"Sam","channel":"git:general","created_at":"2026-12-14T10:00:00Z","host":"pages","host_id":"issue-201","id":"pages:issue-201","text":"Sample submission: the seed swap moves to Saturday."}
```

Once that pull request merges and `sitesync apply` publishes the app again, the message appears in the chat demo's `#general` channel on every host. With the Pages adapter set up, `sitesync pull site/chat --from pages` reads the issues directly; [Rows from issue forms](docs/adapters.md#rows-from-issue-forms) shows how.

## How it works

Each app has one manifest, `sitesync.json`. It lists the hosts the app is published to, called copies, and each kind of submission readers make, called a collection. For every collection on every copy, it says what a reader can do:

- `write`: the copy stores the submission.
- `form`: the copy opens a GitHub issue form; a later pull brings the submission into git.
- `link`: the copy sends the reader to another copy that can store it, with a reason.
- `none`: the reader cannot make this submission on this copy, with a reason.

Submissions live in git as `data/<collection>.jsonl`, one per line, each keyed by the host it came from and its id there. Only a pull from a host can add or change that host's submissions, so `pull` never has to choose between two hosts' versions of one submission.

sitesync reaches each host through an adapter: a separate program that publishes to and reads from one host. sitesync itself opens no network connection and holds no credential. `sitesync plan` lists the copies whose host does not show the app's current build, `sitesync apply` publishes them, and `sitesync pull --from COPY` reads a copy's submissions. The GitHub Pages adapter works with `git` and the GitHub CLI, `gh`. The Claude artifact and ChatGPT Sites adapters work through an AI agent: sitesync stops and lists the tool calls to make, for Claude Code's artifact tools or Codex's Sites plugin, and continues when the agent has saved their results.

- [Adapters](docs/adapters.md): set up the GitHub Pages, Claude artifact or ChatGPT Sites adapter, or write one.
- [Make your own copy](docs/make-your-own-copy.md): publish the demos to your own accounts and run the live test there.
- [The manifest](docs/manifest.md): every key a manifest may hold.
- [Rows in git](docs/rows.md): the format of saved submissions and how `pull` merges them.
- [A data repository](docs/data-repository.md): keep submissions in a private repository of their own, back them up to one folder and restore a site from it.
- [The media store](docs/media-store.md): keep uploaded files in object storage instead of git.
- [Offline use](docs/offline.md): what each host allows offline today, and how sitesync plans to let a page keep a reader's submissions while offline and send them later.
- [Host abilities](docs/abilities.md): let a page ask its host for a model, speech, dictation, uploads, presence or connectors, and see what each host offers and who pays.
- [Security](docs/security.md): what sitesync refuses, and why it uses no third-party Rust packages.
- [Architecture](docs/architecture.md): the crates and how each command flows through them, for contributors.

## What has been verified on each host

"Live" means a run against a real account. "Stand-in" means the repository's tests, which play the host's part with recorded or scripted answers.

| Host | Publish with `plan` and `apply` | Submissions back to git with `pull` |
| --- | --- | --- |
| GitHub Pages | Live: this repository's demo site, and a repository that deploys Pages from a GitHub Actions workflow | Stand-in: issue-form submissions read through a scripted `gh` |
| Claude artifact | Live: the demos, published to artifacts through Claude Code | Live: the live test wrote rows to a test artifact's database and pulled them back. The demo pages cannot yet save a submission to an artifact: the code that saves a reader's own rows is tested against a stand-in only and is turned off on published copies, because each save rewrites all of that reader's submissions, so two devices saving at once can lose one ([How a page saves a row](docs/adapters.md#how-a-page-saves-a-row)) |
| ChatGPT Site | Live: the demos, published to Sites through Codex | Live read of a Site's rows; the live test's rows come from the Site's database migration, because no Sites tool writes rows. The demo pages cannot yet save a submission to a Site |

Host abilities, such as asking a model or reading text aloud, are tested against stand-ins only; [Host abilities](docs/abilities.md) lists what each host offers. The Claude artifact adapter brings readers' uploaded images into git and restores a copy's lost submissions to its artifact, but neither has had a live run yet ([#7](https://github.com/codekiln/sitesync/issues/7)); [Uploads from a Claude artifact](docs/adapters.md#uploads-from-a-claude-artifact) and [Restore a copy's rows](docs/adapters.md#restore-a-copys-rows) describe them.

A data repository, a media store and `sitesync backup` are tested against stand-ins only: a fake store program and a fake host. A test deletes a made-up site's data checkout, store and host, then restores the site from its backup folder alone. The store program for S3-compatible storage, `sitesync-s3`, has not been run against a live service.

The design behind sitesync is the report [A Rust CLI to publish and sync database-backed sites across ChatGPT Sites, Claude Artifacts and GitHub Pages](https://codekiln.github.io/logseq-encode-garden/ChatGPT/Sites/Report/26/12/A-Rust-CLI-to-Publish-and-Sync-Database-Backed-Sites-Across-ChatGPT-Sites-Claude-Artifacts-and-GitHub-Pages/).

## Dependencies

Every part of sitesync uses the Rust standard library and no third-party packages, which Rust calls crates, so no outside code runs when sitesync is built or run. [CI](https://github.com/codekiln/sitesync/actions/workflows/ci.yml) fails when the dependency tree holds any other package. [Security](docs/security.md) explains why.

## Contributing

Work starts from a [GitHub issue](https://github.com/codekiln/sitesync/issues). With [mise](https://mise.jdx.dev/) installed, `mise run ci` runs every check CI runs. [AGENTS.md](AGENTS.md) holds the conventions, for people and for coding agents.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your choice.
