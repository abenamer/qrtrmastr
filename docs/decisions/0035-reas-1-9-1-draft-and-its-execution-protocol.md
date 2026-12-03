---
type: Architecture Decision
title: REAS 1.9.1-draft, and its execution protocol
description: The copy of REAS 1.9.1-draft, the three rules whose text it changes, and the execution protocol that the project takes into its agent instructions.
tags: [decision, reas, process]
generated: { by: "process:claude-code", at: "2026-12-02T20:00:00Z" }
updated: 2026-12-02
sources:
  - id: reas
    resource: https://github.com/abenamer/reas
    title: REAS engineering standard, 1.9.1-draft, commit bac001d
  - id: record
    resource: ../../standards/reas/README.md
    title: The record of the copy
  - id: agents
    resource: ../../AGENTS.md
    title: The agent instructions, with the execution protocol
  - id: audit
    resource: ../self-audit.md
    title: The self-audit, with the rows that this version changes
---

# ADR 0035: REAS 1.9.1-draft, and its execution protocol

## Status

Accepted. The maintainer asked for the copy on 2026-12-01 and again on 2026-12-02.

## Context

The copy of REAS in `standards/reas/` was 1.9.0-draft, of 2026-11-22. On 2026-12-01 the maintainer asked for a new copy. The default branch of the source was then at the commit of the copy, and 1.9.1-draft was on a branch that was not merged; a session asked which of the two to copy and got no answer that day. On 2026-12-02 the default branch had 1.9.1-draft, as the merge of pull request 7 of the source.

1.9.1-draft changes 13 lines in four documents of the standard. It adds no rule and takes none away. Its larger part is an execution protocol in the agent files of the source, which the project does not copy.

## Decision

* `standards/reas/` is a copy of the source at commit `bac001d3f7d76e29000bcba2a86738109c493b3d`: `standard/`, `examples/` and the two licence files, as before. The copied tree was compared with `git archive` of the commit, and the two were equal.
* The project takes the execution protocol into `AGENTS.md`, in its own words: lock two to four rule files before code; decide the architecture, the form of each state and the form of the adapter parameters one time; build a working slice with one or two tests for each component; harden after it; run `cargo check` and the tests of what changed after a step, and `scripts/check.sh all` one time as the final gate; stop and report in five lines when a correction needs more than two files or a third attempt.
* The commit protocol of ADR 0002 does not change: the security review before each commit, the checks, the pull request.
* `.claude/rules/rust.md` has the new sentences of REAS-FOUND-003, REAS-RUST-006 and REAS-TEST-001.
* The self-audit says what was read again. No status moves: the three sentences are about how work is done, and the checks of the project are the full list that REAS-RUST-006 asks for before review.

## Consequences

* A session opens fewer rule files and writes fewer tests before a thing works. The hardening is still owed before a pull request.
* A session stops sooner. A correction that grows over two files, or a third attempt, goes to the maintainer as five lines and is not tried a fourth time.
* The protocol is an instruction and not a check. Nothing fails when a session does not follow it; the maintainer sees it in the work.
* The work of the days before did not follow the protocol: the suite of a step was written whole, and the full check ran more than one time in a step.

## Alternatives

* **Copy from the branch on 2026-12-01.** Not done: a copy of 1.6.0-draft from a branch was replaced on the day of its merge.
* **Copy the documents and leave the protocol.** Not done: the protocol is the part of this version that changes the work here.

## Runs

* The comparison of the copied tree with `git archive` of the commit: equal, for `standard/`, `examples/`, `LICENSE-DOCS` and `LICENSE-CODE`, on 2026-12-02.
