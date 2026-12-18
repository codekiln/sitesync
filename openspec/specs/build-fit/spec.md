# build-fit Specification

## Purpose

`sitesync plan` and `sitesync check --adapters` refuse a copy whose build its host cannot serve, using the file limits, file types and path rule the copy's adapter reports in `describe`, before any write.

## Requirements

### Requirement: A copy's build fits what its adapter reports

Before any `status` request, `plan` SHALL check each copy's build against its adapter's reported limits, and SHALL refuse the plan, write no work order and exit 2 when the build holds more files than `limits.files`, a file larger than `limits.file_bytes`, more bytes in all than `limits.bytes`, or a file whose extension is not in `limits.types`. A limit the adapter does not report SHALL not be checked.

#### Scenario: Too many files for one copy

- **WHEN** a Claude copy's build holds 600 files and its adapter reports `limits.files` of 511
- **THEN** `plan` exits 2 before any `status` request, writes no work order, and says the copy holds 600 files where its host takes 511

#### Scenario: A file type the host does not serve

- **WHEN** a build holds `media/talk.vtt` and its adapter's `limits.types` has no `vtt`
- **THEN** `plan` exits 2 and names `media/talk.vtt` and its type

#### Scenario: A file larger than the host takes

- **WHEN** a build holds a 30 MB `video.mp4` and its adapter reports `limits.file_bytes` of 23 MB
- **THEN** `plan` exits 2 and names `video.mp4` with its size and the limit

#### Scenario: An adapter that reports no limits

- **WHEN** an adapter's `describe` answer has no `limits` key
- **THEN** `plan` checks no file count, size or type for its copy

### Requirement: A refusal names what breaks the limit

A build-fit refusal SHALL name the copy, the limit, and up to 20 of the files or links that break it, with a count of the rest.

#### Scenario: Many files break one limit

- **WHEN** 300 files of a build have a type the host does not serve
- **THEN** the refusal names 20 of them and says 280 more break the same limit

### Requirement: Check reports the same problems

`check --adapters FILE` SHALL make every build-fit check `plan` makes, print each problem and exit 1 when there is one, and SHALL ask the adapters for nothing but `describe`.

#### Scenario: Checking a site before planning

- **WHEN** `check --adapters FILE` runs on a site whose Claude copy holds a `.vtt` file
- **THEN** it prints the problem, asks no adapter for `status`, and exits 1

### Requirement: On an exact-path host every internal link names a file

When a copy's adapter reports `"paths":"exact"`, `plan` and `check --adapters` SHALL read every `.html` file of the copy's build and report each `href` or `src` address that, without its query and fragment and resolved against the file's folder, names neither a file in the build nor, when it ends in `/`, a folder holding `index.html`. `plan` SHALL then write no work order and exit 2, and `check` exit 1. With `"paths":"pretty"` or no `paths`, no link SHALL be checked.

#### Scenario: A link without its extension

- **WHEN** `notes/a.html` links to `b` and the build holds `notes/b.html` but no file `notes/b`
- **THEN** `plan` exits 2 and names the link `b` in `notes/a.html`

#### Scenario: A link to a folder without its slash

- **WHEN** `index.html` links to `notes` and the build holds `notes/index.html`
- **THEN** `plan` exits 2 and names the link, because the host answers `notes` with a redirect that breaks the page's own relative links

#### Scenario: A link that names its file

- **WHEN** every page links to other pages as `b.html` or `notes/` and to assets by their file names
- **THEN** the link check passes

#### Scenario: The same build on a pretty-path host

- **WHEN** the build with the link `b` is a copy whose adapter reports `"paths":"pretty"`
- **THEN** the link check is not made for that copy

### Requirement: Which addresses the link check reads

The link check SHALL skip an address with a scheme, one starting with `//`, and one holding only a fragment. It SHALL count a root-relative address as broken, since the host serves a copy below a prefix it chooses, and an address that resolves above the build's root as broken.

#### Scenario: Links to other sites and to anchors

- **WHEN** a page links to `https://example.com/x`, `mailto:someone@example.com`, `//example.com/x` and `#top`
- **THEN** none of them is checked

#### Scenario: A root-relative link

- **WHEN** a page links to `/notes/b.html`
- **THEN** `plan` exits 2 and names the link, because the copy is served below a prefix

#### Scenario: A link that climbs out of the build

- **WHEN** `index.html` links to `../../etc/passwd`
- **THEN** the link counts as broken and nothing outside the build is read

### Requirement: The link check reads hostile HTML within bounds

The link check SHALL read only `href` and `src` attributes, quoted or unquoted, SHALL treat their values as text and never follow or fetch them, SHALL decode only `&amp;`, `&quot;`, `&#39;` and numeric character references, and SHALL stop with an error, not a pass, when an attribute value is longer than 8,192 bytes.

#### Scenario: An attribute too long to read

- **WHEN** a page holds an `href` value of 100,000 bytes
- **THEN** the check stops with an error that names the file, and `plan` writes no work order
