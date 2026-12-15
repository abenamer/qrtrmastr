---
type: Architecture Decision
title: The fetch from Gmail is a workaround, and its open findings stay as limits
description: Line 6 of ADR 0019 asked for five corrections of the fetch from Gmail. The maintainer says that the fetch with an OAuth client of the person is a workaround that a user cannot set up. So each of the five stays a stated limit, nothing is built for them, and step 2 of ADR 0034 is not planned. How a person without knowledge of a cloud gets receipts into the program is a question for a record of its own.
tags: [decision, security, gmail, reas]
generated: { by: "process:claude-code", at: "2026-12-15T16:00:00Z" }
updated: 2026-12-15
sources:
  - id: gaps
    resource: ./0019-the-gaps-that-remain-after-the-ten-steps.md
    title: The record of the gaps, whose line 6 this record answers
  - id: review
    resource: ../reference/design-review.md
    title: The design review with the findings F10, F11, F14 and F16
  - id: window
    resource: ./0034-the-window-fetches-from-gmail-for-a-person-with-an-oauth-client.md
    title: The record of the fetch from Gmail in the window
  - id: adapter
    resource: ../../src/adapters/mail/gmail.rs
    title: The Gmail adapter
---

# ADR 0046: The fetch from Gmail is a workaround, and its open findings stay as limits

## Status

Accepted by the maintainer on 2026-12-15, in a conversation with a session: he said "Yes" to the proposal to state the five parts of line 6 as limits in one short record. It answers line 6 of part 1 of [ADR 0019](/decisions/0019-the-gaps-that-remain-after-the-ten-steps.md), and it changes the plan of step 2 of [ADR 0034](/decisions/0034-the-window-fetches-from-gmail-for-a-person-with-an-oauth-client.md). Nothing of the program changes.

## Context

The maintainer asked on 2026-12-14 for the lowest record with work that is not done, and then: "let's go through 0019". [ADR 0021](/decisions/0021-store-the-extracted-items-and-not-the-mail.md) paused that plan and said that he gets a short list of what is left for a program that stores no mail. A session sorted the 23 lines against the code on that day. He chose line 6 to look at.

Line 6 is about the fetch from Gmail. The session read the code on 2026-12-14 and found each of its five parts open:

| Part | Finding | What the code does on 2026-12-14 |
| --- | --- | --- |
| The start of a search | F10 | `qm fetch` and the window search from seven days before the newest time of a stored message. That time is the `Date` header, which the sender wrote. A time in the future does not move the search past today. |
| The token file | F11 | The program writes the file with mode 0600 on Unix. It reads a file of any mode and any owner, and follows a link. It does not check the mode of the folder. Windows has no such mode. |
| The end of the access | F11 | No command and no control removes the sign-in or ends it at Google. |
| The proxy | F14 | The HTTP client takes a proxy from the environment. A proxy sees the names of the hosts, the sizes and the times, and no token and no mail. |
| Compose | F16 | `compose.yaml` gives each command the state folder and the client secret. |

The session proposed three pull requests. The maintainer asked: "Wait why is this something I would want". The session then read each part against his use, the window on his own computer with Windows, and said that four of the five are a defence against a mail that someone made to do harm, or do nothing on Windows. He ruled such a defence out before: the tool reads receipts and is no filter for mail.

Of the fetch itself he said: "That Gmail API is a workaround. I know how to use cloud but users won't have a clue." The fetch needs an OAuth client that the person makes in the console of Google Cloud, and the window hides the part until the file of that client is there (ADR 0034).

## Decision

* **R1.** The system shall keep the fetch from Gmail as it is on 2026-12-14. No part of line 6 of ADR 0019 is built.
* **R2.** The self-audit shall name the five parts of the table above as limits that the maintainer accepted on 2026-12-15, with the reason of this record.
* **R3.** Step 2 of ADR 0034, the sign-in in the window and the control that removes all, is not planned while the fetch from Gmail is a workaround. The text of the screen, which says that the sign-in comes from `qm gmail login`, stays.
* **R4.** If a later record makes a fetch from a mailbox a way for each user, then that record shall read the findings F10, F11, F14 and F16 again before code is written, as [ADR 0018](/decisions/0018-records-for-the-dependencies-the-two-sensitive-components-and-the-backup.md) asks for a new component.

The reason for each limit:

1. **The start of a search.** A receipt of a grocer has an honest date. Only a mail with a wrong date from the address of a platform moves the start, and the program has no defence against a mail that is made to do harm.
2. **The token file.** The maintainer runs the window on Windows, as the one user of his computer. The check would do nothing there.
3. **The end of the access.** A person ends the access in the account at Google, or deletes the file of the sign-in. The guide of the fetch says how.
4. **The proxy.** A proxy sees no token and no mail.
5. **Compose.** The maintainer uses the window and not Compose.

## What the record leaves out

* **How a user gets receipts into the program.** The export of Google Takeout is the way today, and it is slow. A sign-in with one client that comes with the program, a mailbox over IMAP with a password of an app, and a service that takes forwarded mail (parked on 2026-12-02) are the other ways that were named. Each has a cost, and what Google asks for each on this day was not looked up. It is a record of its own, with an interview, when the maintainer starts it.
* **The other lines of ADR 0019.** This record answers line 6 only.

## What could go wrong

1. A receipt is not fetched because a mail with a wrong date moved the start. `qm fetch --since <day>` searches from an earlier day. The window has no such control: an import of a Takeout export gets the receipt there.
2. The file of the sign-in is copied to a place that another person reads. That person reads the mail of the account until the access is removed at Google. ADR 0013 and ADR 0034 name this risk, and the screen states it each time.
3. The fetch becomes a way for each user and the limits are forgotten. R4 and the row of the self-audit hold them.

## How each requirement is tested

| Requirement | Seam | The observation that passes or fails |
| --- | --- | --- |
| R1 | The pull request of this record | It changes no file outside `docs/`. |
| R2 | [The self-audit](/self-audit.md), the row of REAS-SEC-001 | The row has the five parts with "accepted on 2026-12-15". |
| R3 | ADR 0034, its Status | The Status says that step 2 is not planned, with this record. |
| R4 | A review of the later record | The record names the four findings. No tool checks this. |

## Consequences

* Line 6 of ADR 0019 is closed by a decision and not by work. The row of REAS-SEC-001 stays "partly met".
* The two mutants of the hours of overlap of `qm fetch`, which the maintainer said on 2026-11-22 to kill with line 6, are not killed by this record. They stay reported survivors until line 12 of ADR 0019 is decided; it is an open question below.
* The lowest record with a step that is not built is now ADR 0038 again.

## Open questions

* The two mutants of the hours of overlap: a test for them, or accepted survivors? The answer comes with line 12 of ADR 0019, the run of `cargo mutants`.

## Alternatives

* **Three pull requests: the start of a search from the end of the last fetch, the checks of the token file with the proxy off, and step 2 of ADR 0034.** The session proposed it first. Not taken: the first two defend against things that the maintainer ruled out or that do not exist on his computer, and the third finishes a way that no user can set up.
* **Leave line 6 open.** Not taken: a gap without a decision reads the same as a gap that was forgotten (ADR 0019).
* **Take the fetch from Gmail out.** Not asked. The maintainer used it from the window on 2026-12-02, and it reads the mail of both grocers.
