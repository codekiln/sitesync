# Privacy fixture for the export

Made-up rows for `crates/sitesync/tests/export.rs`. The site publishes `recipes` and keeps `notes` and `contacts` private. Every value that must never reach an export, a build or a command's output holds the text `PRIVATE-SENTINEL`. The published recipe carries the author metadata a published row keeps, `author_id`, `author_name` and `created_at`, which a build does show.

The test replaces `{SHARED_PHOTO}` and `{PRIVATE_PHOTO}` with the names of photos it makes.
