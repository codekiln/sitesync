# Design

## Context

The home page has its own manifest, and the Pages workflow already publishes its build through sitesync. A garden generator produces static files that the same copy can carry.

## Goals / Non-Goals

- Show a readable note beside a working interaction and link it to a second note.
- Exercise the same build path after a Markdown edit.
- Keep rendering and page selection in the upstream build. Keep reader corrections in the existing Git review workflow.

## Decisions

- Put the example under `garden/notes/` inside the home copy. The example generator writes the final files into the build after the home page's template edits.
- Use explicit relative file names for navigation, the script and the asset. The example can run under a project path without link rewriting.
- Test the generated files and sketch behavior in an isolated rebuild. The Pages job also requests the deployed pages, script and data.

## Risks / Trade-offs

The example generator supports the Markdown used by the two notes. Maintainers publishing their own gardens use their existing generator.
