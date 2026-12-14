---
name: assess-readme-purpose
description: Evaluate whether README.md gives a first-time visitor the information needed to understand, trust, build, and try sitesync, with links to focused details. Use after changing the README or when asked whether it serves its purpose.
targets: ["agentsskills", "claudecode", "codexcli"]
license: MIT
---

# Assess README purpose

Evaluate the root `README.md` as a first-time visitor's path from discovery to first use. Report findings; do not edit the file unless the user separately asks for changes.

## Procedure

1. Read `README.md` with line numbers.
2. Check each question against repository evidence rather than expectation:
   - What does sitesync do, and what problem does it solve?
   - Who is it for?
   - Why would someone choose sitesync's approach: data in git, one manifest, hosts as replaceable adapters, zero crates in the core?
   - What is the project's maturity? Which parts of the design work today, and which are not built yet?
   - Where can a reader verify continuous integration, the dependency rule, the license, and the security model?
   - Does the README show one concise, copyable way to build the CLI?
   - Can a reader run `sitesync check` on a demo site from a checkout, understand the shown result, and substitute their own site?
   - Is the quick path designed to finish in under five minutes? If the text alone cannot establish timing, record uncertainty and request execution evidence.
   - Can a reader find the demo site, focused docs for the manifest and row format, and contribution guidance?
3. Check the order. Purpose, audience, value, status, building, and first use must precede reference, development, and historical detail.
4. Apply progressive disclosure. A concise build-and-run example plus descriptive links to the focused docs is complete. Reference detail in the README is premature. Deferred information with no findable path is missing information.
5. Verify commands, claims, and links against repository files and current release evidence when available. State uncertainty when verification is unavailable.

## Output

Use this structure:

```text
Verdict: PASS | FAIL

Problems
- README.md:<line or heading> — <visitor question>: <missing, misplaced, or unsupported information>. <effect on the visitor>. <required correction direction>.

Suggestions
- README.md:<line or heading> — <optional improvement>.

Uncertainty
- <claim or timing that available evidence cannot establish>.
```

Write `None.` under an empty section. `PASS` means there are no unresolved problems; suggestions do not cause failure. Do not use a numeric score.

## Examples

Incomplete entry point:

> sitesync is written in Rust with no crates.

Expected findings: purpose, audience, value, and reason to choose sitesync remain unanswered. Implementation information appears before visitor questions.

Excessive reference section:

> Every manifest key, every row key and every refusal rule, before the first command.

Expected finding: organization and progressive disclosure. Keep one first-use example in the README and link to focused docs for the reference.

Complete first-use path:

> Build with `cargo build --release`, then run `./target/release/sitesync check site/chat`. For the manifest format, see the manifest guide in `docs/manifest.md`.

Expected result: the first-use structure passes if the commands work, the linked doc covers the manifest, and nearby text explains the result and how to check another site.
