# Tasks

## 1. Status from the listing

- [x] 1.1 Keep each host-form file's path, size and SHA-256, and the stored page's title, in the build the adapter reads
- [x] 1.2 With a record and the build, ask for `list_artifact_files` alone and answer `status` when the built-in listing shows the host form; otherwise make the full read
- [x] 1.3 Tests: a current copy reads only the listing; a changed build takes the full read; a listing without a SHA-256 does not pass; a forged record slug is refused by `pull`

## 2. Documentation

- [x] 2.1 Describe the listing-only `status` in `docs/adapters.md`
