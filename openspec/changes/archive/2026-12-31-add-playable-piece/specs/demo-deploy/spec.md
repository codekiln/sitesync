# Spec Delta

## ADDED Requirements

### Requirement: A playable piece arrives whole on every copy

A demo with a playable piece SHALL have, for each copy its manifest lists, a build that holds every file the piece loads, byte for byte as committed, and that fits the limits the copy's adapter reports. `mise run ci` SHALL build each copy and check it.

#### Scenario: Each copy's build holds the piece's files

- **WHEN** CI builds the Pages, Claude and ChatGPT copies of `site/piece`
- **THEN** each build holds the piece's script modules, stylesheet, image and sounds, each identical to the committed file

#### Scenario: A build that its host cannot serve fails CI

- **WHEN** a copy's build holds a file of a type its adapter's `describe` does not list
- **THEN** the check fails and names the file and the copy

### Requirement: The piece plays from each copy's build

CI SHALL serve each copy's build the way its host serves it, open the piece in a headless browser that reaches only this machine, and play it to its end. The check SHALL fail when a file the piece asks for does not load, the image or a sound does not decode, or the page reports an error.

#### Scenario: Playing the piece on the Claude copy

- **WHEN** the Claude build is served at exact paths below a prefix, with `index.html` inside the artifact host's page skeleton, and the test plays the piece
- **THEN** the boat passes the lock, the image and both sounds decoded, and every request the page made was answered with its file

#### Scenario: A missing module fails the check

- **WHEN** a build lacks one of the piece's script modules
- **THEN** the check fails and names the file that did not load

### Requirement: The piece's binary files are made in the repository

The piece's image and sounds SHALL be written by a generator in the repository from code alone, and CI SHALL fail when a committed file differs from what the generator writes.

#### Scenario: An edited sound fails the check

- **WHEN** a committed WAV file differs from the generator's output
- **THEN** the assets check fails and names the file
