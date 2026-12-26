# The media store

A site whose manifest has `media` keeps readers' uploads in object storage instead of git. sitesync never talks to the storage service itself: it starts a store program named in the adapters file, and that program holds the storage key. This guide covers `sitesync-s3`, the store program for S3-compatible object storage, and a profile for Backblaze B2.

**What has been tested so far:**

- `sitesync-s3` has been tested only against a stand-in for `curl` and a local test server that checks each request's signature. It has not been run against Backblaze B2 or any other live service. The B2 profile below comes from Backblaze's documentation, listed under [Sources](#sources), and has not been tried on a real bucket.
- The sitesync side, the manifest's `media` key, the `stores` entry, `pull` with a store, the `sitesync media` commands and `sitesync backup`, is tested against a fake store program that keeps objects in a folder, including a restore from a backup into an empty store. It has not been run with `sitesync-s3` against a live service.

## Keep a site's uploads in a store

Name the store in the manifest. The name is a key of the adapters file's `stores`, never an address:

```json
{
  "site": "recipes",
  "media": {"store": "photos"},
  "collections": {
    "recipes": {
      "kind": "append", "reach": "git",
      "fields": {
        "photo": {"type": "image"},
        "video": {"type": "file", "types": ["mp4"], "max_bytes": 536870912}
      },
      "on": {"claude": "write"}
    }
  }
}
```

With `media`, `pull` writes nothing to `data/files/`, and `check` reports any file there. A row holds the same value as without a store, `<sha256>.<ext>`, and the store holds the file under that name. Before `pull` writes a rows file, it asks the store which of the newly named files it holds, sends the others, and reads every one of them back; it writes the rows only when each file it got back hashes to its name.

A `file` field holds a PDF, MP3, MP4 or WAV file, named in `types`, of at most `max_bytes`, up to 1 GiB. sitesync accepts a file by its leading bytes, not its name, and refuses an image there: an image reaches a site only through an `image` field, whose checks [Security](security.md#uploaded-images) describes. A `file` field is allowed only with `media`, and not in a collection kept on its host or written through a form. A stored file keeps everything its author left in it, such as a PDF's author name; sitesync cannot clean these types. A page offers a `file` value only as a download link, with `site.fileLink(value)`.

The `stores` entry in the adapters file names the store program and its environment, with the same rules as an adapter's entry. A key `<absolute site folder>#<store>` overrides `<store>` for one site. sitesync refuses an entry whose `env` holds a name containing `KEY`, `SECRET`, `TOKEN` or `PASSWORD`: a storage key reaches the program only from a launcher script, as step 6 of the B2 setup below shows.

## The media commands

Each command takes the site folder and the same `--adapters`, `--data` and `--state` options as `pull`. The verified media folder is `<state>/media/`: a copy of each file sitesync accepted or fetched, checked against its name every time it is used.

| Command | What it does |
| --- | --- |
| `sitesync media check` | Asks the store for every name the rows hold, names each one missing and exits 1. Lists objects no row names, without failing. |
| `sitesync media fetch` | Copies each named file the verified media folder lacks into it. `--fresh` reads every named file again and reports each one whose content fails. |
| `sitesync media push` | Sends each named file the store lacks, from the verified media folder or `--from DIR`, and reads it back. `--repair` also reads every stored object and sends again each one whose content fails. |
| `sitesync media import FILE...` | Brings a PDF, MP3, MP4 or WAV file from your disk into the store, and prints the value to put in a row. |
| `sitesync backup --out OUT` | Writes the rows and every upload they name into one folder. See [Back up and restore](data-repository.md#back-up-and-restore). |

No command removes an object from the store.

### Import a large file

An adapter carries an upload on one line of at most 16 MiB, so a file sent by a reader is at most about 8 MiB. A larger file, such as a recipe video, comes from your own disk:

```sh
sitesync media import site/recipes ~/Videos/pie.mp4 \
  --data ~/src/recipes-data/recipes --state ~/.local/state/sitesync/recipes
```

`media import` hashes the file while it reads it and never holds it whole in memory. It accepts the file by its leading bytes among the `file` types the manifest declares, within the largest `max_bytes` of the fields that take that type, stores it, reads it back, and prints its value, such as `<sha256>.mp4`. Put that value in a row in git, such as a row with host `git`.

## Write a store program

A store program serves one store for sitesync. sitesync starts it once per request, writes one JSON line on its standard input, and reads JSON lines from its standard output. The program gets only the environment its `stores` entry gives.

| Request | Answer |
| --- | --- |
| `{"v":1,"op":"describe"}` | `{"ok":true,"versions":[1]}` |
| `stat` with `names` | One `{"object":{"name":…}}` line per name the store holds, then `{"ok":true}` |
| `list` with `cursor` | Object lines, then `{"ok":true,"cursor":…}`, or `{"ok":true}` on the last page |
| `put` with `dir` and `names` | `{"ok":true,"stored":N}`, after storing the file `dir/<name>` for each name |
| `get` with `dir` and `names` | `{"ok":true}`, after writing `dir/<name>` for each name the store holds |

A failed request answers `{"ok":false,"error":…}`. sitesync refuses an answer with an unknown key, a name it did not ask for or that is not `<sha256>.<ext>`, a repeated cursor, a `stored` count that differs from the names sent, or a request for an agent step. sitesync chooses every folder and name. After a `get` it accepts only regular files with the names it asked for, and trusts a file only when its content hashes to its name; nothing the program says about content counts as proof. No request removes or renames an object. For a site with `data`, sitesync saves what the program writes to standard error, and its `error` text, in the state folder and prints neither.

## Set up `sitesync-s3` with Backblaze B2

The steps below use a made-up bucket, `example-recipes-media`, for a site named `recipes`. Every key, id and path in them is made up.

1. Create a private bucket named `example-recipes-media` in the Backblaze web console. B2's S3 endpoints have the form `https://s3.<region>.backblazeb2.com`, such as `https://s3.us-west-004.backblazeb2.com`, and accept only HTTPS; use the one for the region the bucket is in.

2. Keep earlier versions of each object. B2 keeps every version by default ("Keep all versions of the file" in the bucket's lifecycle settings). To bound how long an overwritten version stays, add a lifecycle rule for the prefix `recipes/` with `daysFromHidingToDeleting` set to the number of days you want to be able to recover an object, such as 30. See [Recover an object](#recover-an-object) for how the versions are used.

3. Create an application key limited to this bucket, with only the rights to list, read and write files:

   - Limit it to the one bucket (`bucketIds` holding only this bucket's id; in the web console, "Allow access to buckets" set to the bucket).
   - Give it the capabilities `listFiles`, `readFiles` and `writeFiles`, and not `deleteFiles`. The web console offers "Read and Write", "Read Only" and "Write Only"; to choose the capabilities one by one, create the key with the native API's `b2_create_key`.
   - Optionally, set its file name prefix (`namePrefix`) to `recipes/`, so it reaches only this site's objects.

   Do not use the account's master application key: the S3-compatible API does not accept it.

   **`sitesync-s3` cannot check what a key may reach.** The S3 requests it makes do not report a key's rights, so limiting the key is your step. A key with `deleteFiles` or access to other buckets would still work, and would let anyone who obtains it do more.

4. Store the key ID and the application key in your secrets tool, such as the macOS keychain or a password manager's command-line tool. B2 calls them the application key ID and the application key; the S3 interface calls them the access key ID and the secret access key.

5. Build `sitesync-s3` and copy it outside the repository:

   ```sh
   cargo build --release --locked -p sitesync-s3
   install -m 755 target/release/sitesync-s3 ~/.local/bin/sitesync-s3
   ```

6. Write a launcher, outside every repository, that reads the key from your secrets tool and starts `sitesync-s3`. sitesync refuses a store entry whose `env` holds a name containing `KEY`, `SECRET`, `TOKEN` or `PASSWORD`, so the launcher is the only place the key enters. This one uses the macOS keychain:

   ```sh
   #!/bin/sh
   # ~/.local/bin/example-recipes-media-store
   set -eu
   SITESYNC_S3_ACCESS_KEY_ID=$(security find-generic-password -s example-recipes-b2 -a key-id -w)
   SITESYNC_S3_SECRET_ACCESS_KEY=$(security find-generic-password -s example-recipes-b2 -a app-key -w)
   export SITESYNC_S3_ACCESS_KEY_ID SITESYNC_S3_SECRET_ACCESS_KEY
   exec /home/sam/.local/bin/sitesync-s3
   ```

   Make it executable and writable only by you: `chmod 700 ~/.local/bin/example-recipes-media-store`.

7. Add a `stores` entry to the adapters file. Its `env` names where the objects go and holds no key; `PATH` must find `curl` and the secrets tool:

   ```json
   "stores": {
     "photos": {
       "program": "/home/sam/.local/bin/example-recipes-media-store",
       "env": {
         "PATH": "/usr/bin:/bin",
         "SITESYNC_S3_ENDPOINT": "https://s3.us-west-004.backblazeb2.com",
         "SITESYNC_S3_REGION": "us-west-004",
         "SITESYNC_S3_BUCKET": "example-recipes-media",
         "SITESYNC_S3_PREFIX": "recipes/"
       }
     }
   }
   ```

   `photos` is the name the manifest's `"media": {"store": "photos"}` gives.

## `sitesync-s3` settings

`sitesync-s3` reads its settings from its environment and checks every one before it starts `curl`. An error names the setting and never repeats its value.

| Name | Meaning |
| --- | --- |
| `SITESYNC_S3_ENDPOINT` | The service's address: `https://` and a host, with an optional port. No user, path, query or fragment. Required. |
| `SITESYNC_S3_REGION` | The region requests are signed for. For B2, the `<region>` part of the endpoint. Letters, digits, `.`, `-` and `_`. Required. |
| `SITESYNC_S3_BUCKET` | The bucket. Letters, digits, `.`, `-` and `_`, starting with a letter or digit. Required. |
| `SITESYNC_S3_PREFIX` | The folder the site's objects live in, such as `recipes/`: one or more folder names, each ending in `/`. Default: the site's name and `/`. |
| `SITESYNC_S3_ACCESS_KEY_ID` | The access key ID. Set by the launcher. Required. |
| `SITESYNC_S3_SECRET_ACCESS_KEY` | The secret access key. Set by the launcher. Required. |

## What `sitesync-s3` does

Each object is `<bucket>/<prefix><sha256>.<ext>`, where `<ext>` is one of `png`, `jpg`, `gif`, `webp`, `pdf`, `mp3`, `mp4` and `wav`. The program refuses a request that names anything else, before any connection.

It makes four kinds of S3 request, each with one `curl` run:

| Store request | S3 request | Notes |
| --- | --- | --- |
| `stat` | Head Object, one per name | 200 means the object is there and 404 that it is not. |
| `list` | List Objects V2 under the prefix, 1,000 keys a page | The answer's cursor is the service's continuation token. A key under the prefix that is not a `<sha256>.<ext>` name is left out. |
| `put` | Put Object, one per name | Before any upload, every file must be a regular file whose SHA-256 is the hash in its name. That hash is sent as the signed `x-amz-content-sha256` header, so the signature covers the file's content. |
| `get` | Get Object, one per name | Each object is written to a temporary file in the folder, then renamed. A name the service answers 404 for is skipped. The content is written as sent: sitesync checks each file against its name. |

It sends no request that removes an object.

It runs `curl` this way:

- **The key is on standard input.** `curl` reads a configuration from standard input (`--config -`) holding only the `user` line; no argument holds the key. `-q` comes first, so `curl` reads no `.curlrc`.
- **Requests are signed.** `--aws-sigv4 aws:amz:<region>:s3` signs each request with AWS Signature Version 4, the only signature B2's S3-compatible API accepts. For an upload from a file, `curl` would otherwise sign the payload as `UNSIGNED-PAYLOAD`, so `put` supplies the file's SHA-256 itself. A service that checks that header against the body refuses an upload changed on the way. Whether B2 makes that check has not been tested.
- **Only the configured host is reached.** The bucket is in the path, not the host name. `curl` follows no redirect (`--max-redirs 0`, and no `--location`), speaks only HTTPS (`--proto =https`), and uses no proxy (`--noproxy '*'`). `curl` gets a cleared environment holding only `PATH` and the certificate settings `SSL_CERT_FILE`, `SSL_CERT_DIR` and `CURL_CA_BUNDLE`.
- **Nothing the service says is repeated.** An error names the request, the object and the HTTP status or `curl`'s exit status, such as `put <name>: the store answered HTTP 403`. The program writes nothing to standard error, and drops `curl`'s.
- **Large objects are capped.** `get` asks `curl` to refuse an object over 1 GiB (`--max-filesize`).

## Recover an object

An object can be lost or damaged in the bucket, by a mistake in the console or by another program with write access. sitesync gives two ways back:

- **From a good local copy.** `sitesync media push --repair` reads back every object the rows name and sends again each one whose content does not match its name, from the verified media folder or `--from DIR`.
- **From an earlier version in the bucket.** Uploading a file under a name that already exists adds a new version; the older one is kept and hidden. Downloading by name gives the newest version. In the B2 web console, the version count after a file's name opens its earlier versions, and any of them can be downloaded. To put an earlier version back, download it, check that its SHA-256 equals the hash in its name (`shasum -a 256 FILE`), place it in a folder under that name, and run `sitesync media push --from DIR --repair`.

How long earlier versions stay is the bucket's lifecycle rule: with `daysFromHidingToDeleting` set to 30, a version is deleted 30 days after a newer one replaced it. Without a rule, B2 keeps every version until you delete it. B2 warns that millions of versions of one object slow listing and deletion, so set a rule if anything uploads the same names often.

To erase an object a reader asked to have removed, delete the object and its earlier versions in the console. The key sitesync uses has no right to delete, and sitesync sends no delete request. Deleting a version cannot be undone.

## Sources

- [curl manual: `--aws-sigv4`, `--config`, `--location`, `--max-redirs`, `--proto`, `--user`](https://curl.se/docs/manpage.html)
- [Backblaze: How to Call the Backblaze B2 S3-Compatible API](https://www.backblaze.com/docs/cloud-storage-call-the-s3-compatible-api): endpoint form, HTTPS only, bucket in the path, Version 4 signatures, supported calls.
- [Backblaze: How to Use Backblaze B2 S3-Compatible App Keys](https://www.backblaze.com/docs/cloud-storage-s3-compatible-app-keys): the master key is not supported; which capability allows which S3 request; a prefix-limited key must list with a matching prefix.
- [Backblaze: Application Keys](https://www.backblaze.com/docs/cloud-storage-application-keys): limiting a key to a bucket and a file name prefix, and the web console's types of access.
- [Backblaze: File Versions](https://www.backblaze.com/docs/cloud-storage-file-versions): versions on upload, download by name and by file ID, deleting a version.
- [Backblaze: Lifecycle Rules](https://www.backblaze.com/docs/cloud-storage-lifecycle-rules): `daysFromHidingToDeleting`, keeping all versions by default.
- [AWS: ListObjectsV2](https://docs.aws.amazon.com/AmazonS3/latest/API/API_ListObjectsV2.html): `continuation-token`, `IsTruncated` and `NextContinuationToken`.
