## MODIFIED Requirements

### Requirement: A built-in publish is compared in its host form

The adapter's `describe` SHALL say `status_build: true`. With the built-in tools, when the artifact's files show exactly the build's digest with `index.html` inside any skeleton the built-in tool is known to have used, `status` and `publish` SHALL treat the artifact as showing the build's digest. Other files SHALL count as their own digest. The connector's comparison SHALL not change.

#### Scenario: The artifact shows the wrapped build

- **WHEN** a built-in publish stored the build's `index.html` inside the newest known skeleton and every other file unchanged, and `plan` asks for `status`
- **THEN** the adapter answers the build's digest, so `plan` lists no publish

#### Scenario: A copy stored in an older skeleton

- **WHEN** a built-in copy was published before the tool changed its skeleton, so its `index.html` is the build's page inside an older known skeleton, and `plan` asks for `status`
- **THEN** the adapter answers the build's digest, so `plan` lists no publish

#### Scenario: A page that only looks wrapped

- **WHEN** the artifact's `index.html` is a known skeleton around content other than the build's `index.html`, or a known skeleton around the build's page with text added
- **THEN** `status` answers a digest other than the build's, and a confirming read after a publish refuses it

#### Scenario: The wrapper changes

- **WHEN** a built-in publish stores `index.html` inside a skeleton the adapter does not know
- **THEN** the confirming read answers `ok:false`, says the page is neither the build nor its host form, names the file that lists the known skeletons, and no record is written

#### Scenario: A status request whose build does not match its digest

- **WHEN** a `status` request's `dir` holds files whose build digest is not the request's `digest`, is not a plain absolute path, or is a symbolic link, or only one of `dir` and `digest` is given
- **THEN** the adapter answers `ok:false` and asks for no call

### Requirement: A built-in listing that shows the build answers status

With a record and the build, and a build page that shows the configured title as a stored page would, `status` SHALL first ask only for `list_artifact_files`. When that built-in listing, for the record's address and owned by the user, lists exactly the build's paths with each size and 32-digit SHA-256 prefix equal to one known host form, `status` SHALL answer from it: the build's digest, the listed declaration, and the record's address and slug.

#### Scenario: A copy that shows its build

- **WHEN** a built-in copy with a record shows the build that `plan` compares it with
- **THEN** `status` asks for `list_artifact_files` alone, the page is never read, and `plan` lists no step

#### Scenario: A listed copy in an older skeleton

- **WHEN** a built-in copy with a record holds the build's page inside an older known skeleton
- **THEN** `status` answers from the listing alone, and `plan` lists no step
