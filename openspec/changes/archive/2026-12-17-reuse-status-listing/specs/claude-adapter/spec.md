# Spec Delta

## MODIFIED Requirements

### Requirement: Every other read is the full read

`status` SHALL make the full read whenever the listing does not show the build, including a connector result and a file listed without a SHA-256, and SHALL fail when the listing cannot be parsed. After a listing-only request, the full read SHALL reuse that listing, ask for the rest in one round, and fail unless each version it reads equals the listing's. `publish`, the read that confirms a publish, `pull` and `restore` SHALL make the full read.

#### Scenario: A changed build

- **WHEN** the build differs from the files the listing shows
- **THEN** `status` reads the page and the files in one round after the listing, without asking for the listing again, and `plan` lists a publish

#### Scenario: A changed connector build

- **WHEN** a connector copy with a record and the build answers the listing-only request with a listing that differs from the build
- **THEN** `status` asks for the artifact and its declaration in one round, without asking for the listing again, and `plan` lists a publish

#### Scenario: A publish between the listing and the page read

- **WHEN** the page read after a reused listing shows another version than the listing
- **THEN** `status` answers `ok:false` saying the artifact changed while it was read

#### Scenario: A listing that hides a SHA-256

- **WHEN** the listing shows a file without its SHA-256
- **THEN** the listing does not pass for the build, and the full read decides

#### Scenario: A record whose slug names another artifact

- **WHEN** a record pairs the copy's address with the slug of another artifact the user owns
- **THEN** `status` may report the copy as current, and a `pull` refuses the copy after its page read names the real slug
