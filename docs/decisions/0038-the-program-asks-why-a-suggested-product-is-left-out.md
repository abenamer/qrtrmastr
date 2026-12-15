---
type: Architecture Decision
title: The program asks why a suggested product is left out
description: When the person takes the tick off an essential or an extra of the next order, the window asks why and offers nine reasons; what each reason tells the program about a habit, the expected lifetime of a product and the reminder at 80% of it, what is stored, what is left out, and the five steps.
tags: [decision, recommendation, desktop, app]
generated: { by: "process:claude-code", at: "2026-12-10T08:41:00Z" }
updated: 2026-12-15
sources:
  - id: screen
    resource: ../../app/ui/app.js
    title: The screens of the window, with the ticks of the screen "Next order"
  - id: adapter
    resource: ../../src/adapters/app/mod.rs
    title: The inbound adapter of the window
  - id: usecase
    resource: ../../src/application/recommend.rs
    title: The Due use case
  - id: adr-0009
    resource: 0009-qm-due-ranks-by-recent-habit.md
    title: ADR 0009, qm due ranks by recent habit
  - id: adr-0011
    resource: 0011-essentials-extras-reminders-and-additions-with-a-reason.md
    title: ADR 0011, essentials, extras, reminders, and additions with a reason
  - id: adr-0021
    resource: 0021-store-the-extracted-items-and-not-the-mail.md
    title: ADR 0021, store the extracted items and not the mail
  - id: adr-0023
    resource: 0023-merge-receipt-names-on-a-page.md
    title: ADR 0023, merge receipt names on a page
  - id: adr-0033
    resource: 0033-the-desktop-window-is-a-thin-tauri-shell.md
    title: ADR 0033, the desktop window is a thin Tauri shell
---

# ADR 0038: The program asks why a suggested product is left out

## Status

Accepted by the maintainer on 2026-12-10. Steps 1 to 3 of 5 are built. Steps 4 and 5 are not; the proposal [ADR 0045](/decisions/0045-the-program-says-when-a-product-leaves-the-lists-and-asks-after-three-answers-not-this-time.md) plans them again.

He decided each point of the Decision in an interview with a session on 2026-12-10, said "yes" to its summary, and accepted the record on the same day with the word "accepted". The points that he did not decide are in the Open questions, and none of them is a requirement.

Changed on 2026-12-10, after the acceptance and after he saw the mock-up of step 1. He asked: "are these reasons and unticking events being saved in database for future analysis", and said: "they should be saved to database as part of the commit". He meant the commit of the code: the screen never asks without the store. So R6 and R7 keep each event and delete none, where the first text deleted an answer when the tick was put back, R19 marks an answer as taken back, and R25 is new. In step 3 a session found that only the essentials have a tick when the screen opens, where the first text and the mock-up gave the extras one too. R1 and R2 now name the essentials only, in line with his words that the question is "mostly about the default ticked items"; this change waited for his word. On 2026-12-11 he tried the installer of pull request 100 and said: "it looks like you can tick extras and untick and you don't get asked why". So R1 names the extras again: an extra that the person ticked asks the question when the tick is taken off. He tried the installer of step 3 on 2026-12-10 and said: "i ticked off an item and selected We have plenty to eat now and now every time i tick an item it automatically defaults and doesn't allow me to change selection -- every item needs to have its own individual way of selecting a reason for unticking". So R10 gives the reason to one product only, where the first text gave it to each later tick of the order, and R27 is new. The days away still give their reason with no question (R12), and the person can change it on the row. On the same day he answered the mock-up, which closed two open questions: R21 has the form of the reminder, and R26 is new. The reminder stops with no rule of its own: a new purchase starts the days again, and an answer "We still have it" makes the expected lifetime longer.

A record with the number 0038 is on the tag `archive/bake-off` and not on `main`. When that record comes to `main`, one of the two takes a new number.

## Context

The maintainer's idea, on 2026-12-10: "when a user unclicks an item in next order the user should be asked why and given a list of possible reasons".

What the answer is for, in his words: "the reason should be used to gather informaton about habits -- if they still have it that should establish a baseline of how long it takes for that item to be consumed".

The problem behind it, in his words: the items that are ticked by default "are too repetitive or don't take into account whether I've cooked recently and if there's food for days for a while".

What the program does today:

* The screen "Next order" of the window ([ADR 0033](/decisions/0033-the-desktop-window-is-a-thin-tauri-shell.md)) lists the essentials and the extras of the habit rule ([ADR 0009](/decisions/0009-qm-due-ranks-by-recent-habit.md), [ADR 0011](/decisions/0011-essentials-extras-reminders-and-additions-with-a-reason.md)). A row of the essentials has a tick when the screen opens. A row of the extras has none: the person ticks it. The first text of this record said that both have a tick, which was wrong.
* The person takes a tick off, and the button "Copy ticked items" leaves that row out. The page keeps the choice while it is open. The program stores nothing of it and learns nothing from it.
* The habit rule reads no date. A product in a quarter of the latest 20 orders is an essential each time, also when the household has not used up the last one.
* An addition has a stored reason already. The screen "What we eat at home" asks why with short buttons when the person ticks a product.

## Decision

A row that the program ticked is a guess about a habit. The person's "no" to that guess is information, and the reason says which kind. The words "the next order" below mean the time from the latest stored grocery order to the next one.

**The question**

* **R1.** When the person takes the tick off an essential or an extra on the screen "Next order", the system shall take the tick off at once and shall show the question "Why?" with the reasons of R3 for that row.
* **R2.** The system shall ask the question for no other tick: not for a reminder, an addition or an ingredient of a recipe. An essential has the tick of the program when the screen opens. An extra has none: the person puts the tick on, and the question is asked when the person takes that tick off.
* **R3.** The system shall offer nine reasons and no field for free text: "We still have it", "Bought it somewhere else", "We have plenty to eat right now", "We're away", "Out of season", "We stopped buying it", "We make it ourselves", "It's the wrong product" and "Not this time".
* **R4.** When the person chooses a reason, the system shall store the product, the day and the reason.
* **R5.** If the person chooses no reason, then the system shall store the tick that was taken off with "no reason given", and each other control of the screen shall work as before the question.
* **R6.** The system shall keep each event of the question with its day and its time: a tick that is taken off, a reason that is chosen, and a tick that is put back. It shall delete no event.
* **R7.** When the person puts the tick back on a row, the system shall mark the answers of that product for the next order as taken back. The system shall use for a list and for a lifetime only the latest answer of a product for the next order, and only when it is not taken back.
* **R25.** The system shall store an answer at the time when the person gives it, and not at the time when the person copies the ticked items. No version of the screen shall ask the question and store nothing.

**What each reason does**

* **R8.** When the reason is "We still have it", the system shall record that the product lasted at least the days from its last purchase to the day of the answer, and shall change no list.
* **R9.** When the reason is "Bought it somewhere else", the system shall record that the product lasted at most the days from its last purchase to the day of the answer, and shall count that day as the day of a new purchase with the mark "approximate". The product stays a product that the program suggests.
* **R10.** When the reason is "We have plenty to eat right now", the system shall store it for that product only and shall record no lifetime from it. The system shall give the reason to no other product.
* **R11.** When the reason is "We're away", the system shall ask one time for the first day and the last day away, and shall accept "until I say that I am back" in place of the last day.
* **R12.** While the days away of R11 hold the current day, the system shall give the reason "We're away" to each tick that the person takes off, with no question, and shall show the days away with a control that changes them. R27 holds for such a row too.
* **R27.** The system shall let the person choose a reason for each row apart from each other row. While a row has a reason, the system shall offer a control on that row that asks the question again, and the reason that is chosen then is the answer of the row.
* **R13.** When the reason is "Out of season", the system shall mark the product as seasonal and shall leave it out of the essentials, the extras and the reminders until a new receipt holds it.
* **R14.** When the reason is "We stopped buying it" or "We make it ourselves", the system shall leave the product out of the essentials, the extras and the reminders until a new receipt holds it. The system shall store which of the two reasons the person gave.
* **R15.** When a new receipt holds a product that R13 or R14 left out, the system shall count the habit of that product from that purchase and from no earlier one.
* **R16.** When the reason is "It's the wrong product", the system shall mark the product and shall use no purchase and no answer of it for a lifetime until the mark is taken off.
* **R17.** When the reason is "Not this time", the system shall store the answer and shall change no list and no lifetime.

**The way back**

* **R18.** The system shall show on the screen "Next order" a list "No longer suggested" with each product that R13, R14 or R16 marked, its reason, and a control "Suggest again".
* **R19.** When the person uses "Suggest again", the system shall mark the answer as taken back and shall take the mark off the product, and the product shall be in the lists as the habit rule gives it.

**The lifetime**

* **R20.** The system shall work out the expected lifetime of a product, in days, from its purchases and from the answers of R8 and R9. It shall count no day of the days away of R11 and no day between an answer "Out of season" and the next purchase of that product.
* **R21.** When the days since the last purchase of a product are 80% or more of its expected lifetime, the system shall show a reminder below the name of that product on the screen "Next order". The reminder says how many of the usual days have passed and tells the person to check what is left. The row stays at its place in its list.
* **R26.** The system shall give an expected lifetime, and so a reminder, only to a product with 3 or more measurements. A measurement is the time between two purchases of the product that follow one another, without the days that R20 leaves out.
* **R22.** The system shall leave no product out of a list because of its expected lifetime.

**The store and the command line**

* **R23.** The system shall keep the days away in the database file and in no other place: not in the text of "Copy ticked items" and not in a log.
* **R24.** The system shall ask the question in the window only. The command `qm due` shall list the same products as the screen "Next order".

The answers that R4 stores come from the person. The program reads no mail for them ([ADR 0021](/decisions/0021-store-the-extracted-items-and-not-the-mail.md)).

## What the record leaves out

* **Pictures of the kitchen.** The maintainer said that the program does not know what is cooked and what there is to eat, and that he does not know how to bring that in "unless the application was able to receive pictures from the user". It is an idea and no part of this record.
* **The product that the person changed to.** A change to another product or another size is answered with "We stopped buying it". He said: "we certainly need to figure how to shunt the user into the flow for adding new items but that flow isn't written yet".
* **The check of the ingredients after "We make it ourselves".** He asked for a look through the orders for the ingredients. A kept recipe belongs to a dish of a restaurant order and no product has one. He said: "the flow that ties together food items and recipes isn't strong enough", and chose to store the answer only.
* **The correction of a wrong product in the window.** It stays with `qm merge` ([ADR 0023](/decisions/0023-merge-receipt-names-on-a-page.md)).
* **The days of the restaurant orders.** A meal that is eaten out makes the food at home last longer. The program has those days and this record does not use them.
* **A more exact question.** He said that the question does not block "for now", and that the program "may start to ask for more accurate input" when its figures and the facts are far apart. No such question is in this record.
* **A field for free text.** The program cannot learn from it.
* **The question in the command line.** He is the only person who uses the commands.

## What could go wrong

1. The person chooses a reason by mistake. R7 marks the answer as taken back when the tick is put back, so no list and no lifetime uses it, and R18 and R19 bring back a product that left the lists.
2. A small number of answers gives an expected lifetime that is far from the facts. R26 gives no expected lifetime and no reminder to a product with fewer than 3 measurements.
3. The days away are counted as days in which the household used a product slowly. R11 and R20 leave those days out.
4. "Bought it somewhere else" has no exact day. R9 records "at most" and marks the purchase as approximate.
5. A wrong merge gives a wrong lifetime. R16 leaves a marked product out of the lifetimes.
6. One product is on the list with two names and gets two histories. No requirement answers this; the merge of [ADR 0023](/decisions/0023-merge-receipt-names-on-a-page.md) does.
7. The person stops answering. R5 stores "no reason given", and the lists are the ones of the habit rule, as today.
8. The person answers and does not place the order. The answer says what was at home on that day, so R4 keeps it.

A limit that stays: the maintainer said "we still have gaps in the recordkeeping but it may always be that way (for instance user eats out and that extends lifetime of items in inventory)". An expected lifetime is an estimate, and the screen does not show it as a fact.

## How each requirement is tested

The seam of a test in the table is the method of `App` that the screen calls, with a database in a temporary file, unless the row names another one. The products of the tests are the ones of `tests/fixtures/synthetic/`, such as "Milk, Carton - (1/2 gallon)".

| Requirement | Seam | The observation that passes or fails |
| --- | --- | --- |
| R1, R2 | The screen, by the mock-up of step 1 and by hand in step 3 | The question is below an essential or an extra whose tick was taken off, and below no other row. |
| R3 | `App`, the view of the next order | The view names nine reasons, in the order of R3. |
| R4 | `App` | After an answer, the store holds one row with the product, the day and the reason. |
| R5 | `App` | A tick that is taken off with no reason gives a row "no reason given"; the view of the next order is the same as before. |
| R6, R7 | `App` | After a tick is taken off, a reason is chosen, a second reason is chosen and the tick is put back, the store holds each of the four events with its time. The two answers are marked as taken back, and the view and each lifetime are the ones of before the first event. |
| R25 | `App` | After an answer and with no copy of the ticked items, a second `App` on the same database file reads the answer. |
| R8 | The domain function of the lifetime | A purchase on day 1 and "We still have it" on day 10 give "at least 9 days". The lists are the same. |
| R9 | The domain function of the lifetime | A purchase on day 1 and "Bought it somewhere else" on day 10 give "at most 9 days" and an approximate purchase on day 10. |
| R10 | `App` | After the reason for one product, a second tick that is taken off has "no reason given", and no lifetime changes. |
| R27 | `App`, and the screen by hand | After a second reason for a row that has one, the view has the second reason for that row, and the reason of each other row is as it was. A row with a reason has the control "change". |
| R11, R12 | `App` | The days away are stored one time. While they hold the day of the test, a tick that is taken off gets "We're away" with no question. |
| R13, R14 | `App`, and the Due use case | After the answer, no list of the next order names the product. The store names the reason that was given. |
| R15 | The Due use case | A new order with the product brings it back, and its count starts with that order. |
| R16 | The domain function of the lifetime | A marked product has no expected lifetime. |
| R17 | `App` | The row is stored. The view and each lifetime are the same. |
| R18, R19 | `App` | The view lists each marked product with its reason. After "Suggest again" the product is in the lists, and the store holds its answer with the mark "taken back". |
| R20 | The domain function of the lifetime | For a set of purchases and answers with 14 days away, the result is the result of the same set without those 14 days. The numbers are in the Runs table. |
| R21, R22 | The Due use case | With an expected lifetime of 10 days, the view has the reminder of the product on day 8 and not on day 7. The product is at the same place in its list on both days. |
| R26 | The domain function of the lifetime | A product with 2 measurements has no expected lifetime. The same product with a third measurement has one. |
| R23 | `App`, and the test of the log lines | The text of the ticked items and the log lines of a run hold no day of the days away. |
| R24 | `tests/sqlite_store.rs`, `qm due` | The command and the view name the same products after an answer of R14. |

## Runs

The 80% of R21 is a rule about a suggestion. Step 5 fills this table from a test on invented orders before the reminder is on.

| Day | Set of orders | Products with an expected lifetime | Reminders at 80% | Result |
| --- | --- | --- | --- | --- |
| | | | | |

## Consequences

* For the person: a tick that is taken off gets one question, which they can pass by. A product that the household dropped leaves the lists after one answer. The screen gets its first modal, for the days away.
* For the store: the events of the question and the days away are new data, kept for a later analysis; no event is deleted. They are from the person and from no mail. The days away say when the home is empty. The maintainer said: "users only have local copies it doesn't go anywhere else this is fine". A backup of the database file holds them too.
* For the lists: the habit rule chooses the essentials and the extras as before. R13, R14 and R22 are the only changes to what a list holds.
* For the documents: [the recommendation concept](/concepts/recommendation.md), [the schema reference](/reference/schema.md) and [the terminology](/terminology.md) change with the step that builds each part.

## The steps

One step is one pull request.

1. **The mock-up and the maintainer's answer to it.** Done on 2026-12-10. One page with the question and its nine reasons, the modal of the days away, a row with the reminder of R21, and the list "No longer suggested": https://claude.ai/artifact/RLrnSRzvyLDzyvj1YQBYUY, in `.scratch/mockup/leave-out-reasons-mockup.html`. His answers: the nine reasons on two or three lines below the row are "acceptable"; the modal "looks good"; "reminder is great!"; and 3 measurements are "fine".
2. **The store.** Done on 2026-12-10. The reasons, the events of the question and the days away in the database, with tests. No screen. R4, R5, R6, R7, R23. The tables are `leave_out_events` and `days_away`, the port is `LeaveOuts`, and the answer of a product is the function `standing_answer` of `domain::leave_out`. The tests of this step are at the seam of the store, in `tests/sqlite_store.rs` and `tests/sqlite.rs`: the methods of `App` come with the screen in step 3, and the tests of the table above at the seam `App` come with them. For R23 this step has only that the adapter writes no log line; the test of the log lines and of the copied text is of step 3.
3. **The question on the screen.** Done on 2026-12-10. R1, R2, R3, R10, R11, R12, R17, R25, R27. This step comes after step 2 and is not merged before it: the screen stores each answer from its first version. `App` has five methods for it, the use case is `application::leave_out::AskWhy`, and the tests at the seam `App` are in `tests/app.rs`. What this step does not have: the session had no browser and the shell does not build on Linux, so no one saw the screen run before the pull request, and the installer of that pull request is its first run; and R23 has no test of its own: no line of the adapter or of the use case writes a log, the view gives the days to the screen only, and the page puts only the label of a ticked row into the copied text.
4. **The products that leave the lists.** R13, R14, R15, R16, R18, R19, R24.
5. **The lifetime and the reminder.** R8, R9, R20, R26, then the Runs table, then R21 and R22.

## Open questions

* **"Not this time" again and again.** Whether the same answer for one product in several orders means something. He keeps the reason "because it's acting as a catchall for everything else", and does not yet know when he would use it. Use of the screen answers it.
* **A seasonal product in its next season.** Whether the program offers the product again when its season comes back. No answer yet.
* **A wrong product in the lists.** Whether a product with the mark of R16 also leaves the essentials and the extras until it is corrected. He said: "maybe we'll make sure not to suggest this product later".

## Alternatives

* **The answers are stored when the person copies the ticked items.** Not taken: an answer says what was at home on that day, also when the order is never placed, and a window that is closed before the copy would lose it.
* **An answer is deleted when the tick is put back.** The first text of this record. Not taken: the maintainer wants the events "for future analysis", and an event that is deleted cannot be read later.
* **"We have plenty to eat right now" for each later tick of the order.** The first text of R10, and built in step 3. Not taken: the maintainer tried it and wants a reason of its own for each item.
* **The answer as a record only, with no effect.** Not taken: a question whose answer changes nothing is a question that a person stops answering.
* **A product is held back until its expected lifetime has passed.** Not taken. The maintainer chose a reminder: at 80% of the lifetime "the program should get more insistent and suggest that the user check inventory". A product that is hidden by mistake costs more than a tick to take off.
* **The question blocks until it has an answer.** Not taken: "we can nudge but don't block for now". An answer that is forced is often a careless one.
* **"We're away" as a plain reason for each product, with no days.** Not taken: the use of the reason is to know which days to leave out, and the program would have to guess them.
* **"Out of season" as a part of "We stopped buying it".** Proposed by the session and not taken. The maintainer said: "it suggests that product lifetime can be artificially shortened by time of year".
* **No reason "Not this time".** Proposed by the session and not taken: he wants one reason for each case that the other eight do not name.
* **A question for the product that the person changed to, and a recipe for a product that the household makes.** Not taken now; see what the record leaves out.
