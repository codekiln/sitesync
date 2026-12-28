## 1. Versions and programs

- [x] 1.1 Set the workspace version to `0.1.0`, drop the `version` keys from the path dependencies between crates, and give `sitesync-pages`, `sitesync-claude`, `sitesync-chatgpt` and `sitesync-live` a `--version` that prints it; verified by a test per program that runs it with `--version`

## 2. Release build

- [x] 2.1 Pin `release-plz` and `cargo-dist` in `mise.toml`; add `dist-workspace.toml` with the five targets, `installers = []`, `github-attestations = true`, `pr-run-mode = "skip"`, `github-action-commits`, `cache-builds = false` and `plan-jobs = ["./release-checks"]`, the `release-checks` workflow running `rustup toolchain install` and `mise run ci`, and `[profile.dist]` in `Cargo.toml`; verified by `deps:check` passing
- [x] 2.2 List the shipped programs with cargo-dist's per-package `binaries` setting for `sitesync` and `sitesync-live`; verified by `dist plan` listing only the five programs for each target and `dist build` for the local target producing archives that hold no test program
- [x] 2.3 Add the build setup step that sets `RUSTFLAGS` with `--remap-path-prefix` and `SOURCE_DATE_EPOCH`, generate `.github/workflows/release.yml` with `dist generate`, and add `mise run dist:check` to `mise run ci`; verified by `dist:check` failing after a hand edit of `release.yml`
- [x] 2.4 Record in `docs/releases.md` which actions and downloads the generated workflow uses and their pins

## 3. Identical builds

- [x] 3.1 Add the `repro` CI job on the runner image cargo-dist builds Linux on: build the `dist` profile for `x86_64-unknown-linux-gnu` in two folders with the release flags and compare every program's SHA-256, on pull requests that change a build input and in the release checks; verified by the job passing, and failing on a branch that drops the remap flag from one of the two builds
- [ ] 3.2 On a release tag, compare the `repro` programs with the programs in the published Linux x86-64 archive; verified on the first release

## 4. Release tasks

- [x] 4.1 Add `release-plz.toml` with clilint's commit parsers, `git_only`, `publish = false`, `features_always_increment_minor = true`, one `version_group`, the workspace tag name `v{{ version }}`, tags and the changelog on `sitesync` only and `changelog_include` for the other crates; verified by a mise task that runs release-plz against temporary repositories over two release cycles, for a `feat`, a `fix`, a breaking and a `docs` commit, and a `feat` that touches only an adapter crate, as clilint's release impact test does
- [x] 4.2 Add `mise run release:prepare`, running `release-plz release-pr` with `GIT_TOKEN` from `gh auth token`, and `mise run release:tag`, which fetches tags, refuses a local `main` that differs from `origin/main` or a working tree with changes, pushes an annotated `v<version>` tag with `git push` when it is missing, waits for the release workflow and checks the release holds every archive, checksum and attestation; verified by running `release:tag` one commit behind `origin/main` and seeing it refuse
- [x] 4.3 Write `docs/releases.md`: cutting a release, downloading and checking an archive with `sha256sum` and `gh attestation verify`, and pinning with mise's `github:` backend; link it from the README's install section

## 5. First release

- [ ] 5.1 Run `mise run ci`, then merge, run `release:prepare`, merge the release pull request and run `release:tag`; verified by the `v0.1.0` release holding an archive, checksum and attestation for each target, `gh attestation verify` passing for the Linux archive, and the downloaded `sitesync --version` printing `0.1.0`; then remove the README's sentence saying `v0.1.0` is not published yet
  - Note: the `v0.1.0` tag exists but its release was never published, because its Apple silicon and Windows builds failed; `v0.1.1` is the first published release. The README clause is done: the README and `docs/releases.md` now point at `v0.1.1` and no longer say a release is unpublished.
