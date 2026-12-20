# Spec Delta

## ADDED Requirements

### Requirement: Publish a linked garden note and sketch

The home page's Pages copy SHALL include a nested, generated garden note with a relative link to a second note and a sketch that loads its script and data from the same build.

#### Scenario: Rebuild after editing the note

- **WHEN** the Markdown for the note changes and the home build runs again
- **THEN** the generated note reflects the edit and the linked note and local sketch still work under the copy's path
