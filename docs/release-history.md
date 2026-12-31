# Release history

This page records each sitesync release: the commit its tag names, the release workflow run that built it, and the checks that showed the published archives are complete, unchanged and built from this repository. [Releases](releases.md) explains how a release is cut and how to check an archive yourself.

| Tag | Commit | Release workflow run | Published |
| --- | --- | --- | --- |
| `v0.5.0` | [`25ac457`](https://github.com/codekiln/sitesync/commit/25ac4570bda42ecd6c2f9e7514cb339f8942951e) | [53046442275](https://github.com/codekiln/sitesync/actions/runs/53046442275) | Yes, 29 archives |
| `v0.4.0` | [`c2ca4b5`](https://github.com/codekiln/sitesync/commit/c2ca4b570263e7088d382f39db0e7a9ea870e6e8) | [53021090699](https://github.com/codekiln/sitesync/actions/runs/53021090699) | Yes, 29 archives |
| `v0.3.1` | [`d52a366`](https://github.com/codekiln/sitesync/commit/d52a36692cd75ba6259dddb9e0ee346ac75cc361) | [52469398340](https://github.com/codekiln/sitesync/actions/runs/52469398340) | Yes, 29 archives |
| `v0.3.0` | [`ce74181`](https://github.com/codekiln/sitesync/commit/ce7418157ccafad3518c37ce4337e85251b1121a) | [52384427509](https://github.com/codekiln/sitesync/actions/runs/52384427509), 3 attempts | No: the Apple silicon build never started |
| `v0.2.0` | [`c6a72b4`](https://github.com/codekiln/sitesync/commit/c6a72b4789c990c78373985670c90f14b26ddb65) | [52319358923](https://github.com/codekiln/sitesync/actions/runs/52319358923), attempt 2 | Yes, 29 archives |
| `v0.1.1` | [`2735eee`](https://github.com/codekiln/sitesync/commit/2735eee788b3452544ae56e817823dbde85b1fac) | [52297916912](https://github.com/codekiln/sitesync/actions/runs/52297916912) | Yes, 29 archives |
| `v0.1.0` | [`5dc8c1b`](https://github.com/codekiln/sitesync/commit/5dc8c1b995b74bf8610c64c23c6660bf89771d80) | [52278528462](https://github.com/codekiln/sitesync/actions/runs/52278528462) | No: two build jobs failed |

## How each release was checked

Each check below can be repeated by anyone with the GitHub CLI, using only public data. Checks marked "reported by the maintainer" were made by the maintainer at release time and not repeated for this record.

1. **Every planned archive is present.** The release holds 29 archives: six programs for each of five targets, less `sitesync-live` for Windows. Each archive has a `.sha256` file, and the release also holds `sha256.sum`, `source.tar.gz` and `dist-manifest.json`.
2. **Checksums match.** `shasum -a 256 --check sha256.sum` passes for all 29 archives and `source.tar.gz`, and each archive matches its own `.sha256` file.
3. **Attestations verify.** `gh attestation verify <archive> --repo codekiln/sitesync` passes for all 29 archives. Each attestation names `.github/workflows/release.yml` at the release tag and the tagged commit.
4. **The Linux programs match the identical-build check.** Before any release build, the release workflow's `repro` job builds the Linux x86-64 programs twice in two folders and prints each program's SHA-256 (see [Identical builds](releases.md#identical-builds)). The six programs extracted from the published `x86_64-unknown-linux-gnu` archives have the same SHA-256 as the `repro` job printed, so the release build and two separate builds of the same commit made the same programs.
5. **The program reports the release version.** `sitesync --version` from the `aarch64-apple-darwin` archive prints the tag's version.

### v0.5.0

All five checks passed on 2026-12-31. The maintainer made them at release time, and they were repeated from public data when this record was written.

- The tag names the merge of [#266 prepare v0.5.0](https://github.com/codekiln/sitesync/pull/266).
- The release run passed on its first attempt and published the release at 2026-12-31T22:18:28Z with 62 files, the same set as `v0.4.0`.
- The Apple silicon archives were cross-compiled on `macos-15-intel`, as for `v0.4.0`.
- `sitesync --version` from the `aarch64-apple-darwin` archive, run on an Apple silicon Mac, prints `sitesync 0.5.0`. The same program's `sitesync stamp`, the command `v0.5.0` adds a changelog page to, wrote all three stamp files described in [Stamp each build with its version](static-sites.md#stamp-each-build-with-its-version).

| Program | SHA-256 of the Linux x86-64 program |
| --- | --- |
| `sitesync` | `a82f6e487743b4c8101cbfa277c98ddf8707c55bebe23d3bbe8dfe2b01cb8847` |
| `sitesync-pages` | `b29d83bcccc9d509665b139ef880441ab1720219dbce0f8abc95e6543196ef5c` |
| `sitesync-claude` | `d20d2189f8750660411e945809aee404d413d5a73c97bef653032d5c7d97c0b4` |
| `sitesync-chatgpt` | `da178650834f5ce505d9c0345140cc31cc7f69772a03683501a8965ef28870f4` |
| `sitesync-s3` | `c8df02f771874d0f584dd1b9dc086c842cac5483577cd2db22dcc0654d05ecae` |
| `sitesync-live` | `1afefc9afe1c9d773a8a33e6817a44f42190e43f6805fb2559c483021fee8f4c` |

### v0.4.0

All five checks passed on 2026-12-31. The maintainer made them at release time, and they were repeated from public data when this record was written.

- The release run passed on its first attempt and published the release at 2026-12-31T19:06:06Z with 62 files: the 29 archives, their 29 `.sha256` files, `sha256.sum`, `source.tar.gz`, its `.sha256` file and `dist-manifest.json`.
- The Apple silicon archives were cross-compiled on `macos-15-intel`, as [Apple silicon builds on an Intel runner](releases.md#apple-silicon-builds-on-an-intel-runner) describes.
- `sitesync --version` prints `sitesync 0.4.0`.

| Program | SHA-256 of the Linux x86-64 program |
| --- | --- |
| `sitesync` | `c90dc02b290de805841adc0a2f727fbe3a7b1fed1861f4e802314297fbb3e2de` |
| `sitesync-pages` | `fe294cf1e2536c77c1d60ba74fcd3955e2b9dd22b8723df5be539fd89e1cb651` |
| `sitesync-claude` | `21c40cbbb253ec7adfdb38eca062cc1820d01b8a5922973714e4ca16bf7edcfd` |
| `sitesync-chatgpt` | `ce4d814185ee70d7c4768e2fb3dc3c5e5e9f7537a0fed62d643a34bcc8590515` |
| `sitesync-s3` | `2c73de42e5879c7cb6033e35069caf7fba547bf7e38f32c54644a962ab412076` |
| `sitesync-live` | `8cb27a08dea4d852f56ca762133a7c320d66d9166d64574a6915c76f47e3b9bb` |

### v0.3.1

All five checks passed on 2026-12-31, repeated from public data when this record was written.

- The release run passed on its first attempt and published the release at 2026-12-29T07:12:25Z with 62 files, the same set as `v0.4.0`.
- `v0.3.1` ships the fix for `v0.3.0`, below. It is the first release whose Apple silicon archives were cross-compiled on `macos-15-intel`.
- `sitesync --version` prints `sitesync 0.3.1`.

| Program | SHA-256 of the Linux x86-64 program |
| --- | --- |
| `sitesync` | `9153040814448d68c501bea3fac3d553c9f2dadcf97c8c3b53e59cf58ffc6a26` |
| `sitesync-pages` | `92e58533d3126750514de5703074d1118da848eb94ac9c172e31a1fb8db9f61e` |
| `sitesync-claude` | `317fc325a4646c6a830a5695c9ef220f69b80517eb66205b04bf05fb51993cde` |
| `sitesync-chatgpt` | `f32f60f78088f7386a37039475351343e87c1005608d480591ac2294877a8095` |
| `sitesync-s3` | `6b866f3a1b9528979fb8919b5a335de43226e5e04daf40931c9d446ac86956b1` |
| `sitesync-live` | `04334ab6c33f67c61af74192957e63baabb604a02bd6ddfb5a789f8441876fc7` |

### v0.3.0

The tag exists, but no GitHub release was published for it. The tag names the merge of [#223 prepare v0.3.0](https://github.com/codekiln/sitesync/pull/223).

The release run had three attempts. In each one, the release checks, the identical-build check and four of the five build jobs passed, and the `aarch64-apple-darwin` build job was cancelled before a runner took it. GitHub's annotations on that job were the same each time: "The job was not acquired by Runner of type hosted even after multiple attempts" and "Due to capacity constraints, jobs targeting macOS arm64 runners may experience longer queue times." With one build missing, the `host` job that publishes the release never ran.

[#234 cross-build Apple silicon archives on macos-15-intel](https://github.com/codekiln/sitesync/pull/234) moved that build to the Intel macOS runner the `x86_64-apple-darwin` build already used, and [#241 plan the Apple silicon check for the workspace version tag](https://github.com/codekiln/sitesync/pull/241) fixed the pull request check it added. The fix shipped as `v0.3.1`, through [#238 prepare v0.3.1](https://github.com/codekiln/sitesync/pull/238).

### v0.2.0

All five checks passed on 2026-12-28.

- Attempt 1 of the release run built every archive, but its `host` job failed in the step that downloads the build artifacts: `Unable to download artifact(s): No artifacts found for ID: 18060499275`. No release was published. The maintainer reran the failed jobs on the same tag, and attempt 2 passed and published the release. The cause of the attempt 1 failure is not known; if it happens again, it needs a closer look.
- The Linux x86-64 SHA-256 values below match in both attempts' `repro` jobs and in the published archives.
- `sitesync --version` prints `sitesync 0.2.0`.

| Program | SHA-256 of the Linux x86-64 program |
| --- | --- |
| `sitesync` | `175e687d897885536e9d2b1cd30e548672da6555a25f4cff8d27b9c424def7bf` |
| `sitesync-pages` | `d69396d07b1c9562b7964cb32015c92b48951e4d92cc1f1538e8e52b953bef37` |
| `sitesync-claude` | `d6f3de335f2bc0c0a4ab39ab5ece93b75a1ccdb307d326acf45055ac03a1b795` |
| `sitesync-chatgpt` | `2af83965e307085cf9d624fbb4b7ad8fa03d99e257ef384b8d74c1cf203eb86c` |
| `sitesync-s3` | `a0e45ec72d553d5590a6e9b156b2f46dffc98cdf5fb8a6683d7c1926e00342ae` |
| `sitesync-live` | `e0d6ad0dd958c5d656622140ebf9c4ceda96a6f989aa673753e42692dba6d7fb` |

### v0.1.1

All five checks passed on 2026-12-28. `v0.1.1` is the first published release. `sitesync --version` prints `sitesync 0.1.1`.

| Program | SHA-256 of the Linux x86-64 program |
| --- | --- |
| `sitesync` | `b001d3269fae425e46ee5cbec4b6f32e20ba1f2df7666077cf7094f414fbcb42` |
| `sitesync-pages` | `cbf23cdbbb924796088af1c76abbacd7fb91608eb3f0ecd4aa13a0f6aaa2fa62` |
| `sitesync-claude` | `31e81b57ff2fc0f0ce5bef8e6b663125f5e87b22035e8c1e520a44d26b88bd1c` |
| `sitesync-chatgpt` | `a3d9ada682ab11f761e76ccc1b4fbb4fb00ed62c2c0db3168c2e12128aa5f374` |
| `sitesync-s3` | `f49d2576bf2458b5f983ccce51f3b4df1bde68d54b12a232f3b4fdea541e6403` |
| `sitesync-live` | `8d7c5c399cbe6faabc2c0e6e0daecb32ef655d7d6445ec602f3b2cda736cdcec` |

### v0.1.0

The tag exists, but no GitHub release was published for it. In the release run, the release checks and both Linux builds passed, and three build jobs did not:

- **Windows** failed to compile `sitesync-live`, which uses Unix file permission calls (`std::os::unix`) to keep its records private.
- **macOS on Apple silicon** never started: cargo-dist 0.32.0 asked for the `macos-14` runner, which GitHub no longer offers.
- **macOS on Intel** was cancelled before a runner took it.

[#201 Restore the Apple silicon and Windows builds](https://github.com/codekiln/sitesync/pull/201) fixed both: `dist-workspace.toml` names `macos-15` for Apple silicon, and `sitesync-live` ships for macOS and Linux only, with `precise-builds = true` so the Windows build never compiles it. As [Cut a release](releases.md#cut-a-release) says, a failed release keeps its tag, so the fix shipped as `v0.1.1`.

The maintainer reported that the six Linux x86-64 programs in run 52278528462's build artifact matched that run's `repro` digests. That artifact was never published.

The `v0.1.0` section of `CHANGELOG.md` misses 42 commits that changed crates other than `sitesync`. With no earlier tag, release-plz ignores `changelog_include`; [The first release](releases.md#the-first-release) explains this. [#205 Release pull request title passes check-pr-title](https://github.com/codekiln/sitesync/pull/205) added a case with no tag to `mise run release:impact-test`, so a change in this behaviour shows up there. Later sections of the changelog list every crate's commits.
