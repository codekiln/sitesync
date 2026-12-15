# Design

## Context

See proposal.md for why. Today `apply` (`crates/sitesync-sdk/src/publish.rs`) runs each step in three phases:

1. `Phase::Status`: ask the adapter for `status`. If the copy shows the planned `to`, write the record and go to the next step. If the step is `record`, refuse. If the copy shows something other than the plan's `from`, refuse.
2. `Phase::Publish`: send `publish` with `dir`, `digest` and `from`.
3. `Phase::After`: ask for `status` again and write the record only when the copy shows `to`.

The Claude and ChatGPT adapters already read the copy at the start of `publish` and refuse when it does not show `from`. The GitHub Pages adapter checks `from` against the branch too, but `docs/adapters.md` says only that a host that can update conditionally "should" use `from`, so the core cannot assume every adapter does.

When `resume` finds a write call with no saved result, `apply_resume` restarts the step at `Phase::Status`, so the core learns from the host whether the write took place.

## Goals / Non-Goals

**Goals:**

- One read of the copy before the first write of a publish through the Claude or ChatGPT adapter.
- A copy changed after the plan is still refused before any write.
- No change in behavior for an adapter that does not opt in, including the GitHub Pages adapter and adapters written by others.

**Non-Goals:**

- Removing the `status` read after a publish. It is what lets the core write a record only for a digest the host shows.
- Changing the GitHub Pages adapter. It could opt in later in its own change.
- Making the ChatGPT Sites save conditional. The window between the adapter's read and its write is unchanged.

## Decisions

### Decision: The adapter opts in through `describe`; the core does not skip the read for every adapter

The issue lists two fixes. The first, skipping `apply`'s read before every publish, depends on every adapter checking `from`, and the protocol does not require that: an adapter that ignores `from` would then overwrite a copy changed after the plan with no check at all. The second, letting `describe` say that `publish` checks `from`, keeps the core's check for any adapter that does not promise to check, so the change cannot weaken an adapter the core does not know.

`describe` gets an optional boolean, `checks_from`. A missing key means `false`, so older adapters are unchanged. Any other value than `true` or `false` is refused, like every other malformed answer.

Trust: an adapter is the user's own choice of program and already does every write, so a lying adapter could overwrite a copy whatever the core checked a few seconds earlier. The declaration gives an adapter no power it did not have.

### Decision: The promise includes "write nothing when the copy already shows `digest`"

`apply`'s status read also makes a repeated `apply` of the same plan a no-op: the copy shows `to`, so `apply` writes or keeps the record and publishes nothing (the `Apply twice` scenario in `copy-publish`). With the read skipped, the adapter is the one that sees the copy first. So an adapter that says `checks_from: true` must write nothing and answer its address and host id when the copy shows the request's `digest`. `apply` then reads `status` after the publish, as always, and writes the record only when the copy shows `to`.

The report line for such a step says the copy was published, although nothing was written. The protocol's `publish` answer has no key that would tell the core the difference, and adding one widens the protocol for a message only. The record and the host are correct either way.

### Decision: A restarted step still reads status first

When `resume` restarts a step because a write call has no saved result, the core does not know whether the write took place, and the restart's `status` read is how it finds out. The adapter's own "already shows `digest`" answer would cover most of this case, but not all: a Claude first publish has `from: null` and no record, so a `publish` that finds the artifact it just created by title refuses to adopt it, while `status` finds it and lets `apply` write the record. `apply` keeps the read for a restarted step, so that path is unchanged. Only the first step of a resumed run can be a restart; later steps start fresh.

The skip applies only to a step that starts fresh: no pending request and no restart. When the restart's own `status` request stops for the agent, the next `resume` carries a pending `status` request at the status phase, and `apply` must send that request again with its results, not jump to the publish phase.

### Decision: A work order remembers that the check was left to the adapter

When `apply` skips its read, the publish's work order records `delegated: true` in its progress. If the order is resumed after the user's adapters file has changed and the copy's adapter no longer says `checks_from: true`, `resume` refuses the order instead of sending the pending `publish`, because nothing would then have checked the copy against the plan. An order written before this change has no `delegated` key and reads as `false`, which matches what that version did.

### Decision: A `record` step still reads status

A `record` step has no publish, so there is no adapter check to rely on. `apply` reads status and refuses when the copy no longer shows `to`, as before.

## Risks / Trade-offs

- [An adapter says `checks_from: true` but does not check] → It could overwrite a copy changed after the plan. Mitigation: the key is opt-in per adapter, documented with the exact promise in `docs/adapters.md`, and the two adapters that say it have end-to-end tests for a copy changed after the plan.
- [The checks move from the core to two adapters] → A regression in an adapter's check is no longer caught by the core. Mitigation: each adapter's spec states the check, and its tests refuse a changed copy with no write call.
- [ChatGPT Sites reads the latest version and the environment in one round and the deployment in the next] → A version deployed between the rounds, without an environment change, can make an older deployment look current. This window exists before and after this change, in both the adapter's check and `apply`'s read after the publish; removing `apply`'s first read neither opens nor closes it. Making the Sites read atomic is outside this change.
- [Claude first publish, repeated with the same plan after a crash and before the record was written] → With no record and no slug, the adapter finds an artifact with the title and refuses to adopt it, where `apply` used to find it through `status` and write the record. Mitigation: the refusal is safe, and `plan` then `apply` writes the record, which is the documented way to finish an `apply` that stopped.

## Migration Plan

The core and the adapters ship from this repository at the same version. A core from before this change refuses a `describe` answer with `checks_from`, as it refuses every unknown key, so an adapter built from this change works only with a core built from it too: upgrade both together, or the core first. The failure is a refusal before any request but `describe`, so nothing is published or written. Rolling back means rolling back both.

## Reviews

Second opinions on this design, read-only, before implementation.

| Finding | Reviewer | Resolution |
| --- | --- | --- |
| A restarted step whose own `status` request stops for the agent resumes with that request pending; the skip then sent the `status` request as the publish, which hit `unreachable!` on every later `resume`. | Fable (`claude-fable-5-2`) | Fixed: the skip applies only when no request is pending and the step is not a restart. Test `a_restarted_publish_whose_status_needs_the_agent_carries_on_with_that_status`, which fails on the first version. |
| The promise did not say how `publish` finds the copy when `record` and `from` are both null, so an adapter could create a second copy where `apply`'s `status` used to find the first. | Fable | Fixed: the promise in `adapter-protocol` and `docs/adapters.md` now says `publish` finds an earlier copy the way `status` does and never makes a second one. Both adapters already do. |
| The Claude adapter refuses an artifact found by title when there is no record or slug, even one that shows `digest`, but the spec implied an `ok:true` answer. | Fable, GPT (`gpt-6.2-sol`) | Fixed: a Claude scenario states the refusal, and that `plan` then `apply` writes the record through a `record` step. Listed under Risks. |
| The existing Apply requirement still said `apply` skips a step whose copy shows the planned digest, which contradicted the new requirement. | Fable, GPT | Fixed: Apply is now a MODIFIED requirement that lets an adapter with `checks_from` do the skipping. |
| A work order stopped in the publish phase after a skipped read could be resumed through a replaced adapter that no longer checks `from`, leaving no check at all. | GPT | Fixed: the order's progress records `delegated`, and `resume` refuses when the adapter no longer says `checks_from`. Test `an_adapter_that_stops_saying_checks_from_while_its_publish_waits_is_refused`. |
| ChatGPT Sites `inspect` reads the deployment in a later round than the version list, so a deploy in between can pass the check or be recorded wrongly. | GPT | Not changed: the window predates this change and applies equally to `apply`'s read after the publish. Recorded under Risks. |
| A core from before this change refuses an adapter that sends `checks_from`. | GPT | Recorded under Migration Plan: upgrade the core with or before the adapters. The failure publishes nothing. |
| The adapter deltas said "refuse unless `from` or `digest`, then publish", which reads as publishing when the copy shows `digest`; the copy-publish scenario said "no record is written" for the whole run. | GPT | Fixed: each adapter delta publishes only when the copy shows `from`, and the scenario is scoped to the changed copy. |
| No way found to publish over a copy changed after the plan in a fresh step, a multi-step plan, or with `from: null`, and records are still written only after a `status` read shows `to`. | Fable | No change needed. |
