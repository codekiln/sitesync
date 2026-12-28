# data-backup Specification

## Purpose

Give a site's owner a backup of its private rows and uploads as one plain folder that needs neither the git remote nor the bucket, that sitesync can check before anyone relies on it, and from which a site can be put back into empty targets with the same row ids.

## Requirements

### Requirement: A backup is a plain folder of rows and files

`sitesync backup --out OUT` SHALL write, into a folder that does not yet exist, `sitesync-data.json` and every `data/<collection>.jsonl` as the data root holds them, tombstones included, and under `media/` every upload any row names, published or private. It SHALL write no time, no credential and no file of the state folder, so the same inputs give the same folder.

#### Scenario: A site with a private collection

- **WHEN** `backup --out OUT` runs for a site with a published and a private collection
- **THEN** `OUT/data/` holds both rows files as stored, and `OUT/media/` holds the files both name

#### Scenario: The same backup twice

- **WHEN** `backup` runs twice from the same data commit into two folders
- **THEN** the two folders hold the same files with the same content

#### Scenario: A folder that exists

- **WHEN** `OUT` already exists
- **THEN** `backup` exits 2 and writes nothing

### Requirement: A backup is written only from checked inputs

`backup --out` SHALL write nothing unless the data root passes `check`, the data checkout has no uncommitted change to a rows file, and every named upload is in the verified media folder with the hash in its name. It SHALL refuse an `OUT` inside either checkout.

#### Scenario: A file missing from the verified media folder

- **WHEN** a row names an upload the verified media folder lacks
- **THEN** `backup` exits 1, names the file, says to run `media fetch`, and writes no folder

#### Scenario: A backup into the app checkout

- **WHEN** `--out` names a folder inside the site's git working tree
- **THEN** `backup` exits 2

### Requirement: A backup can be verified

`sitesync backup --verify OUT` SHALL check the folder against the manifest and SHALL report, with exit 1, an id or schema that differs, a row that fails `check`, a named upload that is missing, a file whose hash differs from its name or that breaks its type's rules, an entry that is not a regular file, and a file no row names. It SHALL change nothing.

#### Scenario: A backup copied back from other storage

- **WHEN** a backup folder is copied to another disk and back unchanged
- **THEN** `backup --verify` exits 0

#### Scenario: A file damaged in the backup

- **WHEN** one file under `media/` has other content of the same size
- **THEN** `backup --verify` names the file and exits 1

#### Scenario: A row edited in the backup

- **WHEN** a row in `OUT/data/recipes.jsonl` gains an undeclared field
- **THEN** `backup --verify` reports one row of `recipes` that breaks the manifest and exits 1

### Requirement: A site can be restored from a backup into empty targets

From a verified backup alone, the rows files copied into an empty data checkout SHALL pass `check`, `media push --from OUT/media` SHALL fill an empty store, and `plan --restore` with `apply` SHALL put back a host's rows, with every row keeping its id.

#### Scenario: Everything but the backup is lost

- **WHEN** a backup's rows are copied into a new data checkout, the store is empty and a copy's host holds no row
- **THEN** after `media push --from OUT/media`, `plan --restore` and `apply`, the commands `media check`, `media fetch --fresh`, a second `plan --restore` and a `pull` all report nothing to do, and every row id is the one the backup held

#### Scenario: A removed row stays removed

- **WHEN** the backup holds a tombstone for `claude:r1-m2` and the site is restored from it
- **THEN** no rows file, export or restore request holds that row
