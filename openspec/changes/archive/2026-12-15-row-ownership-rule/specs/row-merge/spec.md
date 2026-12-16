## MODIFIED Requirements

### Requirement: The core stamps the origin

`pull` SHALL stamp every row it adds with the host given by `--from`, whatever the row claims. It SHALL leave unchanged every row it did not read from that host: rows written in git, and every other host's rows, including a row whose id on its own host is the same as a pulled row's.

#### Scenario: A row claims another host

- **WHEN** a rows file from `claude` holds a row with `"host": "chatgpt"`
- **THEN** the row is written with host `claude` and id `claude:<id>`

#### Scenario: A git row and two hosts with the same local id

- **WHEN** a `state` collection holds a row written in git, a row `claude:r1` and a row `chatgpt:r1`, and a complete pull from `claude` changes `r1`
- **THEN** only `claude:r1` changes, and the git row and `chatgpt:r1` are written exactly as they were
