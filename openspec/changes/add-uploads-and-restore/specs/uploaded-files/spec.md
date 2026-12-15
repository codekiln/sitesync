## Purpose

Bring images that readers upload on a host into git as files named by their hash, accepting only a short list of still image types, so git stays the record and an upload cannot carry script, a location or an oversized payload into the site.

## ADDED Requirements

### Requirement: An image field holds a file name the core computes

The manifest SHALL accept a field of type `image` with an optional `max_bytes` from 1 to 4,194,304, defaulting to 2,097,152. In git, an `image` value SHALL be `<sha256>.<ext>`: 64 lowercase hexadecimal digits and one of `png`, `jpg`, `gif` or `webp`, naming a file in the site's `data/files/` folder. The core SHALL compute the name from the stored bytes and SHALL never take it from an adapter.

#### Scenario: A declared image field

- **WHEN** a collection declares `"photo": {"type": "image", "max_bytes": 1048576}`
- **THEN** `check` accepts the manifest

#### Scenario: A size above the cap

- **WHEN** a field declares `"type": "image", "max_bytes": 8388608`
- **THEN** `check` refuses the manifest and names the field

### Requirement: Bytes are accepted by their leading signature

The core SHALL accept an uploaded file only when its first bytes are the signature of PNG, JPEG, GIF (87a or 89a) or WebP (a RIFF header with the `WEBP` form type), SHALL choose the extension from that signature alone, and SHALL refuse every other file, SVG included, whatever type the host or the row reports.

#### Scenario: An SVG named as a PNG

- **WHEN** a pulled file's bytes begin with `<svg` and the host reports its type as `image/png`
- **THEN** the core refuses the file, skips the row that points to it, and writes no file

#### Scenario: A JPEG the host calls a GIF

- **WHEN** a pulled file's bytes begin with the JPEG signature and the host reports `image/gif`
- **THEN** the core writes it with the extension `jpg`

### Requirement: Only still images within the size caps

The core SHALL refuse a file larger than its field's `max_bytes`, measured on the bytes as sent; an animated image (PNG with `acTL`, WebP with the animation flag or an `ANIM` chunk, GIF with more than one image); a width or height outside 1 to 8,192 pixels, or more than 25,000,000 pixels, in any header, frame or start-of-frame marker; a JPEG with a height of 0 or more than one start-of-frame marker; and a file with more than 10,000 segments or chunks.

#### Scenario: A small file that declares a huge image

- **WHEN** a 2 KiB PNG's header declares 100,000 by 100,000 pixels
- **THEN** the core refuses the file and skips its row

#### Scenario: A GIF whose frame is larger than its screen

- **WHEN** a GIF's logical screen is 1 by 1 and its image descriptor declares 65,535 by 65,535
- **THEN** the core refuses the file

#### Scenario: An animated GIF

- **WHEN** a GIF holds two image descriptors
- **THEN** the core refuses the file

#### Scenario: A file one byte over the cap

- **WHEN** a field's `max_bytes` is 1,048,576 and a pulled file is 1,048,577 bytes as sent
- **THEN** the core refuses the file and skips its row

### Requirement: Only display data is kept

Before hashing, the core SHALL rebuild each file from the display parts listed for its type, SHALL drop every other part and every byte after the end marker or the RIFF size, and SHALL refuse a file it cannot walk to its end. The name SHALL be the SHA-256 of the rebuilt bytes.

#### Scenario: Place names in IPTC

- **WHEN** a pulled JPEG holds an APP13 segment
- **THEN** the written file holds no APP13 segment

#### Scenario: A video after the image

- **WHEN** a pulled JPEG has bytes after its end marker
- **THEN** the written file ends at the end marker

#### Scenario: A PNG chunk that runs past the end

- **WHEN** a PNG chunk's length points past the end of the file
- **THEN** the core refuses the file

#### Scenario: XMP in a GIF

- **WHEN** a pulled GIF holds an application extension with XMP
- **THEN** the written file holds no application extension

### Requirement: The display parts of a JPEG

A JPEG's display parts SHALL be its start and end markers, APP0, APP2 holding an ICC profile, APP14, quantization and Huffman tables, restart interval, one baseline, extended or progressive start of frame, and the scan data.

#### Scenario: A second picture in APP2

- **WHEN** a pulled JPEG holds an APP2 multi-picture segment
- **THEN** the written file holds no multi-picture segment

### Requirement: The display parts of a PNG

A PNG's display parts SHALL be `IHDR`, `PLTE`, `IDAT`, `IEND`, `tRNS`, `gAMA`, `cHRM`, `sRGB`, `iCCP`, `sBIT`, `bKGD` and `pHYs`.

#### Scenario: Text and private chunks

- **WHEN** a pulled PNG holds `tEXt`, `tIME` and a private chunk
- **THEN** the written file holds none of them

### Requirement: The display parts of a WebP

A WebP's display parts SHALL be `VP8 `, `VP8L`, `VP8X` with its metadata flags cleared, `ALPH` and `ICCP`, and the core SHALL rewrite the RIFF size to match.

#### Scenario: A WebP with Exif

- **WHEN** a pulled WebP holds an `EXIF` chunk and its `VP8X` flags say so
- **THEN** the written file holds no `EXIF` chunk, its `VP8X` flag is cleared, and its RIFF size matches its length

### Requirement: The display parts of a GIF

A GIF's display parts SHALL be its header, screen descriptor, colour tables, graphic control extension, image descriptor, image data and trailer.

#### Scenario: A plain text extension

- **WHEN** a pulled GIF holds a plain text extension
- **THEN** the written file holds none

### Requirement: A JPEG keeps its orientation

When a JPEG's Exif holds an orientation other than 1, the core SHALL write an APP1 segment holding only that orientation.

#### Scenario: A phone photo with a location

- **WHEN** a pulled JPEG holds an APP1 Exif segment with GPS coordinates and orientation 6
- **THEN** the written file holds an APP1 with orientation 6 and no other Exif value, and its name is the hash of the written bytes

### Requirement: Files are written only under data/files

The core SHALL write uploaded files only as `data/files/<sha256>.<ext>` inside the site, SHALL refuse a symbolic link at any folder from the site's root to the file, SHALL write each file to a new temporary file in `data/files/` and rename it into place, and SHALL exit 2 and write nothing when an existing entry with the same name is not a regular file or its bytes differ.

#### Scenario: The data folder is a symbolic link

- **WHEN** `data` is a symbolic link to a folder outside the site
- **THEN** `pull` exits 2 and writes no file and no row

#### Scenario: An existing file with other bytes

- **WHEN** `data/files/<hash>.png` exists and its bytes do not hash to `<hash>`
- **THEN** `pull` exits 2 and writes nothing

### Requirement: check applies every acceptance rule

`check` SHALL report a symbolic link on the way to or inside `data/files/`; any entry there that is not a file named `<sha256>.<ext>`; a file whose bytes do not hash to its name, whose signature does not match its extension, that breaks a rule above, that is larger than the smallest `max_bytes` of the fields naming it, or that cleaning would change; an `image` value without the `<sha256>.<ext>` form or whose file is missing; and a file no row names. Each SHALL make `check` exit 1.

#### Scenario: A hand-committed photo with a location

- **WHEN** a correctly named JPEG in `data/files/` holds GPS Exif
- **THEN** `check` reports that cleaning would change it and exits 1

#### Scenario: A file edited by hand

- **WHEN** a file in `data/files/` is changed after it was written
- **THEN** `check` reports that its bytes do not match its name and exits 1

#### Scenario: A file no row names

- **WHEN** `data/files/` holds a valid file that no `image` value names
- **THEN** `check` reports it and exits 1

### Requirement: A page shows an image only from the site or its host

`site/shared/sitesync.js` SHALL turn an `image` value matching `^[0-9a-f]{64}\.(png|jpg|gif|webp)$` into `files/<value>` relative to the page, SHALL resolve any other value of a row the host holds only through the host's own asset lookup, SHALL show the result only as an `img` source, and SHALL show nothing for a value that is an address or holds a `/` or `:`.

#### Scenario: A row whose image is an address

- **WHEN** a live row's `photo` value is `https://example.test/track.png`
- **THEN** the page loads nothing for it and shows no image
