---
type: Architecture Decision
title: The person opens an order list and can say that it never happened
description: A control "See the list" on the screen "Next order" opens a modal with the lines of an order list in the order in which they were stored; for a list that waits, the modal has "This order never happened", which marks the list as not ordered at once; for a list that has its receipt, the modal marks the lines that the receipt does not have.
tags: [decision, desktop, app]
generated: { by: "process:claude-code", at: "2026-12-12T16:31:00Z" }
updated: 2026-12-12
sources:
  - id: screen
    resource: ../../app/ui/app.js
    title: The screens of the window, with the sentences of the order lists that wait
  - id: adapter
    resource: ../../src/adapters/app/mod.rs
    title: The inbound adapter of the window
  - id: states
    resource: ../../src/domain/states.rs
    title: The states of an order list and their transitions
  - id: adr-0039
    resource: 0039-the-program-compares-the-order-list-with-the-receipt.md
    title: ADR 0039, the program compares the order list with the receipt
---

# ADR 0040: The person opens an order list and can say that it never happened

## Status

Accepted by the maintainer on 2026-12-12, with the words "ADR 0040 accepted". Both steps are done.

He decided each point of the Decision in an interview with a session on 2026-12-12, and answered the summary with one correction, which is in R9. He saw the mock-up of step 1 before he accepted the record, and named no change to it. The record adds to [ADR 0039](/decisions/0039-the-program-compares-the-order-list-with-the-receipt.md) and changes no requirement of it.

## Context

The maintainer tried the installer of step 4 of ADR 0039 and read the sentence "Your order on 12/11/2026 at 1:22 AM is waiting for a receipt". On 2026-12-12 he said: "i can't click to find out what that order was -- that's an issue. Maybe a modal popup when it shows?"

What the program does today:

* The view of the next order has one sentence for each order list that waits, and nothing more of the list. The page has nothing to open.
* The lines of the list that holds the screen are in the text for the copy. A list that was set aside with "Start another order" has no place on the screen where its lines are.
* After a receipt is compared with a list, the screen shows the lines that the receipt does not have, and not the other lines of that list.
* An order list ends as "not ordered" only by the answer "No, I didn't order" to the question of R16 of ADR 0039, which the program asks 24 hours after a list was stored. A list that the maintainer made in a trial waits until then, and the next receipt can get it.
* The store has each line of each order list with its number in the list. The state of an order list is one of four, and a list leaves "waiting" one time (`domain::states::OrderListState`).

## Decision

**The modal**

* **R1.** The system shall show a control "See the list" at the end of each sentence of an order list that waits.
* **R2.** When the person uses "See the list", the system shall open a modal for that order list. The system shall open the modal at no other time.
* **R3.** The modal shall have the day and the time at which the list was stored, the number of its lines, and each line with its quantity and its text, as `3 x Whole Milk (1/2 gallon)`.
* **R4.** The modal shall list the lines in the order in which the list had them when the person used "I'm ready to order": the order of the text for the copy.
* **R5.** The modal shall have a control that closes it, and shall let the person change no line.

**An order that never happened**

* **R6.** The modal of an order list that waits shall have the control "This order never happened".
* **R7.** When the person uses "This order never happened", the system shall say in the modal that the step has no way back and that the order then waits for no receipt, with two controls: "Yes, it never happened" and "Keep it". The system shall change nothing before the person uses one of them.
* **R8.** When the person uses "Yes, it never happened", the system shall mark the order list as not ordered at once. The list then gets no receipt, the screen has no sentence of it, and it no longer holds the screen "Next order". The system shall keep the list and its lines.
* **R9.** The system shall keep the stored state of such a list as it is today. Where the system says the state in words, the words are "Not ordered".
* **R10.** If the order list does not wait when the person uses "Yes, it never happened", then the system shall change nothing, shall say so, and shall show the screen as it is now.

**An order that has its receipt**

* **R11.** The system shall show the control "See the list" beside the day of each order list whose lines that were not bought are on the screen.
* **R12.** The modal of an order list that has its receipt shall have the content of R3 to R5, shall mark each line that the receipt does not have with the words "not on the receipt", and shall not have the control of R6.

## What the record leaves out

* **A way back from "This order never happened".** The maintainer: "we'll consider user clawback in a future feature".
* **The removal of an order list from the store.** He asked: "shoudl we allow user to delete this". R8 of ADR 0039 says that no order list is deleted, and he chose the state: "This order never happened is really what i want".
* **A control "Copy" in the modal.** Proposed by the session. He did not see what it is for, and it is left out.
* **The order in which the person ticked the rows.** The store has the order of the rows of the screen, which is the order of R4, and not the order of the ticks.
* **Another name for the stored state.** He asked if the state would be "Inactive" or "Not Sent", and then said: "don't rename the stored state -- and leave it as 'Not ordered' -- not inactive or not sent".
* **A change of a line in the modal.** An order is changed with "Change what I ordered" and in no second place.
* **A modal for a list that the person changes.** Such a list has no sentence on the screen. It ends when the next list is stored, as today.

## What could go wrong

1. The person uses "This order never happened" for an order that was placed. R7 asks before the change. After it, the receipt of that order is an order with no list, and nothing is compared; there is no way back in this record.
2. The order list gets its receipt while the modal is open. R10 changes nothing and shows the screen with the result of the receipt.
3. The list is long. The lines scroll inside the modal, and the controls of R5 and R6 stay in reach.
4. The person ends a list that was set aside with "Start another order". Only that list ends; the list that holds the screen is as it was.
5. The person ends the list that holds the screen. R8 frees the screen, as after "No, I didn't order".

## How each requirement is tested

The seam of a test in the table is a method of `App` with a database in a temporary file, unless the row names another one.

| Requirement | Seam | The observation that passes or fails |
| --- | --- | --- |
| R1, R2, R5 | The screen, by the mock-up of step 1 and by hand in step 2 | Each sentence has the control. The modal opens after the control and at no other time, and has no field and no control that changes a line. |
| R3, R4 | `App` | For a list of three ticked rows, the view has the time of the list and three lines with quantity and text, in the order of the text for the copy. |
| R6, R7 | The screen, by the mock-up and by hand | The modal of a list that waits has the control. After it the two controls are there, and the store is as it was until one is used. |
| R8, R9 | `App` | After the method, the store has the list with the state `not-ordered` and each of its lines; the view has no sentence of it, and no order list holds the screen. A receipt that is read after it does not get the list. |
| R10 | `App` | For a list that has its receipt, the method gives an error, and the store is as it was. |
| R11, R12 | `App` | For a compared list with one line that was not bought, the view has each line of the list, and that one line has the mark. |

## Consequences

* For the person: each order on the screen can be opened and read. A list that was marked by mistake, or in a trial, can be ended at once and does not wait for the question of ADR 0039.
* For the store: no new table and no new column. The view of the next order has the lines of each order list that it names, where it had a sentence only.
* For the screen: a third modal, after the days away and the words of "Change what I ordered".
* For ADR 0039: its question "Did you place the order?" stays. The control of R6 is a second way to the same state, which the person starts.

## The steps

One step is one pull request.

1. **The mock-up and the maintainer's answer to it.** Done on 2026-12-12: https://claude.ai/artifact/GYfnHdCD1h62rrUgCTKqmt, in `.scratch/mockup/ready-to-order-mockup.html`. He saw the page, asked what one of its controls for a trial means, and then accepted the record; he gave no separate answer to the page, and the session took the acceptance as his answer. The page of ADR 0039 with the modal: the lines in their order, "This order never happened" with its two controls, and the modal of an order that has its receipt, with the marks. Nothing is built before his answer.
2. **The modal.** Done on 2026-12-12. R1 to R12, on top of the second part of step 5 of ADR 0039, so that one installer has the whole of both records. The view of the next order has, for each order list that waits, its number, its title, its sentence and its lines; and for each compared list, its title and each of its lines with the mark of R12. The page has one modal for both. "Yes, it never happened" uses the method of `App` that "No, I didn't order" uses, so the step adds no method, no command of the shell and nothing to the store. What this step does not have: no one saw the modal run before the pull request; R1, R2, R5, R6 and R7 are of the page, which has no test here, and the maintainer checks them in the installer.

## Open questions

None. The look of the modal is for the mock-up of step 1.

## Alternatives

* **The modal opens by itself when an order list waits.** Not taken: the maintainer chose "only when user clicks on 'See the list'". An order waits on most days, and the screen is to stop nothing.
* **The lines in groups: essentials, extras, reminders, additions.** Not taken: the list is to read as the person copied it.
* **A setting for a test that makes the wait of the question shorter.** Proposed by the session, for a trial of the question of ADR 0039. Not needed for the lists of a trial: R6 ends them at once.
* **The control of R6 with no question before the change.** Not taken: the step has no way back.
