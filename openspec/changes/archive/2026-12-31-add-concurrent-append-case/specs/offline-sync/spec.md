## ADDED Requirements

### Requirement: A confirmed append row survives another device's write

A host SHALL keep every `append` row it confirmed, even when two devices of the same reader each read the reader's rows before either writes, and then each appends a row. A page SHALL NOT treat reading back its own row as proof the host kept it, unless the host adds an `append` row by itself or refuses a write made from rows that have since changed. A host that offers neither SHALL be reported as keeping this requirement only in part.

#### Scenario: Two devices append to one reader document

- **WHEN** devices A and B of one reader both read the reader's rows of an `append` collection, A appends row `a` and reads back, and then B appends row `b` and reads back
- **THEN** A's read-back holds `a`, B's read-back holds `b`, and the host holds both `a` and `b`

#### Scenario: A host that replaces the whole document

- **WHEN** the same sequence runs against a host that saves a reader's rows only by replacing the reader's whole document, with no atomic append and no conditional write
- **THEN** each device's read-back holds its own row, the host holds only `b`, and the conformance fixture records the case as a known limit of that host
