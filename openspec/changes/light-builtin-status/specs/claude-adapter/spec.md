# Spec Delta

## ADDED Requirements

### Requirement: A built-in listing that shows the build answers status

With a record and the build, and a build page that shows the configured title as a stored page would, `status` SHALL first ask only for `list_artifact_files`. When the result is a built-in listing for the record's address, owned by the user, that lists exactly the build's paths with each file's size and 32-digit SHA-256 prefix equal to the build's host form, `status` SHALL answer from it: the host form's digest mapped to the build's, the listed declaration, and the record's address and slug.

#### Scenario: A copy that shows its build

- **WHEN** a built-in copy with a record shows the build that `plan` compares it with
- **THEN** `status` asks for `list_artifact_files` alone, the page is never read, and `plan` lists no step

### Requirement: Every other read is the full read

`status` SHALL make the full read whenever the listing does not show the build, including a connector result and a file listed without a SHA-256, and SHALL fail when the listing cannot be parsed. `publish`, the read that confirms a publish, `pull` and `restore` SHALL make the full read.

#### Scenario: A changed build

- **WHEN** the build differs from the files the listing shows
- **THEN** `status` reads the page and the files, as before, and `plan` lists a publish

#### Scenario: A listing that hides a SHA-256

- **WHEN** the listing shows a file without its SHA-256
- **THEN** the listing does not pass for the build, and the full read decides

#### Scenario: A record whose slug names another artifact

- **WHEN** a record pairs the copy's address with the slug of another artifact the user owns
- **THEN** `status` may report the copy as current, and a `pull` refuses the copy after its page read names the real slug
