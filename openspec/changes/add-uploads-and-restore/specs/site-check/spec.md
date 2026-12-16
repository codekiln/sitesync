## ADDED Requirements

### Requirement: An image field cannot come through a form

The manifest parser SHALL refuse a collection with an `image` field whose access on any copy is `form`, and an `image` field in a collection whose `reach` is `host`.

#### Scenario: An issue form for a photo collection

- **WHEN** `photos` has an `image` field and the `pages` copy's access is `{"form": "photo"}`
- **THEN** `check` exits non-zero and names the collection and the copy

#### Scenario: Photos kept on the host

- **WHEN** a collection with `reach: host` declares an `image` field
- **THEN** `check` exits non-zero
