# media-store Specification

## Purpose

Keep the files readers upload in object storage, each under the hash-named value its row holds, so no upload enters git, through a store program the user chooses that holds the storage credential. A row names a file only after the store has returned the same content.

## Requirements

### Requirement: The manifest names a media store

The manifest SHALL accept an optional top-level `media` object with exactly one key, `store`, a name that keeps the manifest's name rule. The parser SHALL refuse any other key under `media`.

#### Scenario: A declared store

- **WHEN** a manifest holds `"media": {"store": "photos"}`
- **THEN** `check` accepts the manifest

#### Scenario: A bucket address in the manifest

- **WHEN** a manifest holds `"media": {"store": "photos", "bucket": "example-recipes-media"}`
- **THEN** `check` refuses the manifest and names the unknown key `bucket`

### Requirement: A site with a media store keeps no upload in git

For a site whose manifest has `media`, `pull` SHALL write no file to `data/files/`, and `check` SHALL report every entry in a `data/files/` folder and exit 1. An upload's value in such a site SHALL be `<sha256>.<ext>`, the same form as in a site without `media`, and the stored object SHALL have that name.

#### Scenario: A photo committed by hand

- **WHEN** a site has `media` and `data/files/aaaa…0001.png` exists
- **THEN** `check` reports the file and exits 1

#### Scenario: A pulled photo

- **WHEN** a pull brings one new photo into a site with `media`
- **THEN** the row holds `<sha256>.png`, the store holds an object of that name, and `git status` shows only the rows file

### Requirement: A file field holds a binary file that is not an image

The manifest SHALL accept a field of type `file` with `types`, a list of one or more of `pdf`, `mp3`, `mp4` and `wav`, and an optional `max_bytes` from 1 to 1,073,741,824 that defaults to 2,097,152. The parser SHALL refuse a `file` field in a site without `media`, in a collection whose `reach` is `host`, and in a collection a copy reaches through a form.

#### Scenario: A declared file field

- **WHEN** a site with `media` declares `"sheet": {"type": "file", "types": ["pdf"]}`
- **THEN** `check` accepts the manifest

#### Scenario: A file field without a media store

- **WHEN** a site without `media` declares a `file` field
- **THEN** `check` refuses the manifest and says a `file` field needs `media`

#### Scenario: A type outside the list

- **WHEN** a field declares `"types": ["svg"]`
- **THEN** `check` refuses the manifest and names the type

### Requirement: A file is accepted by its leading signature

For a `file` field, the core SHALL accept an upload only when its leading signature is one of the field's `types` and it is no larger than `max_bytes`, SHALL take the extension from the signature alone, and SHALL store the file as sent under the SHA-256 of its content. It SHALL skip the row of any other upload and say why.

#### Scenario: A PDF the host calls a picture

- **WHEN** an upload begins with the PDF signature and the host reports `image/png`
- **THEN** the row's value is `<sha256>.pdf`

#### Scenario: An HTML page named as a PDF

- **WHEN** an upload for a field with `types` `["pdf"]` begins with `<html`
- **THEN** the core refuses it, skips its row, and stores nothing

### Requirement: An image reaches a site only through an image field

A `file` field SHALL refuse an upload with the leading signature of a PNG, JPEG, GIF or WebP file, and SHALL say to use an `image` field. The rules for an `image` field SHALL be the same in a site with `media` as in a site without it.

#### Scenario: A photo sent to a file field

- **WHEN** an upload for a `file` field begins with the JPEG signature
- **THEN** the core refuses it and skips its row

#### Scenario: A phone photo in a site with a store

- **WHEN** a JPEG with GPS Exif is pulled for an `image` field of a site with `media`
- **THEN** the stored object holds no GPS value, and its name is the hash of the rebuilt file

### Requirement: A page offers a file only as a download

`site/shared/sitesync.js` SHALL turn a `file` value of the form `<sha256>.<ext>` only into a download link to `files/<value>`, SHALL build no element that shows or plays it in the page, and SHALL build nothing for any other value.

#### Scenario: A PDF in a row

- **WHEN** a row's `sheet` is `<sha256>.pdf`
- **THEN** the page shows a link with the `download` attribute and no embedded viewer

#### Scenario: A file value that is an address

- **WHEN** a live row's `sheet` is `https://example.test/sheet.pdf`
- **THEN** the page builds no link for it

### Requirement: The adapters file chooses the store program

The adapters file SHALL accept `stores`, an object of store names, each with `program` and `env`, and a key `<absolute site folder>#<store>` that overrides `<store>` for that site. The core SHALL start a store program only from that entry, under every rule it applies to an adapter's program, file and environment. A command that needs a store the file lacks SHALL exit 2 before it starts any program.

#### Scenario: A manifest cannot choose a store program

- **WHEN** a file in the site's or the data repository names a program for the store `photos`
- **THEN** the core ignores it and uses only the adapters file

#### Scenario: No entry for the store

- **WHEN** the manifest names the store `photos`, the adapters file has no `photos` under `stores`, and `pull` runs
- **THEN** `pull` exits 2 and starts no adapter and no store program

#### Scenario: Check with adapters

- **WHEN** `check --adapters` runs for a site whose store has no entry
- **THEN** `check` reports the store and exits 1

#### Scenario: Environment is cleared

- **WHEN** a store's entry gives `{"PATH": "/usr/bin"}` and the user's shell has `AWS_SECRET_ACCESS_KEY` set
- **THEN** the store program does not see `AWS_SECRET_ACCESS_KEY`

### Requirement: The core holds no storage credential

The core SHALL refuse an adapters file with a store entry whose `env` has a name containing `KEY`, `SECRET`, `TOKEN` or `PASSWORD` in any letter case. It SHALL write no value from a store entry's `env` to a plan, a work order, a record, a rows file, the export, a backup or its own output, and SHALL send none in a request.

#### Scenario: A key in the adapters file

- **WHEN** a store entry's `env` holds `SITESYNC_S3_SECRET_ACCESS_KEY`
- **THEN** the core refuses the adapters file, names the entry and the name, prints no value, and exits 2

#### Scenario: A launcher supplies the key

- **WHEN** a store entry's `program` is a script that sets the key from the user's secrets tool and starts the store program, and its `env` holds only the endpoint, region, bucket and prefix
- **THEN** the core accepts the entry and the store requests succeed

#### Scenario: A pull that stops for an agent

- **WHEN** a pull for a site with a store stops with a work order
- **THEN** no file under the state folder holds a value from the store entry's `env`

### Requirement: Store answers are checked strictly

The core SHALL apply to a store program's answer every check it applies to an adapter's, and SHALL also refuse an answer that asks for an agent step, holds a key the store requests do not define, or names an object outside the form `<sha256>.<ext>` with an extension the manifest's field types allow. No store answer SHALL have a key for an address.

#### Scenario: An answer with a signed link

- **WHEN** a `stat` answer holds `{"object":{"name":"aaaa…0001.png","url":"https://example.test/x?sig=1"}}`
- **THEN** the core reports the unknown key `url`, writes nothing, and exits 2

#### Scenario: A store that asks for an agent

- **WHEN** a store program answers `put` with `needs`
- **THEN** the core refuses the answer and exits 2

#### Scenario: An object named like a path

- **WHEN** a `list` answer holds the name `../../.git/config`
- **THEN** the core refuses the answer and exits 2

### Requirement: A store program describes itself

The core SHALL send `{"v":1,"op":"describe"}` to a store program before any other request and SHALL refuse a program whose answer does not list protocol version 1.

#### Scenario: A program for another version

- **WHEN** a store program answers `{"ok":true,"versions":[2]}`
- **THEN** the command exits 2 and sends no other request

### Requirement: Stat and list report what the store holds

A `stat` request SHALL carry `site`, `store` and at most 1,000 names, and its answer SHALL hold one `{"object":{"name":…}}` line for each named object the store holds and no other name. A `list` request SHALL carry a cursor, and its answer SHALL hold object lines and a last line with the next cursor or none. The core SHALL refuse a repeated cursor, more than 1,000 pages, and a `stat` line for a name it did not ask for.

#### Scenario: One of two names is stored

- **WHEN** the core asks `stat` for two names and the store holds one
- **THEN** the answer holds one object line and `{"ok":true}`

#### Scenario: A name that was not asked for

- **WHEN** a `stat` answer holds a name the request did not carry
- **THEN** the core refuses the answer and exits 2

#### Scenario: A list that loops

- **WHEN** a `list` answer returns the same cursor twice
- **THEN** the core stops and exits 2

### Requirement: Put sends files from a folder the core made

A `put` request SHALL carry `dir`, the absolute path of a folder the core created under the state folder, and names. The folder SHALL hold exactly one regular file per name, `dir/<name>`, each already checked against its name. The answer SHALL be `{"ok":true,"stored":N}` with N the number of names, or `ok:false`.

#### Scenario: Two new photos

- **WHEN** a pull has two accepted photos the store lacks
- **THEN** the `put` request names both, and `dir` holds those two files and nothing else

#### Scenario: A count that does not match

- **WHEN** the core sends 2 names and the program answers `{"ok":true,"stored":1}`
- **THEN** the core treats the put as failed and exits 2

### Requirement: Get writes into a folder the core made

A `get` request SHALL carry `dir`, the absolute path of an empty folder the core created, and names. After the answer, the core SHALL refuse the folder, and use no file from it, when it holds a symbolic link, an entry that is not a regular file, or a file whose name was not asked for.

#### Scenario: A link in the folder

- **WHEN** after a `get` the folder holds a symbolic link named as a requested object
- **THEN** the core uses no file from the folder and exits 2

#### Scenario: A file that was not asked for

- **WHEN** after a `get` the folder holds `extra.png`
- **THEN** the core uses no file from the folder and exits 2

### Requirement: A fetched file is trusted only by its hash

The core SHALL accept a file a store returned only when the SHA-256 of its content equals the hash in its name and the file passes every rule for an upload of its type. It SHALL compute the hash while reading the file, without holding the whole file in memory, and SHALL never take a size, a checksum or any other statement in a store's answer as proof of content.

#### Scenario: An object with other content of the same size

- **WHEN** the store returns, for `aaaa…0001.png`, a file of the expected size whose content hashes to another value
- **THEN** the core refuses the file and names the object

#### Scenario: A stored picture that carries a script

- **WHEN** the store returns an SVG under a name ending `.png`
- **THEN** the core refuses the file

### Requirement: A row is written only after its file is read back

For a site with `media`, before `pull` writes any rows file it SHALL, for every file the merged rows newly name, ask the store whether it holds the name, `put` each one it lacks, and then `get` every one of them and require the hash in its name. It SHALL write no rows file and exit 2 when any of those steps fails.

#### Scenario: The store cannot be reached

- **WHEN** the store program answers `ok:false` to `put`
- **THEN** `pull` exits 2 and no rows file changes

#### Scenario: A put that reports success and stores nothing

- **WHEN** the program answers `stored` with the right count and the `get` returns no file for a name
- **THEN** `pull` exits 2, names the object, and no rows file changes

#### Scenario: An object already there with the wrong content

- **WHEN** the store already holds the new photo's name with other content of the same size
- **THEN** `pull` sends no `put` for it, the `get` fails the hash, and `pull` exits 2 with no rows file changed

#### Scenario: Two rows share one upload

- **WHEN** two new rows name the same photo
- **THEN** one object is stored and read back, and both rows are written

### Requirement: A value that already names a file needs the file in the store

For a site with `media`, `pull` SHALL keep a pulled value of the form `<sha256>.<ext>` only when a row in the data folder already names it or the store returns that object with the hash in its name, and SHALL otherwise skip the row.

#### Scenario: A restored row comes back in a pull

- **WHEN** a pulled row's `photo` is a name that a row in git already holds
- **THEN** `pull` keeps the value and asks the store for nothing

#### Scenario: A name the store lacks

- **WHEN** a pulled row's `photo` is a well-formed name that no row in git holds and the store lacks
- **THEN** `pull` skips the row and names the missing object

### Requirement: No request removes an object

The store requests SHALL be `describe`, `stat`, `list`, `put` and `get`, and the core SHALL send no request that removes or renames an object. A row's removal SHALL leave its object in the store.

#### Scenario: A photo row removed from a state collection

- **WHEN** a complete read no longer holds a `photos` row and no other row names its file
- **THEN** `pull` removes the row, sends the store no request about the file, and `media check` lists the object as one no row names

### Requirement: The verified media folder holds only checked files

The core SHALL keep accepted uploads and fetched files in `<state>/media/`, or `SITE/.sitesync/media/` for a site without a state folder, each named `<sha256>.<ext>`, and SHALL use a file from it only after checking the file's hash against its name in the same run.

#### Scenario: A file changed in the folder

- **WHEN** a file in the verified media folder was edited after it was written
- **THEN** `export`, `backup` and `media push` refuse the file and name it

### Requirement: Media check compares the rows with the store

`sitesync media check` SHALL ask the store for every upload name the site's rows hold, SHALL report each one the store lacks and exit 1, and SHALL list each stored object no row names without failing.

#### Scenario: A missing object

- **WHEN** a row names `aaaa…0001.png` and the store does not hold it
- **THEN** `media check` names the object and exits 1

#### Scenario: Only objects no row names

- **WHEN** every named object is stored and the store holds two more
- **THEN** `media check` lists the two and exits 0

### Requirement: Media fetch fills the verified media folder

`sitesync media fetch` SHALL fetch every named file the verified media folder lacks and keep each only when it passes the hash and type rules. With `--fresh` it SHALL fetch every named file again. It SHALL exit 1 and name each object that is missing or fails.

#### Scenario: A second fetch

- **WHEN** `media fetch` runs twice and nothing changed
- **THEN** the second run sends no `get`

#### Scenario: An object damaged in the store

- **WHEN** an object's content was changed in the bucket and `media fetch --fresh` runs
- **THEN** the command names the object, keeps no file for it, and exits 1

### Requirement: A large file is imported from the owner's disk

`sitesync media import FILE...` SHALL, for each file, hash it while reading, accept it only by a leading signature among the `file` types the manifest declares and within the largest `max_bytes` of those fields, copy it into the verified media folder as `<sha256>.<ext>`, store it and read it back as `pull` does, and print its value. It SHALL refuse a file with an image signature, a symbolic link and anything that is not a regular file.

#### Scenario: A video larger than a pull can carry

- **WHEN** `media import intro.mp4` runs with a 300 MiB MP4 and a `file` field whose `types` hold `mp4` and whose `max_bytes` is 536,870,912
- **THEN** the store holds the object, the read-back hash equals its name, and the command prints `<sha256>.mp4`

#### Scenario: A photo given to import

- **WHEN** `media import photo.jpg` runs
- **THEN** the command refuses the file, says an image arrives through an `image` field, and stores nothing

#### Scenario: A large upload through an adapter

- **WHEN** a pull answer's file line carries more than 8,388,608 bytes for a `file` field
- **THEN** `pull` skips the row, whatever the field's `max_bytes`

### Requirement: Media push fills and repairs a store

`sitesync media push` SHALL send each named file the store lacks, from the verified media folder or from `--from DIR`, only after the file passes the hash and type rules, and SHALL read each one back as `pull` does. With `--repair` it SHALL also fetch every named object the store holds and send again each one whose content fails. It SHALL exit 1 and name each file it has no good source for.

#### Scenario: Images moved out of git

- **WHEN** a site gains `media` and `media push --from SITE/data/files` runs
- **THEN** the store holds every file the rows name, and `media check` exits 0

#### Scenario: An empty bucket

- **WHEN** the store holds nothing and `media push` runs with a full verified media folder
- **THEN** every named file is stored and read back

#### Scenario: A source file that does not match its name

- **WHEN** `--from DIR` holds `aaaa…0001.png` with content that hashes to another value
- **THEN** the file is not sent, and the command names it and exits 1

#### Scenario: A damaged object

- **WHEN** an object has other content of the same size and `media push --repair` runs with a good local file
- **THEN** the object is sent again, read back with the right hash, and the command exits 0

#### Scenario: A push without repair

- **WHEN** an object has other content of the same size and `media push` runs without `--repair`
- **THEN** the command sends no `put` for it
