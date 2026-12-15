## ADDED Requirements

### Requirement: The page's title is the artifact's title

Before it asks for any call, `publish` SHALL read the `<title>` element of the staged build's `index.html` and SHALL answer `ok:false`, naming both titles, when that title differs from the configured title.

#### Scenario: A page titled differently

- **WHEN** the configured title is `Reading list` and the build's `index.html` has `<title>Reading list - demo</title>`
- **THEN** the adapter answers `ok:false`, names both titles, and asks for no call

#### Scenario: A page titled as configured

- **WHEN** the build's title is `Tea &amp; toast` and the configured title is `Tea & toast`
- **THEN** the publish goes on as before

### Requirement: The page's title is read strictly

The adapter SHALL read the title from at most the first 64 KiB of `index.html` and decode its character references. It SHALL answer `ok:false` when that prefix has no complete title element, or when the title holds `<`, a named reference other than `amp`, `lt`, `gt`, `quot` and `apos`, or a control or bidirectional formatting character, starts or ends with white space, or is over 200 characters.

#### Scenario: A page with no title

- **WHEN** the build's `index.html` has no `<title>` element
- **THEN** the adapter answers `ok:false` and asks for no call

#### Scenario: A title with a control character

- **WHEN** the build's title holds `&#27;`
- **THEN** the adapter answers `ok:false` and asks for no call
