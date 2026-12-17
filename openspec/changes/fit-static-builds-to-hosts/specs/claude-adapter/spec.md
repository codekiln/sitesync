## ADDED Requirements

### Requirement: Describe reports the artifact host's limits

The Claude adapter's `describe` SHALL say `"paths":"exact"` and SHALL report in `limits` the most files one artifact version holds (511), the most bytes in one file (23,000,000), the most bytes in one copy (256,000,000), and in `types` the file extensions the artifact host serves. The adapter's own publish checks SHALL use the same values.

#### Scenario: The describe answer

- **WHEN** the core asks the Claude adapter for `describe`
- **THEN** the answer says `"paths":"exact"`, `limits.files` 511, `limits.file_bytes` 23000000, `limits.bytes` 256000000, and `limits.types` holding `html`, `css`, `js`, `json`, `png`, `svg`, `webp` and `woff2` but not `vtt`

#### Scenario: A build the core let through that the adapter would refuse

- **WHEN** a `publish` request's staged build holds 512 files
- **THEN** the adapter answers `ok:false` with no call, naming the 511-file limit

### Requirement: A large built-in publish takes several calls

A built-in publish SHALL send at most 255 files and 64,000,000 bytes in one `publish_artifact` call, and SHALL use the fewest calls that fit. Each call after the first SHALL go to the address the first call's result names, with `index.html` again as `file_path` and the next files under `files`. The adapter SHALL ask for a later call only after the earlier one succeeded, and after any failed call SHALL ask for no further publish and answer from the confirming read.

#### Scenario: A build of 400 files

- **WHEN** a built-in publish stages 400 files
- **THEN** the adapter asks for two `publish_artifact` calls to the same address, the first sending `index.html` and 254 other files, the second `index.html` and the remaining 145, and answers `ok:true` only when the confirming read shows the whole build's digest

#### Scenario: The second call of a publish fails

- **WHEN** the first of two `publish_artifact` calls succeeds and the second fails
- **THEN** the adapter makes no further call, the confirming read shows a digest other than the build's, and the adapter answers `ok:false` so no record is written

## MODIFIED Requirements

### Requirement: A built-in publish is one write and a confirming read

With the built-in tools, `publish` SHALL ask for one or more `publish_artifact` calls, the first with the staged `index.html` as `file_path`, the whole declaration, other staged files under `files`, and `null` for each file the artifact holds and the build does not. It SHALL then read the artifact again and answer `ok:true` only when the version changed, the files show the request's `digest`, and the declaration is the one it asked for.

#### Scenario: A publish the host refused

- **WHEN** the `Artifact` `publish` is refused, and the confirming read shows the version from before
- **THEN** the adapter answers `ok:false` and no record is written

#### Scenario: A file the build no longer holds

- **WHEN** the artifact holds `old.js` and the build does not
- **THEN** the first publish's `files` sets `old.js` to `null`
