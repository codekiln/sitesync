# Spec Delta

## ADDED Requirements

### Requirement: A built-in publish is compared in its host form

The adapter's `describe` SHALL say `status_build: true`. With the built-in tools, when the artifact's files show exactly the digest of the request's build with `index.html` replaced by the built-in tool's fixed wrapper around it, `status` and `publish` SHALL treat the artifact as showing the build's digest. Any other files SHALL count as their own digest. The connector's comparison SHALL not change.

#### Scenario: The artifact shows the wrapped build

- **WHEN** a built-in publish stored the build's `index.html` inside the wrapper and every other file unchanged, and `plan` asks for `status`
- **THEN** the adapter answers the build's digest, so `plan` lists no publish

#### Scenario: A page that only looks wrapped

- **WHEN** the artifact's `index.html` is the wrapper around content other than the build's `index.html`, or the wrapper around the build's page with text added
- **THEN** `status` answers a digest other than the build's, and a confirming read after a publish refuses it

#### Scenario: The wrapper changes

- **WHEN** a built-in publish stores `index.html` with a wrapper other than the adapter's constant
- **THEN** the confirming read answers `ok:false`, says the page is neither the build nor its host form, and no record is written

#### Scenario: A status request whose build does not match its digest

- **WHEN** a `status` request's `dir` holds files whose build digest is not the request's `digest`, is not a plain absolute path, or is a symbolic link, or only one of `dir` and `digest` is given
- **THEN** the adapter answers `ok:false` and asks for no call
