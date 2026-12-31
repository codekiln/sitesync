# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.5.0](https://github.com/codekiln/sitesync/compare/v0.4.0...v0.5.0) - 2026-12-31

### Added

- *(stamp)* link a changelog page from every stamped copy (#264)

### Fixed

- *(site)* fit every demo's Claude and ChatGPT builds to their hosts (#262)

## [0.4.0](https://github.com/codekiln/sitesync/compare/v0.3.1...v0.4.0) - 2026-12-31

### Added

- *(manifest)* declare a site's secrets with an answer for each copy (#254)
- *(offline-sync)* send a photo written offline before the row that names it (#242)

## [0.3.1](https://github.com/codekiln/sitesync/compare/v0.2.0...v0.3.1) - 2026-12-29

### Added

- Reconcile deployments that keep their rows in a separate data repository. [#216 Deploy sites with a data repository](https://github.com/codekiln/sitesync/pull/216)

### Fixed

- Ignore reserved underscore-prefixed metadata when pulling Claude artifact rows. [#221 Host rows with offline-sync versions](https://github.com/codekiln/sitesync/pull/221)
- Build Apple silicon archives on an Intel macOS runner after GitHub ran out of native runner capacity. The v0.3.0 tag never produced a release. [#234 Cross-build Apple silicon archives](https://github.com/codekiln/sitesync/pull/234)

## [0.3.0](https://github.com/codekiln/sitesync/compare/v0.2.0...v0.3.0) - 2026-12-28

### Added

- *(reconcile)* deploy a site whose rows live in a data repository (#216)

## [0.2.0](https://github.com/codekiln/sitesync/compare/v0.1.1...v0.2.0) - 2026-12-28

### Added

- *(stamp)* stamp each build with its source commit (#203) (#211)
- *(reconcile)* deploy the default branch's head to every copy after a merge (#209)
- *(claude)* read uploads as artifact assets in pull (#202)

### Fixed

- *(stamp)* find the issue line above a squash merge's trailers (#212)

## [0.1.1](https://github.com/codekiln/sitesync/compare/v0.1.0...v0.1.1) - 2026-12-28

### Fixed

- *(release)* build Apple silicon on macos-15 and leave sitesync-live out of Windows (#201)

## [0.1.0](https://github.com/codekiln/sitesync/releases/tag/v0.1.0) - 2026-12-28

### Added

- *(backup)* verify a portable backup and restore it to empty targets (#196)
- *(sdk)* give builds only explicitly published collections (#197)
- *(pull)* run repeatable data pulls on a schedule (#195)
- preserve removals and validate forward schema migrations (#192)
- *(sdk)* read and write rows in a separate data checkout (#194)
- *(media)* verify uploads in a media store (#193)
- *(cli)* name the adapters file on the exit-4 line (#162)
- *(cli)* print the adapters file in order show (#161)
- set version 0.1.0 and print it from every program with --version (#141)
- *(sdk)* refuse a build its host cannot serve before plan asks for status (#135)
- *(restore)* run restore steps in apply and check them by reading the host (#114)
- *(restore)* plan --restore COPY reads each collection and plans restore steps (#112)
- *(adapters)* accept tools.restore and allow each write list in one operation (#108)
- *(pull)* refuse a rows file for a collection with an image field (#106)
- *(pull)* resolve image values and write their files (#105)
- *(protocol)* accept file and skipped lines in a pull answer (#104)
- *(protocol)* send images and have in pull requests (#103)
- *(protocol)* read files and restore in describe and refuse image writes without files (#102)
- *(files)* check every file in data/files against the upload rules (#100)
- *(merge)* keep only plain author ids and report others in check (#93)
- *(check)* report image values that break the file-name form or name no file (#92)
- *(claude)* carry a reader's author name on pulled rows (#67)
- *(live)* deploy the demos and run the live test in your own accounts (#56)
- host abilities in the manifest: AI chat, presence, voice, uploads, connectors (#55)
- Claude artifact adapter that works through the agent step (#43)
- GitHub Pages adapter, and publish the demo site with sitesync apply (#42)
- adapter protocol, plan, apply and pull through an adapter (#39)
- add the manifest, sitesync check and sitesync pull from a rows file (#25)

### Fixed

- *(sdk)* keep each work order's hash outside the repository (#171)
- *(sdk)* refuse to resume an order written with another adapters file (#160)
- *(claude)* compare a built-in publish with the build's host form (#84)
- *(merge)* check a text's max and pattern after the email mask (#66)
- *(sdk)* check a feature build's manifest in the build plan digests (#60)
