# Releases

A release of sitesync is a GitHub release with one archive per target, a SHA-256 checksum for each archive, and an attestation of where each archive was built. cargo-dist generates the workflow that builds them, `.github/workflows/release.yml`, and runs it only when a `v<version>` tag is pushed.

## What the release workflow downloads

Every program in a release archive is built from this repository's source by the jobs below. This section lists everything those jobs fetch from outside the repository, and how each one is pinned, so a reader can judge what a release build trusts.

### Actions

`dist-workspace.toml` pins each action in `release.yml` to a commit under `[dist.github-action-commits]`, and `mise run dist:check` fails when `release.yml` no longer matches that file. The release checks workflow, `.github/workflows/release-checks.yml`, pins its actions by hand, as the other workflows here do.

| Action | Pin | Used in | What it does |
| --- | --- | --- | --- |
| `actions/checkout` | `d23441a48e516b6c34aea4fa41551a30e30af803` (v6.1.0) | `release.yml`, every job | Checks out the tagged commit. |
| `actions/upload-artifact` | `cf430e030ddbb5b0abf93d22962f4752f3646cd9` (v7.0.2) | `release.yml` | Passes the plan, the archives and the checksums between jobs. |
| `actions/download-artifact` | `9000827ccba6bdab643e8b6fd33ac0654aef8333` (v8.0.2) | `release.yml` | Reads what an earlier job uploaded. |
| `actions/attest` | `1e69f48acb82d1966a394da916b4c1698aa569d6` (v4.2.2) | `release.yml`, build jobs | Writes the attestation that `gh attestation verify` checks. |
| `actions/checkout` | `3d3c42e5aac5ba805825da76410c181273ba90b1` (v7.0.1) | `release-checks.yml`, `repro.yml` | Checks out the tagged commit for the CI checks and the identical-build check. |
| `jdx/mise-action` | `ea69a564b0fc6275e517b0f8e00bb1c5cb3cbedd` (v5.6.1) | `release-checks.yml` | Installs mise and the tools in `mise.toml`. |

### Downloads

| Download | Pin | Used in | What it does |
| --- | --- | --- | --- |
| cargo-dist installer, `cargo-dist-installer.sh` or, on Windows, `cargo-dist-installer.ps1`, from the cargo-dist GitHub release | The release tag `v0.32.0`, from `cargo-dist-version` in `dist-workspace.toml`. The script itself has no checksum. | `release.yml`, the `plan` job and every build job | Installs `dist`, which builds and packs the archives. |
| Rust 1.100.1, from `static.rust-lang.org` through the rustup on the runner image | `rust-toolchain.toml`. rustup checks each download against the checksum Rust publishes. | `release.yml` build jobs and `release-checks.yml` | Compiles the programs. |
| rustup, from `sh.rustup.rs` | None | `release.yml` build jobs, only when a build runs in a container | Installs Rust in a container that lacks it. No target here builds in a container, so this step is skipped. |
| mise | The latest release, since the release checks set no mise version | `release-checks.yml` | Runs `mise run ci`. |
| Tools in `mise.toml` | `release-plz` and `cargo-dist` at exact versions; `node` at major version 24; `lefthook`, `rumdl`, `@fission-ai/openspec` and `rulesync` at their latest release | `release-checks.yml` | Run the CI checks. None of them goes into an archive. |

### Runners

The build jobs run on GitHub-hosted runner images that cargo-dist chooses for each target: `macos-14` for `aarch64-apple-darwin`, `macos-15-intel` for `x86_64-apple-darwin`, `ubuntu-22.04` for `x86_64-unknown-linux-gnu`, `ubuntu-22.04-arm` for `aarch64-unknown-linux-gnu`, and `windows-2022` for `x86_64-pc-windows-msvc`. The `plan`, `host` and `announce` jobs run on `ubuntu-22.04`, and the release checks on `ubuntu-latest`. GitHub updates these images, so the system linker and C library a build uses can change between releases.

## Identical builds

Two builds of one commit in different folders make the same programs. Before each release build, `release.yml` runs `.github/build-flags.sh`, which sets `RUSTFLAGS` to replace the checkout, Cargo and Rust toolchain folders with fixed names in the programs, and sets `SOURCE_DATE_EPOCH` to the commit's time.

`mise run dist:repro` checks this: it builds the `dist` profile twice in two folders with those flags and fails when any program's SHA-256 differs, naming the program. The `Identical builds` workflow, `.github/workflows/repro.yml`, runs it for `x86_64-unknown-linux-gnu` on `ubuntu-22.04`, the runner image the Linux x86-64 release build uses. It runs on every pull request that changes a `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `dist-workspace.toml` or the build flags, and in the release checks before any release build.
