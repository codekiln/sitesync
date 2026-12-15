## ADDED Requirements

### Requirement: A member's name follows the author-name rule

`pull` SHALL answer a row's `member_name` as the row's author name only when it meets the author-name rule of the `row-merge` capability, and SHALL otherwise give no name and keep the row.

#### Scenario: A long member name

- **WHEN** a row's `member_name` is 101 characters
- **THEN** the row is kept with its member id and no author name
