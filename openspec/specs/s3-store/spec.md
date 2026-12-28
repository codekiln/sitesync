# s3-store Specification

## Purpose

`sitesync-s3` is a store program that keeps a site's uploads in one bucket of any S3-compatible object store, with Backblaze B2 as its first documented profile, without a third-party crate and without its key leaving the program's own hands.

## Requirements

### Requirement: Settings come from the environment

`sitesync-s3` SHALL read `SITESYNC_S3_ENDPOINT`, `SITESYNC_S3_REGION`, `SITESYNC_S3_BUCKET`, and the two key settings `SITESYNC_S3_ACCESS_KEY_ID` and `SITESYNC_S3_SECRET_ACCESS_KEY`, which a launcher sets. `SITESYNC_S3_PREFIX` SHALL be optional and default to the request's site name and `/`. The program SHALL answer `ok:false`, name the setting, and open no connection when a required setting is missing.

#### Scenario: A missing key

- **WHEN** `SITESYNC_S3_SECRET_ACCESS_KEY` is not set
- **THEN** the program answers `ok:false`, names the setting, and starts no `curl`

#### Scenario: A describe needs no settings

- **WHEN** the request is `describe`
- **THEN** the program answers its versions without reading a setting

### Requirement: Settings are checked before any connection

`sitesync-s3` SHALL answer `ok:false` and open no connection when the endpoint is not an `https` address without user, query or fragment, or when the region, bucket or prefix holds a character outside letters, digits, `.`, `-`, `_` and, in the prefix, `/`.

#### Scenario: A plain http endpoint

- **WHEN** `SITESYNC_S3_ENDPOINT` is `http://storage.example.test`
- **THEN** the program answers `ok:false` and starts no `curl`

#### Scenario: A bucket shaped like an option

- **WHEN** `SITESYNC_S3_BUCKET` is `--config /tmp/x`
- **THEN** the program answers `ok:false` and starts no `curl`

### Requirement: The key stays out of sight

`sitesync-s3` SHALL pass its key to `curl` only on `curl`'s standard input, and SHALL write the key to no argument list, file, answer or standard error, including text it repeats from the store.

#### Scenario: The argument list of curl

- **WHEN** the program starts `curl` for any request
- **THEN** no argument holds the access key id or the secret access key

#### Scenario: A storage error that repeats the request

- **WHEN** the store's error text holds the request's authorization header
- **THEN** the program's answer and standard error hold neither the header nor the key

### Requirement: The store's own text is not repeated

`sitesync-s3` SHALL put in an `ok:false` answer and on standard error only the request's name, the object's name and the HTTP status or `curl` exit status, and SHALL repeat no response body, header or other text the store or `curl` produced.

#### Scenario: A denied request

- **WHEN** the store answers a `put` with status 403 and an XML body
- **THEN** the program's error names `put`, the object and 403, and holds none of the body

### Requirement: Objects live under the site's prefix

`sitesync-s3` SHALL read and write only objects named `<prefix><name>` in the configured bucket, where `<name>` has the form `<sha256>.<ext>`, and SHALL answer `ok:false`, with no connection, to a request that carries any other name.

#### Scenario: A name shaped like a path

- **WHEN** a `get` request carries the name `../other-site/aaaa…0001.png`
- **THEN** the program answers `ok:false` and starts no `curl`

#### Scenario: Other objects under the prefix

- **WHEN** the bucket holds `recipes/readme.txt` beside the site's objects
- **THEN** a `list` answer leaves it out

### Requirement: The program connects only to the configured endpoint

Every connection `sitesync-s3` causes SHALL be to the host of `SITESYNC_S3_ENDPOINT`, and the program SHALL tell `curl` to follow no redirect.

#### Scenario: A store that redirects

- **WHEN** the endpoint answers a request with a redirect to another host
- **THEN** the program answers `ok:false` and no request reaches the other host

### Requirement: Get writes only the files it was asked for

For a `get` request, `sitesync-s3` SHALL write each object to a temporary file in `dir` and rename it to `dir/<name>`, SHALL refuse a `dir` that is a symbolic link or not an empty folder, and SHALL leave no temporary file behind.

#### Scenario: A download that stops halfway

- **WHEN** the connection ends before an object is complete
- **THEN** `dir` holds no file for that object and the program answers `ok:false`

#### Scenario: A folder that is a link

- **WHEN** `dir` is a symbolic link
- **THEN** the program answers `ok:false` and writes nothing

### Requirement: Put sends each file as it is

For a `put` request, `sitesync-s3` SHALL upload each `dir/<name>` unchanged to `<prefix><name>`, SHALL refuse a `dir` entry that is not a regular file, and SHALL answer `stored` only with the number of uploads the store accepted.

#### Scenario: A store that refuses one upload

- **WHEN** the store accepts one of two uploads
- **THEN** the program answers `ok:false`

### Requirement: The guide gives a Backblaze B2 profile

`docs/media-store.md` SHALL give the endpoint and region settings for a Backblaze B2 bucket, the steps to make an application key limited to that one bucket with rights to list, read and write files and no right to delete, how to keep earlier versions of an object, and a launcher script, outside every repository, that takes the key from the user's secrets tool and starts `sitesync-s3`. It SHALL say that `sitesync-s3` cannot check what a key may reach.

#### Scenario: A reader sets up B2

- **WHEN** a person follows the profile with a bucket named `example-recipes-media`
- **THEN** they end with a `stores` entry whose `program` is the launcher and whose `env` holds no key, and a key the guide told them to limit to that bucket
