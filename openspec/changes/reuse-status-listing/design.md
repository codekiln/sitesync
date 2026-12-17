# Design

## Context

The full read asks for `read_artifact` and `list_artifact_files` in its first round and compares their versions. With the built-in tools a second round asks `read_artifact_files` for every listed path; with the connector a second round asks `read_artifact_declaration`. The listing-only `status` added a round before all of this.

## Decisions

- **Reuse the listing, not the answer.** The full read takes the raw listing the agent saved and parses it again with the same checks. Only the request for it is skipped.
- **Fold the next calls into one round.** The built-in `read_artifact_files` needs only the listed paths, which the reused listing already gives, so it goes in the same round as the page read. The connector's `read_artifact_declaration` needs only the slug. A changed build now costs two rounds with either tool set, as it did before the listing-only `status`.
- **Versions still agree.** The listing and the reads after it now come from different rounds, so a publish in between can show. Every version the full read compares must equal the listing's, and a difference fails `status` with the existing "changed while it was read" answer, so the person runs the command again.
- **`status` only.** `publish`, `pull` and `restore` do not ask for a listing first, so they keep their rounds.
- **No second opinion.** The change keeps every check and only moves calls between rounds, so no outside review was asked for.

## Risks / Trade-offs

- [A publish between the listing and the page read] → `status` fails and the command runs again, where before the change it would have read a consistent pair. The window is one agent turn.
