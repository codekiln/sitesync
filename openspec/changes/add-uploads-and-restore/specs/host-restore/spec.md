## Purpose

Put back the rows git holds from one copy onto that copy's host after the host lost them, without making the host the record for anything git already holds, without bringing back a row a reader removed, and without touching rows the host still has.

## ADDED Requirements

### Requirement: Restore is planned for one copy

`sitesync plan --restore COPY` SHALL read every collection the copy can write through its adapter, as `pull` does but without file bytes, and SHALL plan a `restore` step per collection listing the rows in git whose host is that copy and that the host lacks, with a digest of the rows the host holds. It SHALL refuse a copy whose adapter does not describe `restore`, and SHALL print the number of rows per author.

#### Scenario: A cleared database

- **WHEN** git holds 12 `messages` rows with host `claude` and the artifact's database is empty
- **THEN** the plan holds a `restore` step for `claude` and `messages` with those 12 rows

#### Scenario: An adapter that cannot restore

- **WHEN** `plan --restore chatgpt` runs and the ChatGPT adapter's `describe` has no `restore: true`
- **THEN** `plan` exits 2 and names the copy

#### Scenario: A read that is not complete

- **WHEN** the adapter answers a collection's read with `complete: false`
- **THEN** the plan holds no step for that collection and says why

### Requirement: Restore runs only when git holds everything the host holds

`plan --restore` SHALL plan a collection only when every row the host holds for it is in git with the same fields, and SHALL otherwise say to pull first. For a `state` collection it SHALL plan only when the host holds no row of the collection at all.

#### Scenario: A reader wrote a row git lacks

- **WHEN** the host holds a `messages` row that git does not hold
- **THEN** the plan holds no step for `messages` and says to pull first

#### Scenario: A state collection the host still partly holds

- **WHEN** git holds 5 `reactions` rows from `claude` and the host holds 1 of them
- **THEN** the plan holds no step for `reactions` and says the host still holds rows of it

### Requirement: Restore sends only the copy's own rows

A `restore` request SHALL hold only rows whose host is the restored copy, with their host ids, author ids, times and fields exactly as git holds them, and SHALL never hold a `git` row, another host's row, or a collection whose `reach` is `host`.

#### Scenario: Rows from other copies stay out

- **WHEN** git holds `messages` rows from `claude`, `chatgpt` and `git`, and `claude` is restored
- **THEN** the request holds only the `claude` rows

### Requirement: Restore never changes what the host holds

Before it sends a restore, `apply` SHALL read the host again and SHALL go on only when the host's rows are the plan's rows plus some of the planned rows; it SHALL then send only the planned rows the host still lacks. After the adapter answers, the core SHALL read the host again and SHALL exit 2 unless the host holds exactly the plan's rows plus every planned row.

#### Scenario: A reader wrote again before the restore

- **WHEN** the plan was made, and then a reader wrote a new row on the host
- **THEN** `apply` refuses the restore step, says the host changed, and asks for a new plan

#### Scenario: A restore that stopped halfway

- **WHEN** a restore wrote 7 of 12 planned rows before it failed, and `apply` runs the same plan again
- **THEN** `apply` sends the 5 rows the host lacks

#### Scenario: An adapter that reports success for a write that did not happen

- **WHEN** the adapter answers `restored` with the planned count, and the read after it lacks a planned row
- **THEN** `apply` exits 2 and names the missing row

### Requirement: Restore is idempotent

After a successful restore, `plan --restore` for the copy SHALL plan no step, and a `pull` from the copy SHALL change no rows file.

#### Scenario: Restoring twice

- **WHEN** a restore succeeded and `plan --restore claude` runs again
- **THEN** the plan holds no `restore` step

#### Scenario: Pulling after a restore

- **WHEN** a restore succeeded and `pull --from claude` runs
- **THEN** no file in `data/` changes

### Requirement: Image rows are restored by file name

A restored row's `image` value SHALL be the file name git holds, `<sha256>.<ext>`, and the restore SHALL send no file bytes.

#### Scenario: A collection of photos

- **WHEN** git holds 3 `photos` rows from `claude` that the host lacks
- **THEN** the restore sends the 3 rows with their `<sha256>.<ext>` values and no file
