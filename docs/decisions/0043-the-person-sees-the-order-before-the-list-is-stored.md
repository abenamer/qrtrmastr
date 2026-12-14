---
type: Architecture Decision
title: The person sees the order before the list is stored
description: The screen "Next order" has a part "Your order" that stays in view while the lists scroll, with each ticked row as one line of text and the control "I'm ready to order" below it. It changes with each tick and shows what changed, and the person can copy it. The rows of the lists take less height. What the record leaves out and the one step.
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

Accepted by the maintainer on 2026-12-14, in a conversation with a session: his words are with each point. The one step is done: the maintainer tried the installer and said "looks good", and it was merged on 2026-12-14 (pull request 115).

## Context

The screen "Next order" has four lists with ticks: the essentials, the extras, the reminders and the additions. The control "I'm ready to order" stores the ticked rows as an order list ([ADR 0039](/decisions/0039-the-program-compares-the-order-list-with-the-receipt.md)). The text of the lines was on the screen only after that control, in a box below it; "See the list" of [ADR 0040](/decisions/0040-the-person-opens-an-order-list-and-can-say-that-it-never-happened.md) shows a list that is stored.

The maintainer, on 2026-12-14, after his first order with an order list: "i should be able to see all the ticked items in a list before i click on I'm ready to order from Freshdirect". And: "it should jump ahead -- it's a small change but really important -- it doesn't make sense that i'm ready to order but i can't see what i'm about to order".

## Decision

* **R1.** The system shall show a part "Your order" on the screen "Next order", with the number of the ticked rows and one line of text for each ticked row: its quantity and its text, as `3 x Whole Milk (1/2 gallon)`. The control "I'm ready to order" is in that part, below the lines.
* **R2.** The lines shall be in the order of the lists of the screen: the essentials, the extras, the reminders, the additions. A row is one line.
* **R3.** The line of a row shall be the line that the order list has for that row after "I'm ready to order". The program writes it; the page writes no line of its own.
* **R4.** When the person puts a tick on a row or takes it off, the system shall change "Your order" at once.
* **R10.** The part "Your order" shall stay in view while the person scrolls the lists: a column beside the lists in a wide window, and a bar at the bottom in a narrow one. The maintainer, after the first installer of this record, where the part was below the lists: "is it possible to make the your order list available for the user to see like as a locked portion of the page while the user is making their order", and: "i want to make sure user sees the changes when they tick or untick items -- it's more of a UX feedback issue than a infromation architecture problem".
* **R11.** When a tick adds a line, the system shall mark that line for a moment, and shall say in one sentence below the lines what the person did last: "Added: …" or "Taken off: …".
* **R12.** The rows of the lists of this screen shall not have the columns "In last 20" and "Last bought": the column of "Your order" takes their place. The mock-up had none of the two, and he said of it: "yeah that is really good".
* **R13.** "Your order" shall be a column on the right at each width of the window, always 320 pixels wide, with text of one size. The lists shall take the width that is left, 820 pixels at most, so that the column is directly beside them in a wide window. This takes the bar at the bottom of R10 away. The maintainer tried the second installer and sent two pictures: "at different widths the your order portion of the screen is either pushed way out to the right or takes up the whole screen". He then saw pictures of three other forms, a low bar at the bottom, a narrower column with smaller text, and a column with a fixed share of the width, and said of them in turn: "is it possible to keep the pinned div on the right but in smaller text?", "basically at all widths it should be pinned to the right", and: "is it possible to lock the pinned div at a particular size at all times and have the left side of the screen adjust to that pinned divs width at different screen widths?" The window is 720 pixels wide at least (`app/src-tauri/tauri.conf.json`), where the lists have about 330 pixels.
* **R5.** The person shall be able to select the text and copy it, and the system shall offer the control "Copy the list". The maintainer: "the old list was copy and paste able into text -- can this be the same way". A copy stores nothing and locks no row.
* **R6.** While no row has a tick, the system shall say so in the place of the text, and shall offer no copy.
* **R7.** While an order list holds the screen, "Your order" shall have the lines of that list.
* **R9.** A row of a list of the screen "Next order" shall have its size beside its name and not below it, with less space above and below the row. The maintainer, when he tried the installer of this record: "is it possible to reduce the vertical whitespace between the orders and within the orders themselves -- it's too much scrolling once you get over ten items". A row with an answer keeps a second line for the answer.
* **R8.** The system shall show the text of the lines in one place only: the box below the control goes, and the lines of "Your order" are no text box. The maintainer: "drop the second box". After "I'm ready to order" the system copies the text and selects it, as before this record.

## What the record leaves out

* **A question before the list is stored.** The session showed the other way: a window that opens after the control and asks. Not taken: the list on the screen is seen before the person decides, with no more step.
* **A change of a quantity in "Your order".** The text is to read and to copy.
* **"Your order" in the command line.** Nothing of this record is there.

## What could go wrong

1. A line of "Your order" is not the line that is stored. R3: each row of the view has its line from the program, and a test compares the lines of the rows with the lines of the list that is then stored.
2. The text of a row has a character that a page obeys. Each line goes into the page as text and never as HTML.
3. A tick that the program refuses, while an order list holds the screen. The rows are locked then, and "Your order" has the lines of the list (R7).

## How each requirement is tested

| Requirement | Seam | The observation that passes or fails |
| --- | --- | --- |
| R3 | `App`, in `tests/app.rs` | With each row of the screen ticked, an addition among them, the lines of the rows of the view are the lines of the order list that "I'm ready to order" then gives, in the same order. |
| R1, R2, R4 to R12 | The screen, in a browser without a window and with a stand-in for the program, and by hand in the installer | The part has the lines of the ticked rows in the order of the lists; a tick changes it at once, before the program answers, with the mark on the new line and the sentence; after the control it has the lines of the list; the part has the position that stays in view; a row has its size beside its name. |

## Consequences

* For the person: the order is on the screen before it is marked as ordered, and can be copied at each time.
* For the view: each row of the essentials, the extras, the reminders and the additions has one more text, its line. The view still has how often and when a product was bought; the page of this screen no longer shows the two (R12). No new method of `App`, no new command of the shell, nothing in the store.
* For ADR 0039: R2 of that record said that the system shows the text of the lines after the control. The text is there before, in "Your order", and stays there after.

## The steps

1. **The mock-up, the answer and the part.** Done on 2026-12-14, one pull request. The mock-up: https://claude.ai/artifact/J37sX2neUBue77txBHHvbX, in `.scratch/mockup/order-preview-mockup.html`. Its first version had the lines as a list of the page; he asked for text that can be copied, saw the second version, and answered the question of the session on the second box with "drop the second box". He gave no other answer to the page, and the session took that as his answer. The session ran the page of the window in Chromium without a window, with a stand-in for the program: the part had the lines in each state that R1 to R8 name. What this step does not have: no one saw it in the window before the pull request; the installer of the pull request is its first run. R9 came on the same day, into the same pull request: he saw two pictures of the screen from that browser, the rows of today and the rows with less height, and said: "tight enough and add". Then he asked for the part to stay in view, saw a second mock-up, https://claude.ai/artifact/BWLXCR9ZXFgkZph12b9ReR, in `.scratch/mockup/order-panel-mockup.html`, and said: "yeah that is really good". R10 to R12 are from it. The session asked if the two columns of R12 can go, and took that answer as a yes to it; they come back with one rule of the style sheet. The second installer of the pull request has all of it, and no one saw that one in the window before it. R13 came from that installer. The session saw the page with R13 in Chromium without a window at 760, 1000 and 2000 pixels; the third installer is its first run in the window.

## Alternatives

* **A window that asks after the control.** See "What the record leaves out".
* **The page makes the line from the name and the quantity of a row.** Not taken: two places would write one text, and R3 would hold by luck.
* **A method of `App` that gives the lines for a set of ticks.** Not taken: a call to the program on each tick, and a new command of the shell, for a text that the view can carry.
