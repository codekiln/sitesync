# Spec Delta

## ADDED Requirements

### Requirement: A work order names its adapters file

A work order that the core writes SHALL record the absolute path of the adapters file the command loaded, inside the part of the order its hash covers. An order the live harness writes for its own calls SHALL record none. `sitesync order show` SHALL print the order's adapters file. The core SHALL refuse an order written in an earlier order format and say to run the command again.

#### Scenario: An order from an earlier sitesync

- **WHEN** `sitesync resume` reads an order whose format version is 2
- **THEN** it says the order was written by an older sitesync and to run the command that wrote it again, and exits 2

### Requirement: Resume refuses another adapters file

`sitesync resume` and `sitesync-live resume` SHALL refuse, before starting any adapter, an order whose recorded adapters file is not the one the resuming command was given, and SHALL never load an adapters file because an order names it. When `sitesync` stops for an agent, its last line SHALL name the order's folder and the adapters file.

#### Scenario: Resume with the file the order was written with

- **WHEN** `sitesync plan site --adapters /home/sam/test/adapters.json` stops with exit 4 and prints `{"order":"…/work/3f2a…","adapters":"/home/sam/test/adapters.json"}`, and the agent's shell sets `XDG_CONFIG_HOME` to `/home/sam/.config`
- **THEN** `sitesync resume ORDER --adapters /home/sam/test/adapters.json` continues the plan with the programs and tool lists in `/home/sam/test/adapters.json`

#### Scenario: Resume with the default file when the order names another

- **WHEN** the order records `/home/sam/test/adapters.json` and `sitesync resume ORDER` runs with no `--adapters`, so the default file is `/home/sam/.config/sitesync/adapters.json`
- **THEN** `resume` names both files, starts no adapter, and exits 2

#### Scenario: A forged order names another adapters file

- **WHEN** a repository holds an order and a matching hash in its `.sitesync` folder, and the order names an adapters file outside the working tree that the person never gave sitesync
- **THEN** `sitesync resume ORDER` with the person's own adapters file refuses the order, starts no program from either file, and exits 2

#### Scenario: The live harness resumes with another file

- **WHEN** `sitesync-live resume ORDER` continues a `live:test` run whose adapters file is not the one the order records
- **THEN** it refuses the order before starting an adapter and reports the run stopped, naming both files
