# Tasks

## 1. The core sends the build in status

- [x] 1.1 Read `status_build` in a `describe` answer, `true` or `false`, missing as `false`; verify with protocol tests for a malformed value and a missing key
- [x] 1.2 Send `dir` (canonicalized in `plan`) and `digest` in every `status` request of `plan` and `apply` to an adapter that says `status_build: true`, and to no other, and refuse a resumed `plan` whose saved digest is not the build's; verify with CLI tests that read the fake adapter's requests
- [x] 1.3 Add a request reader in `sitesync-agent-step` that allows `dir` and `digest` in `status` for an adapter that asks, and keep the default reader strict; verify with tests named for each
- [x] 1.4 Document `status_build` in `docs/adapters.md` under Requests and answers

## 2. The Claude adapter compares the host form

- [x] 2.1 Add the wrapper constant with a comment naming issue #83, and a function that computes a build's digest and its host form's digest; verify with a test whose host form matches the join bytes in the issue
- [x] 2.2 Say `status_build: true`; read `dir` and `digest` in `status`, reading each file once, refusing one without the other, a relative path, a path with `..`, a symbolic link and a folder whose digest differs; a build without `index.html` has no host form; verify with a test named for each
- [x] 2.3 Map the host form's digest to the build's in built-in `status`, in the check before a built-in publish and in the confirming read; leave the connector alone; use one helper that maps before the capability check; verify with end-to-end tests for a wrapped build, a wrapped build with a stale declaration, a page that only looks wrapped, a changed wrapper, and a connector read
- [x] 2.4 Document the comparison in `docs/adapters.md` under How the adapter knows what the artifact holds

## 3. Integration

- [x] 3.1 Run `mise run ci` and verify it passes
