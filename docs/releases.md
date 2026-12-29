# Releases

A release of sitesync is a GitHub release with one archive for each program on each target, a SHA-256 checksum for each archive, and an attestation of where each archive was built. cargo-dist generates the workflow that builds them, `.github/workflows/release.yml`, and runs it only when a `v<version>` tag is pushed.

[Release history](release-history.md) lists every release, the workflow run that built it, and the checks that verified it.

Each archive holds one program, its licenses and the README. The archive is named for the program and the target, such as `sitesync-x86_64-unknown-linux-gnu.tar.xz` or `sitesync-pages-aarch64-apple-darwin.tar.xz`; the Windows archives are `.zip` files. The programs are `sitesync`, the adapters `sitesync-pages`, `sitesync-claude` and `sitesync-chatgpt`, the store program `sitesync-s3`, and `sitesync-live`, which runs live tests in your own accounts. Each program ships for these targets:

| Target | System | Programs |
| --- | --- | --- |
| `aarch64-apple-darwin` | macOS on Apple silicon | all six |
| `x86_64-apple-darwin` | macOS on Intel | all six |
| `x86_64-unknown-linux-gnu` | Linux on x86-64 | all six |
| `aarch64-unknown-linux-gnu` | Linux on ARM64 | all six |
| `x86_64-pc-windows-msvc` | Windows on x86-64 | all but `sitesync-live` |

`sitesync-live` keeps its records private with Unix file modes, so it has no Windows archive. Its `targets` list in `crates/sitesync-live/Cargo.toml` sets this, and `precise-builds = true` in `dist-workspace.toml` makes cargo-dist build each package on its own (`cargo build --package`), so the Windows build never compiles `sitesync-live`.

## Install a release with mise

To pin sitesync in a project, add it to the project's `mise.toml` with [mise's `github:` backend](https://mise.jdx.dev/dev-tools/backends/github.html). That backend installs one archive per tool, so each program gets its own name under `[tool_alias]`, pointing at this repository, and a `matching_regex` that picks its archive. mise picks the target for the machine it runs on:

```toml
[tool_alias]
sitesync = "github:codekiln/sitesync"
sitesync-pages = "github:codekiln/sitesync"
sitesync-claude = "github:codekiln/sitesync"
sitesync-chatgpt = "github:codekiln/sitesync"

[tools.sitesync]
version = "0.1.1"
matching_regex = "^sitesync-(aarch64|x86_64)-"

[tools.sitesync-pages]
version = "0.1.1"
matching_regex = "^sitesync-pages-"

[tools.sitesync-claude]
version = "0.1.1"
matching_regex = "^sitesync-claude-"

[tools.sitesync-chatgpt]
version = "0.1.1"
matching_regex = "^sitesync-chatgpt-"
```

Keep only the adapters for the hosts you publish to. `sitesync`'s pattern names the CPU so that it skips the adapters' archives, whose names also start with `sitesync-`. Run `mise install`, then `sitesync --version` prints `sitesync 0.1.1`. mise checks each download against the digest GitHub lists for it and against the archive's attestation before it installs the program.

## Download and check an archive

Download an archive and its checksum with the [GitHub CLI](https://cli.github.com/), for example the Linux x86-64 `sitesync` from release `v0.1.1`:

```sh
gh release download v0.1.1 --repo codekiln/sitesync \
  --pattern 'sitesync-x86_64-unknown-linux-gnu.tar.xz*'
sha256sum --check sitesync-x86_64-unknown-linux-gnu.tar.xz.sha256
gh attestation verify sitesync-x86_64-unknown-linux-gnu.tar.xz --repo codekiln/sitesync
tar -xf sitesync-x86_64-unknown-linux-gnu.tar.xz
```

On macOS, use `shasum -a 256 --check` in place of `sha256sum --check`. Each release also holds `sha256.sum`, which lists the checksum of every archive in it.

`sha256sum --check` shows that the archive matches the checksum the release lists. `gh attestation verify` shows that GitHub Actions built the archive from this repository, at the tagged commit, in the release workflow. An attestation says where an archive was built. It says nothing about who reviewed the source; for that, read the commits between two release tags.

## Cut a release

The maintainer cuts a release from an up-to-date `main` with no uncommitted changes. Both tasks refuse any other checkout.

1. Run `mise run release:prepare`. It uses [release-plz](https://release-plz.dev/) to read the commit titles merged since the last `v<version>` tag, choose the next version, and open or update the pull request `🔖 chore(release): prepare v<version> (#11)`. The pull request sets the version in `Cargo.toml` and adds the new section of `CHANGELOG.md`. The task signs in with `gh auth token`, which needs the `repo` scope.
2. Read the pull request, wait for CI to pass, and merge it.
3. Update local `main` with `git pull --ff-only` and run `mise run release:tag`. Merging the pull request creates no tag; this step does. It pushes the annotated tag `v<version>` on that commit, which starts the release workflow. It waits for the workflow to finish, then checks that the release holds every archive cargo-dist planned, each with its checksum and its attestation, and lists anything missing.
4. Check the published release as [Release history](release-history.md#how-each-release-was-checked) describes, and add its entry to that page.

When the release workflow fails, the tag stays. Fix the cause in a pull request; the fix ships as the next patch version. When the version already has a tag, `release:tag` creates none and checks the existing release.

### The first release

release-plz chooses the version and the changelog from the commits since the last `v<version>` tag. With no such tag, it treats every crate as a first release: it keeps the version already in `Cargo.toml` and ignores `changelog_include` in `release-plz.toml`, so `CHANGELOG.md` lists only commits that changed the `sitesync` crate. The `v0.1.0` section of `CHANGELOG.md` misses 42 commits to the other crates for this reason. Now that tags exist, later releases list every crate's commits. `mise run release:impact-test` runs a case with no tag, so a change in this behaviour shows up there.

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

The build jobs run on GitHub-hosted runner images: `macos-15-intel` for `aarch64-apple-darwin` and `x86_64-apple-darwin`, `ubuntu-22.04` for `x86_64-unknown-linux-gnu`, `ubuntu-22.04-arm` for `aarch64-unknown-linux-gnu`, and `windows-2022` for `x86_64-pc-windows-msvc`. The `plan`, `host` and `announce` jobs run on `ubuntu-22.04`, and the release checks on `ubuntu-latest`. GitHub updates these images, so the system linker and C library a build uses can change between releases.

cargo-dist chooses each runner, except where `[dist.github-custom-runners]` in `dist-workspace.toml` names one. When GitHub retires an image, check its label against [GitHub's list of hosted runners](https://docs.github.com/en/actions/reference/runners/github-hosted-runners), add the target to that table, and run `dist generate` and `dist plan`.

#### Apple silicon builds on an Intel runner

The `aarch64-apple-darwin` archives are cross-compiled on `macos-15-intel`, an Intel Mac, rather than built on an Apple silicon runner. Neither Apple silicon option worked:

- cargo-dist 0.32.0 asks for `macos-14`, which GitHub no longer offers. The v0.1.0 build was refused, as [Release history](release-history.md) records.
- `macos-15`, GitHub's Apple silicon runner, never started the v0.3.0 build. GitHub cancelled the job three times with the annotations "The job was not acquired by Runner of type hosted even after multiple attempts" and "Due to capacity constraints, jobs targeting macOS arm64 runners may experience longer queue times."

`macos-15-intel` is one of GitHub's standard runners, free for public repositories, and the `x86_64-apple-darwin` build in the same v0.3.0 run finished on it. GitHub lists it as an Intel macOS label in [GitHub-hosted runners](https://docs.github.com/en/actions/reference/runners/github-hosted-runners), and [actions/runner-images](https://github.com/actions/runner-images#available-images) lists it as the x64 image of macOS 15. `macos-26-intel` is also listed, but cargo-dist 0.32.0 does not know which platform it is; `macos-15-intel` is the label cargo-dist itself uses for `x86_64-apple-darwin`.

`dist-workspace.toml` names the runner and its platform as cargo-dist's [cross-compilation guide](https://github.com/axodotdev/cargo-dist/blob/v0.32.0/book/src/ci/customizing.md#cross-compilation) describes:

```toml
[dist.github-custom-runners.aarch64-apple-darwin]
runner = "macos-15-intel"
host = "x86_64-apple-darwin"
```

Because the host and the target differ, cargo-dist runs `rustup target add aarch64-apple-darwin` before the build ([`cargo-dist/src/build/cargo.rs`](https://github.com/axodotdev/cargo-dist/blob/v0.32.0/cargo-dist/src/build/cargo.rs)). The macOS SDK on the Intel image links arm64 programs, so no other tool is needed. `dist plan` shows the result:

```text
macos-15-intel  x86_64-apple-darwin  --artifacts=local --target=aarch64-apple-darwin
```

The `Apple silicon cross-build` workflow, `.github/workflows/apple-silicon.yml`, checks this on every pull request that changes a `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `dist-workspace.toml`, the build flags or `release.yml`. It plans the release for the tag `v<version>` of the workspace version, so the check gives the same answer before and after that tag exists, and fails when `dist plan` names a different runner or fails itself, printing dist's own error. It then runs the release build's `dist build` command for `aarch64-apple-darwin` on `macos-15-intel`, and fails unless `lipo -archs` reports `arm64` alone for every program in the six archives. It publishes nothing; it keeps the archives as a workflow artifact for three days. Checksums, attestations and the identical-build check are the same as for every other target.

## Identical builds

Two builds of one commit in different folders make the same programs. Before each release build, `release.yml` runs `.github/build-flags.sh`, which sets `RUSTFLAGS` to replace the checkout, Cargo and Rust toolchain folders with fixed names in the programs, and sets `SOURCE_DATE_EPOCH` to the commit's time.

`mise run dist:repro` checks this: it builds the `dist` profile twice in two folders with those flags and fails when any program's SHA-256 differs, naming the program. The `Identical builds` workflow, `.github/workflows/repro.yml`, runs it for `x86_64-unknown-linux-gnu` on `ubuntu-22.04`, the runner image the Linux x86-64 release build uses. It runs on every pull request that changes a `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `dist-workspace.toml` or the build flags, and in the release checks before any release build.

The `repro` job in a release run prints each Linux x86-64 program's SHA-256. After the release is published, extract the programs from its `x86_64-unknown-linux-gnu` archives and compare their SHA-256 with those lines, as [Release history](release-history.md) records for each release. A match shows the published programs are the ones two separate builds of the tagged commit made.
