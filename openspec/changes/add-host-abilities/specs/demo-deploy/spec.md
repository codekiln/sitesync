# Spec Delta

## ADDED Requirements

### Requirement: The coach demo shows every way a feature answers

The demo `site/coach/` SHALL be a negotiation-practice chat about a made-up used-bicycle sale, with features `coach` (`ai`), `read-aloud` (`speech`) and `speak-reply` (`dictation`) and a `tips` collection. On the claude copy it SHALL use all three features; on the pages and chatgpt copies `coach` SHALL link to the claude copy and the other two SHALL be `none`.

#### Scenario: The coach on a Claude artifact

- **WHEN** a reader opens the claude copy, clicks Start, accepts the consent prompt and sends an offer
- **THEN** the seller's reply appears as text, and the reader can have it read aloud

#### Scenario: The coach on GitHub Pages

- **WHEN** a reader opens the pages copy
- **THEN** the chat shows the manifest's reason and a link to the claude copy, the speaker and microphone controls are absent, and `sitesync check site/coach --adapters` passes

#### Scenario: Consent declined on the claude copy

- **WHEN** the reader declines the consent prompt
- **THEN** the chat shows the runtime fallback and the scripted practice the demo carries in its own files

### Requirement: The coach tells readers who runs the model

Before the first message, the coach page SHALL say which host's model answers, that the conversation goes to that host and is not saved by the site, and, on a copy whose route uses the Site owner's key, that the owner pays for each message.

#### Scenario: The claude copy

- **WHEN** a reader opens the claude copy
- **THEN** the page says Claude answers as the reader and the site stores no conversation

### Requirement: The demo's sample data is made up

The coach scenario, its seller, its prices and every row in `site/coach/data/` SHALL be invented for the demo and name no real person, shop or product.

#### Scenario: Reviewing the demo's files

- **WHEN** someone reads `site/coach/`
- **THEN** every name in it is a made-up name and the identity scan passes
