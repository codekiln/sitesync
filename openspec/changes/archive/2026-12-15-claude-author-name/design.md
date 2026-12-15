# Design

## Context

The protocol's pull row carries `author: {id, name}`, and the core maps them to `author_id` and `author_name`, two keys the manifest reserves: no collection may declare a field with either name. The merge keeps them for every host. Today it trims them, refuses a row whose name holds a C0 or C1 control character other than tab, newline and carriage return, drops a name that holds an email address, and sets no length limit. The ChatGPT adapter fills `author.name` from `member_name` when it is at most 200 bytes with no control or bidirectional formatting character, and otherwise gives no name. The Claude adapter fills only `author.id`, and passes every other scalar key of a row in `fields`, skipping a row that holds a non-scalar key.

## Goals / Non-Goals

**Goals:** carry a Claude reader's chosen name to git; keep the author id the only identity; one rule for every author name, whatever its source; no way for a name to cost a row, or a reader's bad name to hold up other readers' rows.

**Non-Goals:** a way for the page to prove a name; a per-collection setting to turn names off; adding names to rows git already holds; showing names on the demo pages; bounding `author_id` and `source_url` in file pulls.

## Decisions

- **Reserved key, not a declared field.** `author_name` already means the author's display name in every rows file and in the protocol, and the manifest refuses it as a field. A declared field would give one key two meanings: a field checked like any text on one host, and an author key the merge treats specially on another. The ChatGPT adapter already supplies a name for every collection. The strongest case for a declared field is an opt-in before names enter git; see Risks. A per-collection opt-out can be added later with the same reserved key.
- **One rule in the SDK, used by the merge and both adapters.** A function in `sitesync_sdk::text` takes a name and returns the trimmed name or nothing. The merge applies it to every row, from every adapter and every rows file, and `check` runs the merge's cleaning again on `data/`, so a bad name in git is reported. The adapters apply it too, so the rows they answer already hold what git will.
- **Drop the name, keep the row.** All three reviews of this change found that refusing the row lets a name cost the row: on a `state` collection a refused row in a complete read removes the reader's earlier row from git, and a non-text name skipped in the adapter makes the read incomplete, so one reader could stop every reader's `state` rows from updating. ChatGPT names come from the account, not the row, so a refused row there would lock a member out until they renamed their account. A name is optional display text, so dropping it loses nothing the row needs. This differs from a field over its `max`, which the merge refuses (see #64), because a field is the row's content.
- **Order and limits.** Trim first, with the same trimming as fields. Then drop the name when it is over 100 code points, before any other scan, so a long hostile name costs little; then when it holds any `char::is_control` character (which includes tab, newline and carriage return), a character `text::bidi_control` names, U+2028, U+2029, or the invisible U+200B, U+2060 and U+FEFF; then when it holds an email address. Because every check drops, the order changes only the cost, never the result. U+200C and U+200D stay allowed, since some scripts and emoji need them.
- **Markup stays text.** The JSON writer escapes `<`, `>` and `&`, and pages show a name as text, as `site/shared/sitesync.js` does. The merge does not strip markup, as it does not for fields.
- **The Claude adapter removes author keys first.** It takes `author_name`, `author_id` and `author` out of a row before it checks the row's fields, so an author claim of any type never becomes a field and never makes the adapter skip the row. A row on the artifact is a flat object; `author_name` sits beside `id` and `created_at`.

## Risks / Trade-offs

- [Any reader can type another reader's name] → the name is display text; `author_id` stays the identity, the docs say so, and a test shows a row claiming another reader's name and id keeps its own author id.
- [A reader can attach a name to rows in a collection whose page never asks for one, such as a real person's name] → accepted; pulled rows reach the default branch only through a reviewed pull request, and the docs say that a name is published in git and on every copy.
- [A name is dropped without a line in `pull`'s output] → the merge has no channel for notes on a kept row; the row itself is kept, and the docs describe the rule.
- [A rows file in git with a longer or multi-line name now fails `check`] → no such row exists in the demo data; the docs say to remove the name in git.
- [Rows git already holds stay without a name] → an `append` pull never changes a row git holds; the docs say so.
