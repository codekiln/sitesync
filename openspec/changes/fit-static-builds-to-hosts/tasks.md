# Tasks

## 1. Describe reports what a host can serve

- [x] 1.1 In `crates/sitesync-sdk/src/protocol.rs`, read `limits.files`, `limits.file_bytes`, `limits.types` and `paths` from a `describe` answer, refusing malformed values; keep a missing `paths` as pretty
- [x] 1.2 Add tests named for each refusal: a non-positive count, a type with a dot or capital, a repeated type, more than 200 types, an unknown `paths` value, an unknown `limits` key

## 2. Build-fit checks in plan and check

- [x] 2.1 Add an SDK module that checks a copy's build folder against an adapter's limits: file count, largest file, total bytes and file types, naming up to 20 offending files and counting the rest
- [x] 2.2 Add the exact-path link check: read each `.html` file, take `href` and `src` values with a bounded scanner, skip addresses with a scheme, `//` or only a fragment, resolve the rest against the file's folder, and report root-relative, climbing and unmatched addresses
- [x] 2.3 Run both checks in `plan` before the first `status` request, and in `check --adapters` after `describe`, with no work order on a problem: `plan` exits 2, as for an unserved feature, and `check` exits 1
- [x] 2.4 Add tests named for the attacks and failures: a link that climbs out of the build, an attribute over 8,192 bytes, a root-relative link, a link without its extension, a folder link without its slash, an unserved type, and a build within every limit that passes

## 3. Claude adapter

- [ ] 3.1 In `crates/sitesync-claude`, replace the connector's `MAX_FILES` and `MAX_FILE_BYTES` with the built-in tool's limits (511 files and 256 MB a version, 23 MB a file, 255 files and 64 MB a publish) and the served types, with a comment naming where each value comes from and the date it was read
- [ ] 3.2 Report them, and `"paths":"exact"`, in `describe`
- [ ] 3.3 Split a built-in publish of more than 255 files or 64 MB into several `publish_artifact` calls to the address the first names, asking for each only after the one before it succeeded, and keep the confirming read as the only judge of the result
- [ ] 3.4 Add tests: the 400-file publish asks for two calls, a failed second call writes no record, a 512-file build is refused with no call

## 4. Documentation

- [ ] 4.1 Write `docs/static-sites.md`: one build per copy, what a post-build step for an exact-path host must do (rewrite links to name files, correct links made in the browser, leave out preview images, drop types the host does not serve), splitting a large site into one Claude site per section with links out to the Pages copy, and the three hosts' limits with their sources
- [ ] 4.2 Describe the new `describe` keys in `docs/adapters.md`, and the build-fit step in `docs/architecture.md`
- [ ] 4.3 Run `rumdl check` on the changed Markdown and `mise run ci`
