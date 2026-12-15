# Design

## Context

`publish.rs` builds the `package_site` call with `checkout` set to `<dir>.site` and, in `packaged`, compares the result's `checkout_path` with that string before it digests the folder and reads its `HEAD`. The Sites helper's `selectCheckout()` moves to `<cwd>/.sites-checkout` when the folder it runs in has no `.git` and no other entries; it builds that folder in a temporary `.sites-checkout-XXXXXX` folder and renames it.

## Goals / Non-Goals

**Goals:**

- Accept exactly two checkout locations and check the one the result names.
- Refuse a location that a symbolic link or a leftover could redirect.

**Non-Goals:**

- Changing the call's arguments or the `checkout` folder name.
- Running or imitating the helper in tests; tests build fake folders.

## Decisions

- **Compare strings, then inspect the file system.** The adapter compares the reported path, with trailing slashes removed, to `checkout` and to `checkout + "/.sites-checkout"`. String comparison rejects `..`, other folders and other spellings without resolving anything. Canonicalizing the path was rejected because it would follow symbolic links.
- **The outer folder must hold only `.sites-checkout`.** The helper uses `.sites-checkout` only when the folder was empty, so any other entry, including a `.sites-checkout-*` leftover or a `.git`, means the folder is not what the agent was told to make. The leftover gets its own message because it is the likely case.
- **Use `symlink_metadata` for both folders.** The named `checkout` and `.sites-checkout` must be real directories; the existing walk already refuses symbolic links inside them.

## Risks / Trade-offs

- [A later helper version picks another folder name] → The adapter refuses it with a clear message, and the docs name both accepted folders.
