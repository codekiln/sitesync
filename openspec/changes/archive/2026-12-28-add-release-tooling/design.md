## Context

The workspace holds seven crates that share `version = "0.0.0"` from `[workspace.package]`. Five of them build programs a person runs: `sitesync`, `sitesync-pages`, `sitesync-claude`, `sitesync-chatgpt` and `sitesync-live`. Two packages also build test programs: `sitesync-fake-adapter` in `crates/sitesync`, and `sitesync-live-test-pages` and `sitesync-live-test-adapter` in `crates/sitesync-live`. `rust-toolchain.toml` pins Rust 1.100.1, and `[profile.release]` sets `strip = true`. While this change was in progress, an eighth crate, `sitesync-s3`, added a sixth program, and `crates/sitesync` gained the test program `sitesync-fake-store`; the release ships `sitesync-s3` and leaves the test program out like the others.

The maintainer's other Rust repositories, codekiln/clilint and codekiln/logseq-gardener, release with release-plz in Git-only mode and cargo-dist, from a `Prepare release` workflow that signs in as a GitHub App through the secrets `RELEASE_APP_ID` and `RELEASE_APP_PRIVATE_KEY`. This repository has no secret. #11 says adding a secret is the maintainer's decision, and the maintainer decided that sitesync publishes to crates.io only after it has proven useful on the maintainer's own sites.

GitHub starts no workflow for a tag or pull request that a workflow creates with its own `GITHUB_TOKEN`. That rule is why the other repositories use an App: a release pull request opened by `GITHUB_TOKEN` gets no CI, and a tag it pushes starts no release build.

## Goals / Non-Goals

**Goals:**

- A tagged release with binaries a person can download, check against a checksum and an attestation, and pin.
- No new repository secret, and no change to repository settings.
- The same release pull request and changelog shape as clilint, so one way of releasing works across the maintainer's Rust tools.

**Non-Goals:**

- Publishing to crates.io.
- Installers (shell, PowerShell, Homebrew). A person installs from the archive, or through mise's `github:` backend, which reads GitHub Releases.
- Identical binaries on macOS and Windows. The check covers the Linux build.

## Decisions

### One version and one tag for the workspace

Every crate keeps `version.workspace = true` and joins one release-plz `version_group`, so release-plz bumps them together. The workspace-wide tag name is `v{{ version }}`, so every crate finds the previous release by the same tag, and only `sitesync` has `git_tag_enable`. Only `sitesync` writes a changelog, `CHANGELOG.md` at the repository root, and `changelog_include` adds the commits of the other six crates. The path dependencies between crates drop their `version = "0.0.0"` keys, which would otherwise pin a version nothing is published under. Separate versions per adapter would let an adapter release without the core, but the adapter protocol is still changing in step with the core, and a person would have to work out which versions go together.

The first release is `v0.1.0`, set by hand in `Cargo.toml`, since release-plz releases an untagged crate at the version it already holds. With no tag, release-plz also ignores `changelog_include`, so the `v0.1.0` changelog lists only commits to the `sitesync` crate; `mise run release:impact-test` has a case with no tag that shows this. Until `v1.0.0`, a `feat` commit raises the minor version and a `fix` the patch version; a breaking commit (`!`) raises the minor version. clilint sets `features_always_increment_minor = false`, under which a `feat` before `1.0.0` raises only the patch version, so this repository sets it to `true`.

### release-plz in Git-only mode, run from the maintainer's machine

`release-plz.toml` follows clilint's and logseq-gardener's: `git_only = true`, `publish = false`, `git_release_enable = false`, and the same commit parsers for gitmoji titles. Two mise tasks run locally:

- `mise run release:prepare` runs `release-plz release-pr` with `GIT_TOKEN` set from `gh auth token`, which needs the `repo` scope. It opens or updates the pull request `🔖 chore(release): prepare v<version> (#11)`. It is an ordinary pull request from the maintainer's account, so CI runs on it, and it merges like any other.
- `mise run release:tag` fetches `origin` with its tags, refuses unless local `main` matches `origin/main` and the working tree is clean, reads the version from `Cargo.toml`, and, when `v<version>` does not exist, creates an annotated tag on that commit and pushes it with `git push`. A tag pushed with the maintainer's sign-in sends the `push` event that the generated release workflow listens for. GitHub documents only the `create` event for a tag made through its API, so the task pushes with git and leaves tagging out of release-plz.

Alternatives considered:

- A `Prepare release` workflow with a GitHub App, as in clilint. It releases with no person present, but needs two secrets, which is the maintainer's decision. The local tasks work now, and the workflow can be added later without changing the tag, the changelog or the release workflow.
- A workflow using `GITHUB_TOKEN`, with the release build called from the same run. The release pull request would get no CI, and opening it needs the repository setting that lets Actions create pull requests.

### cargo-dist builds and publishes the GitHub Release

`dist-workspace.toml` pins cargo-dist 0.32.0, with `hosting = "github"`, `installers = []`, `github-attestations = true`, `pr-run-mode = "skip"` (CI already runs on pull requests), `github-action-commits` to pin each action to a commit as the other workflows here do, `cache-builds = false` so no shared cache feeds a release build, and these targets: `aarch64-apple-darwin`, `x86_64-apple-darwin`, `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu` and `x86_64-pc-windows-msvc`. `plan-jobs = ["./release-checks"]` runs `rustup toolchain install`, `mise run ci` and the `repro` check before any build. cargo-dist's generated `host` job can still run when every build job was skipped, so `release:tag` waits for the release workflow and then checks that the release holds every expected archive, checksum and attestation, and prints what is missing. cargo-dist generates `.github/workflows/release.yml`; `mise run dist:check` fails when the file no longer matches the configuration.

The two library crates have no programs and produce no archive. The test programs stay out of the archives through cargo-dist's per-package `binaries` setting, which lists the programs to ship for `sitesync` and `sitesync-live`. Cargo's `required-features` would skip compiling them, but cargo-dist 0.32 still expects every `[[bin]]` when it packages, and the tests find them through `CARGO_BIN_EXE_*`, which examples do not provide.

### Identical builds, checked on Linux

Two builds can differ by the folders they ran in, which `rustc` writes into panic messages and debug paths. A build setup step that cargo-dist adds before each build sets `RUSTFLAGS` with `--remap-path-prefix` for the checkout, `CARGO_HOME` and the toolchain folder, and sets `SOURCE_DATE_EPOCH` from the tagged commit's time. Cargo's `trim-paths` profile setting would do this in `Cargo.toml`, but Cargo 1.100.1 still treats it as unstable.

The linker and the C runtime come from the runner image, so the check runs on the same runner image cargo-dist builds Linux on. A CI job, `repro`, builds the `dist` profile for `x86_64-unknown-linux-gnu` twice, in two folders with different paths, with the same flags, and fails when any program's SHA-256 differs. The job runs on pull requests that touch `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `dist-workspace.toml` or the build setup. On a release tag, the release-checks workflow runs it and prints each program's SHA-256. After the release is published, the maintainer compares those digests with the programs extracted from the published Linux archives and records the result in `docs/release-history.md`. The comparison is a step of the release, not a workflow job: the `repro` job runs before the build, the published archive exists only after the `host` job, and a job after `host` would have to be added outside the workflow cargo-dist generates, which `dist:check` keeps unchanged. It compares programs, not archives: an archive holds file times, so two archives of the same programs can differ.

### How a person checks and installs a release

`docs/releases.md` shows `gh release download v<version>`, `sha256sum --check`, and `gh attestation verify <archive> --repo codekiln/sitesync`, and how a project pins sitesync in its own `mise.toml` with mise's `github:` backend. That backend installs one archive per tool entry, so the guide shows one entry per program, each choosing its archive, and task 5.1 checks the lines against the first release.

## Risks / Trade-offs

- [A release needs the maintainer, or an agent on the maintainer's machine, to run two tasks] → The tasks print what they did and what comes next; the App workflow can replace them later.
- [`release-plz release` run from a stale `main` tags the wrong commit] → `release:tag` refuses unless local `main` matches `origin/main` and the working tree is clean.
- [The remap flags leave some other path or time in the binary] → The `repro` job finds it before a release does; the flags are the only reproducibility input to change.
- [cargo-dist's generated workflow downloads cargo-dist with `curl | sh` in a job that can write releases] → The download names the pinned cargo-dist version; task 2.4 records each action and download in `docs/releases.md`, and `dist:check` refuses a hand edit.
- [An attestation proves where a binary was built, and nothing about the source review] → `docs/releases.md` says what the attestation shows.

## Migration Plan

Merge the change, run `release:prepare`, merge the release pull request, run `release:tag`, and check the release: every archive present, checksums matching, `gh attestation verify` passing for every archive, the Linux programs matching the `repro` digests, and the installed `sitesync --version` printing the release version. A failed release keeps its tag; the fix ships as the next patch version.

What happened: the `v0.1.0` release failed on its Windows and Apple silicon builds and published nothing. The fix shipped as `v0.1.1`, the first published release, and `v0.2.0` followed. `docs/release-history.md` records each release and the checks that verified it.
