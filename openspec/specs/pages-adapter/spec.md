# pages-adapter Specification

## Purpose

The GitHub Pages adapter publishes a site's build to a Pages branch that several sites share, reports which build the branch holds, and turns issues sent through the site's issue forms into rows.

## Requirements

### Requirement: Configuration only from the environment

The adapter SHALL read its repository, branch, work folder, root site and address only from its environment, SHALL refuse a value outside a narrow pattern, and SHALL run `git` and `gh` with argument lists and no shell.

#### Scenario: A repository name shaped like an option

- **WHEN** `SITESYNC_PAGES_REPO` is `--upload-pack=x/y`
- **THEN** the adapter answers `ok:false` and runs no program

#### Scenario: No work folder

- **WHEN** `SITESYNC_PAGES_WORK` is missing or relative
- **THEN** every request but `describe` answers `ok:false`

### Requirement: Each site has its own folder

The adapter SHALL publish site `S` to folder `S/` on the branch, or to the branch's top level when `S` is the configured root site, and SHALL leave every other site's folder unchanged.

#### Scenario: Publishing one site keeps another

- **WHEN** `chat` is published to a branch that holds `game/` with its marker
- **THEN** the new commit holds `game/` byte for byte as before

#### Scenario: Publishing the root keeps the sites

- **WHEN** the root site's last publish wrote `old.html`, the branch also holds `chat/`, and a build without `old.html` is published as the root
- **THEN** the new commit holds `chat/` unchanged and no `old.html`

#### Scenario: A site folder without its marker

- **WHEN** someone deleted `chat/.sitesync-digest` from the branch and the root site is published
- **THEN** the new commit still holds `chat/`, since the root's own list of names does not include it

### Requirement: Status reports what the branch holds

`status` SHALL answer the digest of the site's files on the branch tip, computed as the core computes a build digest, `live: null` when the branch or the site's marker is missing, and `ok:false` when the repository cannot be reached or the marker is not a digest.

#### Scenario: A branch that does not exist yet

- **WHEN** the repository has no `gh-pages` branch
- **THEN** `status` answers `{"ok":true,"live":null}`

#### Scenario: A marker with a bad digest

- **WHEN** `chat/.sitesync-digest` on the branch holds `sha256:zz`
- **THEN** `status` answers `ok:false` and names the marker

#### Scenario: A file changed by hand on the branch

- **WHEN** someone commits a change to `chat/index.html` on the branch
- **THEN** `status` answers a digest that differs from the marker's, so `plan` lists a publish

### Requirement: Publish is conditional and never forced

`publish` SHALL refuse when the site's digest on the branch differs from the request's `from`, SHALL push without force, and on a rejected push SHALL fetch and try once more on the new tip, checking `from` again.

#### Scenario: Someone published after the plan

- **WHEN** the branch shows a digest other than `from`
- **THEN** `publish` answers `ok:false` and pushes nothing

#### Scenario: A folder sitesync did not make

- **WHEN** the branch holds `chat/` without a marker and `from` is null
- **THEN** `publish` answers `ok:false` and pushes nothing

#### Scenario: The staging folder changes during a publish

- **WHEN** a staged file's bytes differ from the bytes the request's digest covers
- **THEN** `publish` answers `ok:false` and pushes nothing

#### Scenario: Publish then status

- **WHEN** a build is published
- **THEN** a following `status` answers the build's digest

### Requirement: Rows from issue forms

`pull` SHALL read every issue, open or closed, that carries the labels `sitesync row`, `site:<site>` and `collection:<collection>`, and SHALL map its body to fields with the one issue form template on the default branch that applies those labels.

#### Scenario: A comment sent through the form

- **WHEN** an issue made with the `doc-comment` form says `### block\n\nb5\n\n### text\n\nNice.`
- **THEN** `pull` returns a row with id the issue number, `at` its creation time, the author's numeric id and login, and fields `block: b5` and `text: Nice.`

#### Scenario: Every page

- **WHEN** 250 issues match
- **THEN** `pull` returns them over pages with a cursor and says `complete: true` only on the last

### Requirement: A body the form could not have written is skipped

`pull` SHALL skip an issue whose body has a heading that is not the template's next label, a value outside a dropdown's options, or a multi-line value for a one-line input, and SHALL still return the other rows.

#### Scenario: Extra headings

- **WHEN** an issue body adds `### author` between the template's headings
- **THEN** that issue gives no row and the other issues still do

#### Scenario: A label not in the template

- **WHEN** an issue body's headings are `### block` and `### owner`
- **THEN** that issue gives no row

### Requirement: Only a small template subset

The adapter SHALL read an issue form template only when every line belongs to the subset the repository's templates use, and SHALL answer `ok:false` for a template with an anchor, alias, tag, flow mapping, tab, or an unknown key.

#### Scenario: A template outside the subset

- **WHEN** the matching template uses a YAML anchor `&x`
- **THEN** `pull` answers `ok:false` and names the template line

### Requirement: Workflow mode is chosen in configuration

The adapter SHALL publish in branch mode unless `SITESYNC_PAGES_MODE` is `workflow`, and SHALL refuse any other value. Workflow mode SHALL require `SITESYNC_PAGES_WORKFLOW`, a file name of letters, digits, `.`, `_` and `-` ending in `.yml` or `.yaml`, and SHALL refuse `SITESYNC_PAGES_BRANCH`. `describe` SHALL check these settings without a network call and refuse bad ones.

#### Scenario: No mode set

- **WHEN** `SITESYNC_PAGES_MODE` is unset
- **THEN** the adapter behaves exactly as in branch mode

#### Scenario: An unknown mode

- **WHEN** `SITESYNC_PAGES_MODE` is `actions`
- **THEN** `describe` and every other request answer `ok:false` and name the setting

#### Scenario: Workflow mode without a workflow

- **WHEN** the mode is `workflow` and `SITESYNC_PAGES_WORKFLOW` is unset
- **THEN** `describe` answers `ok:false`, so `sitesync check --adapters` reports it

#### Scenario: A workflow given as a path

- **WHEN** `SITESYNC_PAGES_WORKFLOW` is `../pages.yml`
- **THEN** `describe` answers `ok:false`

#### Scenario: A branch setting in workflow mode

- **WHEN** the mode is `workflow` and `SITESYNC_PAGES_BRANCH` is set
- **THEN** `describe` answers `ok:false`, because the workflow, not the adapter, chooses what Pages serves

### Requirement: Workflow mode refuses a repository it cannot trust

In workflow mode, `status` and `publish` SHALL refuse a repository whose Pages `build_type` is not `workflow`, one whose `github-pages` environment lets a branch other than the default branch or a tag deploy, and one with a tag named like the default branch. When the repository has no Pages site, `status` SHALL answer `live: null` and `publish` SHALL refuse, naming the setting to turn on.

#### Scenario: A repository that deploys from a branch

- **WHEN** `GET repos/sam/reading-list/pages` gives `build_type` `legacy`
- **THEN** `status` answers `ok:false` and names the build type

#### Scenario: Any branch may deploy

- **WHEN** the `github-pages` environment has no deployment branch policy, or one that allows a branch other than the default branch
- **THEN** `status` answers `ok:false` and names the environment setting

#### Scenario: A tag named like the default branch

- **WHEN** `GET repos/sam/reading-list/git/ref/tags/main` finds a tag and `main` is the default branch
- **THEN** `status` answers `ok:false` and names the tag

#### Scenario: Pages is turned off

- **WHEN** `GET repos/sam/reading-list/pages` answers 404
- **THEN** `status` answers `live: null`, and `publish` answers `ok:false` asking for Pages to be turned on with GitHub Actions as its source

### Requirement: The workflow records the digests it deployed

The adapter SHALL provide a `sitesync-pages digests` command that takes `site=folder` pairs, digests each folder as sitesync digests a build, and writes one JSON object of site names to digests. A workflow run SHALL save that output as an artifact named `sitesync-digests-<run_attempt>` holding `sitesync-digests.json`, and the adapter SHALL read only the artifact of the run attempt it trusts, at most 64 KiB, with the strict JSON reader.

#### Scenario: Two sites in one upload

- **WHEN** the workflow runs `sitesync-pages digests reading-list=_site chat=_site/chat`
- **THEN** it prints `{"chat":"sha256:…","reading-list":"sha256:…"}`, each digest equal to what `plan` computes for an identical folder

#### Scenario: A hostile digests file

- **WHEN** the artifact holds a duplicate key, a digest of the wrong form, a site name the manifest would refuse, or more than 64 KiB
- **THEN** `status` treats the run's digests as unknown

### Requirement: Status in workflow mode reads the served run

In workflow mode, `status` SHALL find the deployment Pages serves: among the 30 newest `github-pages` deployments, the newest whose newest status is `success`. When that deployment is trusted it SHALL answer the digest its run recorded for the site, or `live: null` when the run recorded none. It SHALL answer `live: null` when the environment has no deployment, a digest no build has in every other case, and SHALL NOT fetch the live site.

#### Scenario: The site is live

- **WHEN** the served deployment is trusted and its run's digests give `reading-list` `sha256:aa…`
- **THEN** `status` for `reading-list` answers `live` `sha256:aa…`

#### Scenario: The run did not deploy this site

- **WHEN** the served deployment is trusted and its run's digests have no `reading-list`
- **THEN** `status` answers `live: null`, so `plan` lists a publish

#### Scenario: A newer deployment is still running

- **WHEN** the newest deployment is `in_progress` and an older trusted one is `success`
- **THEN** `status` answers the older one's digest

#### Scenario: No success among the newest 30

- **WHEN** the environment has deployments but none of the 30 newest succeeded
- **THEN** `status` answers a digest no build has, not `live: null`

#### Scenario: The digests artifact expired

- **WHEN** the served run attempt's digests artifact can no longer be downloaded
- **THEN** `status` answers a digest no build has and a note saying to run the workflow again

### Requirement: Only deployments a trusted run made are trusted

A served deployment SHALL be trusted only when its `sha` is 40 hexadecimal characters, its `success` status links a run as `https://github.com/<owner>/<repo>/actions/runs/<digits>` optionally followed by `/job/<digits>`, the run passes the run checks and the timing checks, and `GET repos/<owner>/<repo>/pages/deployments/<sha>` answers `succeed`. Who created the deployment or its statuses SHALL NOT count. A deployment that fails a check SHALL count as unknown, never as an error.

#### Scenario: A deployment attributed to the person who pushed

- **WHEN** every check passes and the deployment's and its statuses' creator is the person whose push started the run
- **THEN** the deployment is trusted

#### Scenario: A link to a run's job

- **WHEN** the status's `log_url` is `https://github.com/sam/reading-list/actions/runs/12345/job/678`
- **THEN** the run id is `12345`

#### Scenario: A link that is not a run

- **WHEN** the status's `log_url` is `https://example.com/actions/runs/12345`, its run id holds a character other than a digit, or it ends in anything other than `/job/<digits>`
- **THEN** the deployment is not trusted

#### Scenario: Pages did not finish the deployment

- **WHEN** every other check passes and the Pages deployment status for the `sha` is `deployment_failed`
- **THEN** the deployment is not trusted

### Requirement: A trusted deployment was made by the newest run while it ran

A deployment SHALL pass the timing checks only when its `created_at` and its `success` status's `created_at` lie between the linked run's `run_started_at` and `updated_at`, all of the form `YYYY-MM-DDTHH:MM:SSZ`; the run is the newest completed, successful `push` or `workflow_dispatch` run among the 100 newest runs of the workflow on the default branch; and no other of those runs has an attempt after the first that started later than the linked run.

#### Scenario: A hand-made deployment replays an older run

- **WHEN** a deployment and `success` status made by hand link a genuine run for the same `sha` that ended before the deployment was created
- **THEN** the deployment is not trusted

#### Scenario: A success status added after the run

- **WHEN** a real deployment of an older run is given a new `success` status by hand after that run ended
- **THEN** the deployment is not trusted

#### Scenario: An older run run again

- **WHEN** an older run of the workflow was re-run, and its attempt started after the linked run started
- **THEN** the deployment is not trusted

#### Scenario: A newer run has succeeded since

- **WHEN** the served deployment links a run, and a newer run of the workflow on the default branch has succeeded
- **THEN** the deployment is not trusted

### Requirement: Only runs of the named workflow on the default branch are trusted

A run SHALL pass the run checks only when its `path` is `.github/workflows/<SITESYNC_PAGES_WORKFLOW>`, alone or followed by `@<default branch>` or `@refs/heads/<default branch>`, its `head_branch` is the default branch, its `head_sha` is the deployment's `sha`, its event is `push` or `workflow_dispatch`, and its conclusion is `success`.

#### Scenario: A run of another workflow

- **WHEN** the linked run's `path` is `.github/workflows/preview.yml` and the setting names `pages.yml`
- **THEN** the deployment is not trusted

#### Scenario: A run from another branch

- **WHEN** the linked run's `head_branch` is `feature`
- **THEN** the deployment is not trusted

### Requirement: Publish in workflow mode waits for the workflow

In workflow mode, `publish` SHALL upload, push and dispatch nothing. It SHALL check `dir` against `digest` as in branch mode, then answer as `status` would at most every 15 seconds until the served digest equals `digest`, up to `SITESYNC_PAGES_WAIT` seconds. It SHALL answer `ok:true` when they are equal and `ok:false` on timeout, naming the newest run of the workflow.

#### Scenario: Already deployed

- **WHEN** the served digest already equals `digest`
- **THEN** `publish` answers `ok:true` at once

#### Scenario: The workflow is still running

- **WHEN** the served digest is `from` and the workflow's run for the default branch's tip is in progress
- **THEN** `publish` keeps waiting

#### Scenario: No deployment within the wait

- **WHEN** the wait ends with the served digest still `from`
- **THEN** `publish` answers `ok:false`, names the newest run, and `apply` writes no record

### Requirement: Publish in workflow mode stops early when the result is known

`publish` SHALL answer `ok:false` before the wait ends when the served digest is neither `from` nor `digest`, when the newest run of the workflow for the default branch's tip on GitHub ended without `success`, or when that run is served and recorded a digest other than `digest` for the site.

#### Scenario: Someone deployed after the plan

- **WHEN** the served digest is neither the request's `from` nor its `digest`
- **THEN** `publish` answers `ok:false` without waiting, and `apply` stops

#### Scenario: The run failed

- **WHEN** the run for the tip ended with `failure` and no rerun is queued or in progress
- **THEN** `publish` answers `ok:false` and names the run

#### Scenario: The workflow built different files

- **WHEN** the run for the tip is served and recorded `sha256:bb…` for the site while `digest` is `sha256:aa…`
- **THEN** `publish` answers `ok:false`, naming both digests, and says the local build differs from the workflow's

### Requirement: A wait within bounds

`SITESYNC_PAGES_WAIT` SHALL be a whole number of seconds from 15 to 1800 and SHALL default to 240, under the core's default adapter time limit of 300 seconds. `describe` SHALL refuse a value outside that range.

#### Scenario: A wait out of bounds

- **WHEN** `SITESYNC_PAGES_WAIT` is `5` or `7200`
- **THEN** `describe` answers `ok:false`

#### Scenario: A wait longer than the adapter time limit

- **WHEN** `SITESYNC_PAGES_WAIT` is `900` and `apply` runs without `--adapter-timeout`
- **THEN** the core stops the adapter at 300 seconds, as for any adapter, and writes no record; `docs/adapters.md` says to pass a larger `--adapter-timeout`

### Requirement: The adapter reports the schema an issue form applied

The adapter SHALL answer `describe` with `row_schema: true`, and SHALL send a pulled row's `schema` as N when the issue carries exactly one label of the form `schema:<N>` with N a positive integer, and none otherwise.

#### Scenario: An issue from a form at schema 2

- **WHEN** an issue carries the labels `sitesync row`, `site:recipes`, `collection:comments` and `schema:2`
- **THEN** the pull row carries `"schema": 2`

#### Scenario: An issue with two schema labels

- **WHEN** an issue carries `schema:1` and `schema:2`
- **THEN** the pull row carries no `schema`
