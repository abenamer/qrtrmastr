---
type: Architecture Decision
title: The person sees the order before the list is stored
description: The screen "Next order" has a part "Your order" above "I'm ready to order", with each ticked row as one line of text, in the order of the list. It changes with each tick, and the person can copy it. The second text box below the control goes. What the record leaves out and the one step.
tags: [decision, desktop, app]
generated: { by: "process:claude-code", at: "2026-12-14T21:30:00Z" }
updated: 2026-12-14
sources:
  - id: screen
    resource: ../../app/ui/app.js
    title: The screens of the window, with "Your order"
  - id: page
    resource: ../../app/ui/index.html
    title: The page of the window
  - id: adapter
    resource: ../../src/adapters/app/mod.rs
    title: The inbound adapter of the window, with the line of each row
  - id: adr-0039
    resource: 0039-the-program-compares-the-order-list-with-the-receipt.md
    title: ADR 0039, the program compares the order list with the receipt
  - id: adr-0040
    resource: 0040-the-person-opens-an-order-list-and-can-say-that-it-never-happened.md
    title: ADR 0040, the person opens an order list
---

# ADR 0043: The person sees the order before the list is stored

## Status

Accepted by the maintainer on 2026-12-14, in a conversation with a session: his words are with each point. The one step is built; the maintainer tries its installer before it is merged.

## Context

The screen "Next order" has four lists with ticks: the essentials, the extras, the reminders and the additions. The control "I'm ready to order" stores the ticked rows as an order list ([ADR 0039](/decisions/0039-the-program-compares-the-order-list-with-the-receipt.md)). The text of the lines was on the screen only after that control, in a box below it; "See the list" of [ADR 0040](/decisions/0040-the-person-opens-an-order-list-and-can-say-that-it-never-happened.md) shows a list that is stored.

The maintainer, on 2026-12-14, after his first order with an order list: "i should be able to see all the ticked items in a list before i click on I'm ready to order from Freshdirect". And: "it should jump ahead -- it's a small change but really important -- it doesn't make sense that i'm ready to order but i can't see what i'm about to order".

## Decision

* **R1.** The system shall show a part "Your order" on the screen "Next order", above the control "I'm ready to order", with the number of the ticked rows and one line of text for each ticked row: its quantity and its text, as `3 x Whole Milk (1/2 gallon)`.
* **R2.** The lines shall be in the order of the lists of the screen: the essentials, the extras, the reminders, the additions. A row is one line.
* **R3.** The line of a row shall be the line that the order list has for that row after "I'm ready to order". The program writes it; the page writes no line of its own.
* **R4.** When the person puts a tick on a row or takes it off, the system shall change "Your order" at once.
* **R5.** The person shall be able to select the text and copy it, and the system shall offer the control "Copy the list". The maintainer: "the old list was copy and paste able into text -- can this be the same way". A copy stores nothing and locks no row.
* **R6.** While no row has a tick, the system shall say so in the place of the text, and shall offer no copy.
* **R7.** While an order list holds the screen, "Your order" shall have the lines of that list.
* **R8.** The system shall show the text of the lines in one place only: the box below the control goes. The maintainer: "drop the second box". After "I'm ready to order" the system copies the text and selects it, as before this record.

## What the record leaves out

* **A question before the list is stored.** The session showed the other way: a window that opens after the control and asks. Not taken: the list on the screen is seen before the person decides, with no more step.
* **A change of a quantity in "Your order".** The text is to read and to copy.
* **"Your order" in the command line.** Nothing of this record is there.

## What could go wrong

1. A line of "Your order" is not the line that is stored. R3: each row of the view has its line from the program, and a test compares the lines of the rows with the lines of the list that is then stored.
2. The text of a row has a character that a page obeys. The text is the value of a text box and never a part of the page.
3. A tick that the program refuses, while an order list holds the screen. The rows are locked then, and "Your order" has the lines of the list (R7).

## How each requirement is tested

| Requirement | Seam | The observation that passes or fails |
| --- | --- | --- |
| R3 | `App`, in `tests/app.rs` | With each row of the screen ticked, an addition among them, the lines of the rows of the view are the lines of the order list that "I'm ready to order" then gives, in the same order. |
| R1, R2, R4, R5, R6, R7, R8 | The screen, in a browser without a window and with a stand-in for the program, and by hand in the installer | The part has the lines of the ticked rows in the order of the lists; a tick changes it at once; with no tick it says so and has no copy; after the control it has the lines of the list, and no second box is there. |

## Consequences

* For the person: the order is on the screen before it is marked as ordered, and can be copied at each time.
* For the view: each row of the essentials, the extras, the reminders and the additions has one more text, its line. No new method of `App`, no new command of the shell, nothing in the store.
* For ADR 0039: R2 of that record said that the system shows the text of the lines after the control. The text is there before, in "Your order", and stays there after.

## The steps

1. **The mock-up, the answer and the part.** Done on 2026-12-14, one pull request. The mock-up: https://claude.ai/artifact/J37sX2neUBue77txBHHvbX, in `.scratch/mockup/order-preview-mockup.html`. Its first version had the lines as a list of the page; he asked for text that can be copied, saw the second version, and answered the question of the session on the second box with "drop the second box". He gave no other answer to the page, and the session took that as his answer. The session ran the page of the window in Chromium without a window, with a stand-in for the program: the part had the lines in each state that R1 to R8 name. What this step does not have: no one saw it in the window before the pull request; the installer of the pull request is its first run.

## Alternatives

* **A window that asks after the control.** See "What the record leaves out".
* **The page makes the line from the name and the quantity of a row.** Not taken: two places would write one text, and R3 would hold by luck.
* **A method of `App` that gives the lines for a set of ticks.** Not taken: a call to the program on each tick, and a new command of the shell, for a text that the view can carry.
