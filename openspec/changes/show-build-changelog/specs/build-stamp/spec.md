## ADDED Requirements

### Requirement: The stamp writes a changelog page a reader can open

`sitesync stamp` SHALL write `BUILD/sitesync-changelog.html` beside the two JSON files, listing the build's label, source commit and the same entries as `sitesync-changelog.json`, newest first. Every value SHALL be HTML-escaped. The page SHALL hold no script, no event handler attribute and no reference that loads anything, and SHALL carry a Content-Security-Policy that blocks every load but its own inline style. Its bytes SHALL depend only on the stamp.

#### Scenario: Same history, same page

- **WHEN** the same site at the same commit is stamped into two empty folders
- **THEN** the two `sitesync-changelog.html` files are byte for byte the same

#### Scenario: A title that carries markup

- **WHEN** a commit that changed the site has the title `fix(chat): <script>alert(1)</script> & "quotes"`
- **THEN** the page shows that text escaped, as `&lt;script&gt;`, `&amp;` and `&quot;`, and holds no `<script` element

### Requirement: The changelog page links only to the repository's own commits and pull requests

When `--repository` is given, each entry's commit SHALL link to `REPOSITORY/commit/<commit>` and its pull request number to `REPOSITORY/pull/<number>`. Without `--repository`, the page SHALL hold no link but one back to the site, `./`.

#### Scenario: With a repository

- **WHEN** the site is stamped with `--repository https://github.com/example-person/sitesync` and an entry names pull request 12
- **THEN** the page links `https://github.com/example-person/sitesync/pull/12` and that entry's commit, and no other address outside the build

#### Scenario: Without a repository

- **WHEN** the site is stamped without `--repository`
- **THEN** the page's only link is `./`

### Requirement: Each stamped page names its changelog page

`site:build --stamp` SHALL give each page it stamps `<meta name="sitesync-changelog">` holding the relative path from that page to the build's `sitesync-changelog.html`, so the path resolves for a page in a nested folder.

#### Scenario: A nested page

- **WHEN** a stamped build holds `index.html` and `nested/page.html`
- **THEN** their tags hold `sitesync-changelog.html` and `../sitesync-changelog.html`, and each resolves to the build's changelog page

### Requirement: CI checks that every stamped copy shows its version

`mise run ci` SHALL stamp every demo's Pages, Claude and ChatGPT copies and the home page with `site:build --stamp`, in a repository of its own with made-up ids, and SHALL fail when a page lacks its label, commit or changelog tag, or when the changelog tag does not resolve to a file in the build.

#### Scenario: A missing changelog page

- **WHEN** a stamped copy's page names a changelog page the build does not hold
- **THEN** `site:build-test` fails

### Requirement: The build line links to the changelog page

`site/shared/sitesync.js` SHALL follow the build line with a "Changes" link whose address is the page's `sitesync-changelog` tag, only when that tag is `sitesync-changelog.html` preceded by up to 16 `../`. Any other value SHALL leave the line without a link. Showing the link SHALL fetch nothing.

#### Scenario: A stamped page

- **WHEN** a page with label, commit and changelog tags opens its site
- **THEN** the page's foot shows `Version <label> · commit <first 12 characters> · Changes`, and the link's address is the changelog tag's value

#### Scenario: A hostile changelog tag

- **WHEN** the changelog tag holds `javascript:alert(1)`, `//example.com/x.html` or `../other.html`
- **THEN** the page shows the version line with no link

### Requirement: A page that opens no site shows the build line

`site/shared/sitesync.js` SHALL export `showBuild`, which shows the same build line from the page's own tags without opening a site. A page SHALL show the line at most once, however many times it is shown or the site is opened.

#### Scenario: The piece demo

- **WHEN** a stamped page calls `showBuild` and then opens its site
- **THEN** its foot shows one build line

## MODIFIED Requirements

### Requirement: The stamp refuses to name the wrong commit

The command SHALL write nothing and exit 2 when the repository is shallow, the inputs have uncommitted changes, no commit changed the inputs, an input path lies outside the checkout or holds `..`, the commit time is before 1970 or after 9999, `BUILD` is not a folder or is a symbolic link, or `BUILD` already holds `sitesync-build.json`, `sitesync-changelog.json` or `sitesync-changelog.html`.

#### Scenario: A planted stamp

- **WHEN** the site's files include a `sitesync-build.json` that the build copied into `BUILD`
- **THEN** the command exits 2 and leaves that file as it was

#### Scenario: A planted changelog page

- **WHEN** the site's files include a `sitesync-changelog.html` that the build copied into `BUILD`
- **THEN** the command exits 2, writes nothing and leaves that file as it was

#### Scenario: A shallow clone

- **WHEN** the checkout was cloned with `--depth 1`
- **THEN** the command exits 2, because it cannot find the commit that last changed the inputs
