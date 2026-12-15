# Spec Delta

## ADDED Requirements

### Requirement: A work order names who resumes it

A work order SHALL record, inside its hashed part, the program that resumes it (`sitesync` or `sitesync-live`, with the run or deploy it belongs to), the state folder and the default branch the command ran with. `sitesync resume` SHALL refuse an order that names another program and SHALL use the recorded state folder and branch. `sitesync result` SHALL save a result into an order of either kind, from standard input.

#### Scenario: A harness order given to the core

- **WHEN** `sitesync resume` is given an order that names `sitesync-live`
- **THEN** it refuses the order, sends no request, and exits 2

#### Scenario: The name is changed

- **WHEN** an order's resuming program or state folder is edited after it was written
- **THEN** the hash check refuses the order in either program

### Requirement: Showing an order

`sitesync order show ORDER` SHALL print, after the same hash check `resume` makes, one JSON object with the order's resuming program, the agent its calls need, and each call's number, tool, arguments, whether it is a write, and whether its result is missing. It SHALL change nothing.

#### Scenario: An agent reads the calls

- **WHEN** an agent runs `sitesync order show ORDER` on an unchanged order whose first result is saved
- **THEN** it prints `{"by":"sitesync","agent":"claude-code","calls":[{"n":1,"tool":"get_artifact","args":{…},"write":false,"missing":false},…]}` and exits 0
