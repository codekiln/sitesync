## ADDED Requirements

### Requirement: An image value comes with its file

For an `image` field, `pull` SHALL take the row's value as a `ref` and SHALL keep the row only when the same pull carried a file line with that `ref` that passes every check of the `uploaded-files` capability, and SHALL then store the value as the `<sha256>.<ext>` the core computed. It SHALL also keep a row whose value is already `<sha256>.<ext>` naming a file git holds, and an append row whose host id was in the request's `have`. Any other row SHALL be skipped with the reason.

#### Scenario: A row points to a file the pull did not carry

- **WHEN** a row's `photo` is `asset-9` and no file line has `ref` `asset-9`
- **THEN** `pull` skips the row and names the missing file

#### Scenario: Two rows share one upload

- **WHEN** two rows' `photo` values are both `asset-9` and one file line carries it
- **THEN** both rows are written with the same file name, and one file is written

#### Scenario: A restored row that names a file in git

- **WHEN** a row's `photo` is the name of a file in `data/files/`
- **THEN** `pull` keeps the value and needs no file line

### Requirement: A skipped row does not remove a state row

For a `state` collection, `pull` SHALL keep git's row for every host id the adapter or the core skipped, and SHALL replace only the host's other rows. The removal guard SHALL count rows removed this way only.

#### Scenario: One bad image among three state rows

- **WHEN** git holds three `claude` rows of a `state` collection, and a complete read returns all three with one image refused
- **THEN** the refused row's git version stays, and the other two are replaced

### Requirement: Files and rows are written together

`pull` SHALL write the files the final merged rows name before the rows files, write no file when it writes no rows file, and after the rows files remove each file in `data/files/` that no row in the site names.

#### Scenario: A pull refused after its files were read

- **WHEN** the removal guard refuses a pull whose pages carried files
- **THEN** `data/files/` is unchanged

#### Scenario: A duplicate append row with another image

- **WHEN** an append row git already holds comes back pointing to a different image
- **THEN** git's row is kept and the new image is not written

#### Scenario: A photo row removed from a state collection

- **WHEN** a complete read no longer holds a `photos` row, and no other row names its file
- **THEN** `pull` removes the row and its file

### Requirement: A pull from a file cannot carry images

`pull` from a rows file SHALL refuse a collection with an `image` field.

#### Scenario: A rows file for a photo collection

- **WHEN** `pull --from claude rows.jsonl --collection photos` runs and `photos` has an `image` field
- **THEN** `pull` exits 2 and says images arrive only through an adapter

### Requirement: An author id is one plain name

`pull` SHALL keep a row's `author_id` only when it matches `[A-Za-z0-9_-]{1,128}`, and SHALL otherwise keep the row with no author id. `check` SHALL report a row in `data/` whose author id breaks the rule.

#### Scenario: An author id shaped like a path

- **WHEN** a pulled row's author id is `../admin`
- **THEN** the row is written with no author id
