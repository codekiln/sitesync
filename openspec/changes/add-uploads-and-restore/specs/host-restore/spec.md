## Purpose

Put back the rows git holds from one copy onto that copy's host after the host lost them, without making the host the record for anything git already holds, without bringing back a row a reader removed, and without touching rows the host still has. Restore is the one request that writes rows into a host's store, and it writes only rows a pull brought from that same copy.

## ADDED Requirements

### Requirement: Restore is planned for one copy

`sitesync plan --restore COPY` SHALL read every collection the copy can write through its adapter, as `pull` does but without file bytes, and SHALL plan a `restore` step per collection listing the rows in git whose host is that copy and that the host lacks, with a digest of the rows the host holds and of the authors whose list exists, and the `host_id` of the copy's record. It SHALL refuse a copy whose adapter does not describe `restore`.

#### Scenario: A cleared database

- **WHEN** git holds 12 `messages` rows with host `claude` and the artifact's database is empty
- **THEN** the plan holds a `restore` step for `claude` and `messages` with those 12 rows

#### Scenario: An adapter that cannot restore

- **WHEN** `plan --restore chatgpt` runs and the ChatGPT adapter's `describe` has no `restore: true`
- **THEN** `plan` exits 2 and names the copy

#### Scenario: A read that is not complete

- **WHEN** the adapter answers a collection's read with `complete: false`
- **THEN** the plan holds no step for that collection and says why

### Requirement: The restore plan shows every row

`plan --restore` SHALL print the copy record's `address` and `host_id`, then every row each `restore` step would write, with its id, author id, time and fields.

#### Scenario: Twelve rows to restore

- **WHEN** the plan holds a `restore` step for `claude` and `messages` with 12 rows
- **THEN** it prints the artifact the record names and each of the 12 rows

### Requirement: Restore runs only when git holds everything the host holds

`plan --restore` SHALL plan a collection only when every row the host holds for it is in git with the same fields, and SHALL otherwise say to pull first. For a `state` collection it SHALL plan only when the host holds no row of the collection at all.

#### Scenario: A reader wrote a row git lacks

- **WHEN** the host holds a `messages` row that git does not hold
- **THEN** the plan holds no step for `messages` and says to pull first

#### Scenario: An image the host still holds as an upload

- **WHEN** the host holds a `photos` row whose `image` value is the upload's `ref`, and git holds that row with a file name
- **THEN** the plan holds no step for `photos` and says to pull first

#### Scenario: A state collection the host still partly holds

- **WHEN** git holds 5 `reactions` rows from `claude` and the host holds 1 of them
- **THEN** the plan holds no step for `reactions` and says the host still holds rows of it

### Requirement: Restore never fills a gap in a list that exists

`plan --restore` SHALL plan a reader's rows of a collection only when the list read carries no `list` line for that reader, meaning the host holds no document for that reader or the reader's document holds no field for that collection. It SHALL leave out every row of a reader whose list for the collection exists on the host, even when git holds rows that list lacks, and SHALL say how many readers it left out.

#### Scenario: A reader deleted one of their messages

- **WHEN** git holds `claude:r1-m1` and `claude:r1-m2`, and the host's `readers/r1` holds a `messages` list with only `m1`
- **THEN** the plan holds no row of reader `r1` and says one reader's list still exists

#### Scenario: One reader's document is gone

- **WHEN** the host has no `readers/r2` and git holds 3 `messages` rows of `r2` from `claude`
- **THEN** the plan holds those 3 rows

### Requirement: Restore sends only the copy's own rows

A `restore` request SHALL hold only rows whose host is the restored copy and whose id therefore starts with that copy's name, which `pull` stamped when it read them from that copy. It SHALL hold their host ids, author ids, times and fields exactly as git holds them, and SHALL never hold a `git` row, another copy's row, or a collection whose `reach` is `host`. A copy is matched by its name in the manifest, so two copies that use the same adapter never share rows.

#### Scenario: Rows from other copies stay out

- **WHEN** git holds `messages` rows from `claude`, `chatgpt` and `git`, and `claude` is restored
- **THEN** the request holds only the `claude` rows

#### Scenario: Two copies on Claude artifacts

- **WHEN** copies `claude` and `claude-team` both use the Claude adapter, and git holds `messages` rows from each
- **THEN** a restore of `claude-team` holds only rows whose id starts with `claude-team:`

### Requirement: Restore plans only rows it can place

`plan --restore` SHALL plan a row only when its `host` is the copy, its id is the copy's name, a colon and its `host_id`, and it has an author id. It SHALL say how many rows it left out for a missing author id.

#### Scenario: A row without an author id

- **WHEN** git holds `claude:m7` from `claude` with no author id, and the host holds no `messages`
- **THEN** the plan leaves `claude:m7` out and says one row has no author id

### Requirement: Restore runs only the plan it was given

`apply` SHALL run a restore step only from the plan it was given, checked by the plan's digest, and SHALL refuse the step when the copy's record no longer holds the `host_id` the plan recorded.

#### Scenario: The copy was published to a new artifact after the plan

- **WHEN** the plan recorded `host_id` `art-old`, and the copy's record now holds `art-new`
- **THEN** `apply` refuses the restore step and asks for a new plan

### Requirement: Restore never changes what the host holds

Before it sends a restore, `apply` SHALL read the host again with a list read and SHALL go on only when the host's rows are the plan's rows plus some of the planned rows, and each planned reader has either no `list` line or a list holding exactly that reader's planned rows; it SHALL then send only the planned rows the host still lacks. After the adapter answers, the core SHALL read the host again and SHALL exit 2 unless the host holds exactly the plan's rows plus every planned row.

#### Scenario: A reader wrote again before the restore

- **WHEN** the plan was made, and then a reader wrote a new row on the host
- **THEN** `apply` refuses the restore step, says the host changed, and asks for a new plan

#### Scenario: A reader started an empty list after the plan

- **WHEN** the plan listed rows of reader `r2`, and then `r2` created an empty `messages` list on the host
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
