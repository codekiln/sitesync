# Make your own copy

This guide publishes sitesync's demos to your own GitHub Pages, Claude artifacts and ChatGPT Sites, and then runs the live test, which checks that publishing and pulling rows work on each host in your accounts. You can set up one host or all three.

Everything sitesync writes while it works stays outside your checkout, under `~/.local/state/sitesync` (or `$XDG_STATE_HOME/sitesync`). Your adapter settings live in `~/.config/sitesync`. Private ids, such as an artifact's slug, go to the list in `~/.config/sitesync/live-ids.txt`, which keeps them out of commits; [Live ids stay out of the repository](security.md#live-ids-stay-out-of-the-repository) explains the list.

## 1. Install and sign in

For every host:

- [Rust](https://www.rust-lang.org/tools/install), [mise](https://mise.jdx.dev/), git and the [GitHub CLI](https://cli.github.com/).
- A fork of this repository, cloned to your machine.

For each host you choose:

| Host | What you need |
| --- | --- |
| GitHub Pages | `gh auth login`, then `gh auth setup-git`, so git pushes with the same account. Turn on Issues in your fork's settings: readers' rows arrive as issues. |
| Claude artifacts | [Claude Code](https://claude.com/claude-code) with the claude-artifacts connector signed in. |
| ChatGPT Sites | [Codex](https://developers.openai.com/codex) with the Sites plugin signed in. Create one Site for each demo with the Sites plugin and deploy it once; sitesync publishes to a Site but does not create one. For the live test, also create one private Site titled `sitesync live test`. |

If `git rev-parse --abbrev-ref origin/HEAD` fails in your clone, run `git remote set-head origin --auto`: sitesync publishes only what your default branch holds, and needs to know which branch that is.

## 2. Set up the adapters

From the checkout, run:

```sh
mise run adapters:init -- --hosts pages,claude,chatgpt
```

`adapters:init` checks each host's sign-in, builds sitesync and its adapters, and installs them to `~/.local/bin` (or the folder `--bin DIR` names). It then adds one entry per demo and host to `~/.config/sitesync/adapters.json`, keyed to this checkout, and leaves every entry you already have unchanged. Run it again at any time; it adds only what is missing.

- For ChatGPT, it asks for the project id of each demo's Site. Give them as options instead with `--chatgpt-project chat=ID`, once per demo. It also asks for the test Site's project id, or takes it from `--test-site ID`, and writes it to `~/.config/sitesync/live.json`. It refuses a test Site that is also a demo's Site, because the live test replaces the test Site's rows.
- For Claude, it titles each demo's artifact with the `<title>` of the demo's `index.html`, because the Claude adapter refuses to publish a page whose title differs from the artifact's. An entry from an earlier run may still hold the old title, `sitesync demo: <site>`, and `adapters:init` keeps that entry unchanged but prints a warning that names it. To fix the entry, set its `SITESYNC_CLAUDE_TITLE` in `~/.config/sitesync/adapters.json` to the page's title, or remove the entry and run `adapters:init` again. An artifact that an earlier `demo:deploy` created under the old title stays in Claude; delete it there if you do not need it.
- For Pages, it refuses this repository's upstream, `codekiln/sitesync`, unless you own it: publish from your fork.

If `~/.local/bin` is not on your `PATH`, `adapters:init` says so. Add it: your agent runs `sitesync` and `sitesync-live` by name.

## 3. Publish the demos

```sh
mise run demo:deploy
```

`demo:deploy` lists the writes it will make and asks you to agree. It then builds each demo for each host, creates the issue labels the Pages forms need, and publishes with `sitesync plan` and `sitesync apply`. It prints one line per demo and host.

Pages copies publish directly. Claude and ChatGPT copies are published by your agent, because only the agent can reach those hosts. When `demo:deploy` needs the agent, it stops with exit status 4 and prints a work order: `{"order":"…"}`. Then:

1. Start the agent in the checkout, with the state folder added so it can read the order:

   ```sh
   claude --add-dir ~/.local/state/sitesync
   ```

   For ChatGPT orders, start Codex the same way: `codex --add-dir ~/.local/state/sitesync`.

2. Ask the agent to carry out the work order, and paste the order line. The `sitesync-agent-step` skill in this repository tells it how: it makes only the calls the order lists, saves each result, and runs `sitesync-live resume` until the command ends.

Copies are grouped by agent, Claude first and ChatGPT after, so you switch from Claude Code to Codex at most once. An order meant for the other agent says so, and that agent continues it with `mise run live:resume -- ORDER`.

The demo pages cannot yet save a row on a Claude artifact or a ChatGPT Site; those copies show the demos' rows read-only. The browser module has a writer for a reader's rows on a Claude artifact, but it is off on every published copy, because the artifact's database replaces a whole document on each save and two devices can lose a row; [How a page saves a row](adapters.md#how-a-page-saves-a-row) explains it. It also has a writer for a ChatGPT Site, off on every published copy until a live Site shows how its Worker learns who the reader is; [How a page saves a row on a ChatGPT Site](adapters.md#how-a-page-saves-a-row-on-a-chatgpt-site) explains it.

## 4. Run the live test

```sh
mise run live:test
```

The live test publishes a small test site, not the demos, to throwaway copies: a branch named `sitesync-live-<run>` in your fork that Pages does not serve, a private artifact titled `sitesync live test <run>`, and your private ChatGPT test Site. For each host it publishes, checks that a second plan has nothing to do, writes one row, pulls it into a test repository under the state folder, checks it, pulls again, and removes what it made. Like `demo:deploy`, it asks before it writes and stops for your agent at each Claude or ChatGPT step.

| Option | What it does |
| --- | --- |
| `--hosts pages,claude` | Test only these hosts. By default, every host this checkout has an entry for. |
| `--full` | Publish a second time after the pull, to check a changed build reaches the host. |
| `--keep` | Leave the copies on the hosts, for you to look at. Remove them later with `live:teardown`. |

How each host gets its row:

- Pages: the test opens an issue in your fork, as a reader's issue form would.
- Claude: your agent writes the row to the artifact's database as you, the owner.
- ChatGPT: the Sites plugin has no tool that writes rows, so each deployment's database migration replaces the rows earlier runs left and adds this run's. The report says `seeded-by-migration`.

## 5. Read the report

The test prints a report and saves it to `~/.local/state/sitesync/reports/<run>.txt`. It has one line per host and step, each `pass`, `fail`, `skipped` or `not applicable`, with a reason code and never an id or text from a host. A log beside it, `<run>.log`, holds the hosts' own error messages; it may name private ids, so do not paste it into an issue.

| Reason | What it means |
| --- | --- |
| `issues-off`, `template-missing` | Turn on Issues in your fork, or sync your fork so its `main` has `.github/ISSUE_TEMPLATE/live-test-note.yml`. |
| `not-owner`, `not-private`, `wrong-title`, `site-missing` | A copy is not yours, is visible to others, or does not have the run's title; the test stopped before writing to it. |
| `row-missing`, `row-duplicate`, `wrong-origin`, `wrong-fields`, `pull-incomplete`, `second-pull-changed` | The pulled rows were not exactly the one row per collection this run wrote, from this host. |
| `plan-not-empty`, `publish-count` | A plan did more or less than the one publish expected. |
| `delete-declined`, `branch-changed` | Teardown left something: you declined a delete, or the branch changed after the run pushed it. |
| `host-error` | A host or tool failed; the log says how. |
| `earlier-step-failed`, `stopped` | A step was skipped after a failure, or by `--keep`. |
| `form-only`, `seeded-by-migration`, `nothing-to-remove` | Not a failure: how a step ran, or that it had nothing to do. |

The exit status is 0 when every step passed or did not apply, 1 when a step failed or was skipped, and 4 when the agent must continue.

## 6. Remove what a run left

A run removes its copies at the end, even after a failed step. When it cannot, it says so. Then run:

```sh
mise run live:teardown -- --run RUN
```

`--all` lists every run that left something, and removes each.

## What it costs

- Pages: one branch push and one issue per run, both deleted. GitHub Actions does not run for the branch.
- Claude: one artifact per run, deleted at the end; your client asks you to confirm each delete.
- ChatGPT: one deployment of your test Site per run, two with `--full`. The Codex session uses your plan's usage.
- Each agent step uses your agent's usage; a run with Claude and ChatGPT stops for the agent about 15 times.

## Publish Pages from GitHub Actions

The repository's Pages workflow builds the demos and publishes them on each push to `main`. In a fork it runs only when the repository variable `SITESYNC_PAGES_CI` is `true`; set it under **Settings**, **Secrets and variables**, **Actions**, **Variables**. The workflow builds each page with your fork's issue form address. In your fork's settings, under **Pages**, choose **Deploy from a branch**, then `gh-pages` and `/ (root)`.

To bring readers' rows into your copy, run `sitesync pull site/docs --from pages` on a branch, then open a pull request with the changed `data/` files.

## Linking your copies

When a collection's access on one copy is a `link` to another copy, the page shows a button to that copy if it knows the address. Add one tag per published copy to each copy's page:

```html
<meta name="sitesync-copy-address" content="chatgpt https://your-site.example">
```

Only `https://` addresses are used.
