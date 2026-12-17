# Tasks

## 1. Reuse the listing

- [x] 1.1 Return the raw listing and its tool set when the listing-only `status` does not show the build
- [x] 1.2 Make the full read from that listing: the page with `read_artifact_files` for the built-in tools, or `read_artifact` with `read_artifact_declaration` for the connector, in one round
- [x] 1.3 Tests: a changed built-in build and a changed connector build each take two rounds and ask for the listing once; a listing whose version differs from the page read after it is refused

## 2. Documentation

- [x] 2.1 Say in `docs/adapters.md` that the full read after a listing reuses it
