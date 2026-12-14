# sitesync

sitesync is a lightweight agent-neutral web application utility. It publishes one web application to several hosts, such as GitHub Pages, Claude artifacts and ChatGPT Sites, and keeps the data its readers write in git.

It is for people who publish a small interactive site in more than one place and want the readers' comments, scores or votes from every copy kept in a repository they control. sitesync checks a site against its manifest and brings rows that readers wrote on a host into git through a pull request; the site's next publish shows every copy's rows on every copy.

**Status:** early. `check` and `pull` from a saved rows file work today. Publishing and reading hosts directly are not built yet; see [What works and what does not](#what-works-and-what-does-not).

[See the demo site](https://codekiln.github.io/sitesync/): a chat app, a game and a document editor, each built as a sitesync site.

## Try it

You need Rust and git. Build the CLI and check a demo site:

```sh
git clone https://github.com/codekiln/sitesync
cd sitesync
cargo build --release --locked
./target/release/sitesync check site/chat
```

`check` prints each collection of rows the site declares, what a reader can do with it on each copy, and how many rows git holds from each origin. It ends with `check chat: ok`, or with one `problem:` line for each row or file that breaks the manifest. To check your own site, pass its folder: a folder with `sitesync.json` and `data/`.

To merge rows that a host returned, saved to a file:

```sh
./target/release/sitesync pull site/chat --from chatgpt --collection messages rows.json
```

Run `sitesync help pull` for the options.

## How it works

Each site has one manifest, `sitesync.json`. It lists the site's copies and each collection of rows readers write. For every collection and every copy, it says what a reader can do there:

- `write`: the copy stores the row.
- `form`: the copy opens a GitHub issue form; a later pull brings the row into git.
- `link`: the copy sends the reader to another copy that can store the row, with a reason.
- `none`: the reader cannot use the feature on this copy, with a reason.

Rows live in git as `data/<collection>.jsonl`, one row per line, each keyed by the host it came from and its id there. Only a pull from a host can add or change that host's rows, so two hosts never edit the same row and the merge never has a conflict to resolve.

- [The manifest](docs/manifest.md): every key a manifest may hold.
- [Rows in git](docs/rows.md): the row format and how `pull` merges.
- [Security](docs/security.md): what sitesync refuses and why it uses no crates.
- [Make your own copy](docs/make-your-own-copy.md): publish the demos under your own accounts.

## What works and what does not

| Part | State |
| --- | --- |
| Manifest checks and `sitesync check` | Works |
| `sitesync pull` from a saved rows file | Works |
| Demo site on GitHub Pages | Works; GitHub's Pages actions deploy it after `check` passes |
| Adapter protocol, `plan` and `apply`, GitHub Pages adapter | Not built ([#4](https://github.com/codekiln/sitesync/issues/4)) |
| Claude artifact adapter | Not built ([#5](https://github.com/codekiln/sitesync/issues/5)) |
| ChatGPT Sites adapter | Not built ([#6](https://github.com/codekiln/sitesync/issues/6)) |
| Uploaded files and restore | Not built ([#7](https://github.com/codekiln/sitesync/issues/7)) |

The design behind these phases is the report [A Rust CLI to publish and sync database-backed sites across ChatGPT Sites, Claude Artifacts and GitHub Pages](https://codekiln.github.io/logseq-encode-garden/ChatGPT/Sites/Report/26/12/A-Rust-CLI-to-Publish-and-Sync-Database-Backed-Sites-Across-ChatGPT-Sites-Claude-Artifacts-and-GitHub-Pages/).

## Dependencies

The SDK (`crates/sitesync-sdk`) and the CLI (`crates/sitesync`) use the Rust standard library and nothing else. [CI](https://github.com/codekiln/sitesync/actions/workflows/ci.yml) fails when the dependency tree holds any other package. [Security](docs/security.md) explains why.

## Contributing

Work starts from a [GitHub issue](https://github.com/codekiln/sitesync/issues). `mise run ci` runs every check CI runs. [AGENTS.md](AGENTS.md) holds the conventions, for people and for coding agents.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your choice.
