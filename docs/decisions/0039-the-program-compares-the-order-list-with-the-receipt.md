---
type: Architecture Decision
title: The program compares the order list with the receipt
description: The person says "I'm ready to order" and the ticked rows are stored as an order list; the window records when it is opened and asks the person to read new receipts; the next receipt is compared with the list, and the screen asks about each line of the list that the receipt does not have. What is stored, what is asked, the known limits, and the five steps.
tags: [decision, recommendation, desktop, app]
generated: { by: "process:claude-code", at: "2026-12-10T16:40:00Z" }
updated: 2026-12-15
sources:
  - id: screen
    resource: ../../app/ui/app.js
    title: The screens of the window, with the control "Copy ticked items"
  - id: adapter
    resource: ../../src/adapters/app/mod.rs
    title: The inbound adapter of the window
  - id: adr-0042
    resource: 0042-the-program-asks-if-a-close-product-was-bought-in-place-of-a-line.md
    title: ADR 0042, the program asks if a close product was bought in place of a line
  - id: adr-0038
    resource: 0038-the-program-asks-why-a-suggested-product-is-left-out.md
    title: ADR 0038, the program asks why a suggested product is left out
  - id: adr-0034
    resource: 0034-the-window-fetches-from-gmail-for-a-person-with-an-oauth-client.md
    title: ADR 0034, the window fetches from Gmail
  - id: adr-0033
    resource: 0033-the-desktop-window-is-a-thin-tauri-shell.md
    title: ADR 0033, the desktop window is a thin Tauri shell
  - id: adr-0030
    resource: 0030-the-basket-of-a-dish.md
    title: ADR 0030, the basket of a dish, with the loose match of a thing and a product
  - id: adr-0023
    resource: 0023-merge-receipt-names-on-a-page.md
    title: ADR 0023, merge receipt names on a page
  - id: adr-0022
    resource: 0022-three-more-rows-of-a-freshdirect-receipt.md
    title: ADR 0022, a substitution is a purchase of the product that arrived
---

# ADR 0039: The program compares the order list with the receipt

## Status

Accepted by the maintainer on 2026-12-10. Each of its five steps is built.

He decided each point of the Decision in an interview with a session on 2026-12-10, said "yes" to its summary, and accepted the record on the same day with the word "accepted". He asked to see each screen of it before it is built, and answered the mock-up of step 1 on the same day: the page "looks reasaonable", and he took no part out. The points that are still open are in the Open questions, and none of them is a requirement.

## Context

The maintainer, on 2026-12-10, while he tried the question "Why?" of [ADR 0038](/decisions/0038-the-program-asks-why-a-suggested-product-is-left-out.md): "we need to tie all these decisions into a loop but save this for another feature branch". His description:

* "User ticks food items".
* "user clicks on Copy ticked items should instead say 'I'm ready to order' (list is created with 1 item per line) and is saved to the database with a date of when the list was created".
* "New receipt is seen and the previously saved list is compared to it".
* "when user goes back to Next Order, the system shows any discrepancies between the ready to order list and next grocery receipt. The assumption is that the order list is a subset of whatever is on the grocery receipt. If the order list has an item not in the grocery receipt -- system should ask if the user forgot".

What the program does today:

* The control "Copy ticked items" of the screen "Next order" makes a text in the page from each ticked row: the essentials, the extras, the reminders and the additions, one line for each. The program stores nothing of it.
* The answers of ADR 0038 say what the person intended. No record says what the person then bought from a list.
* The program learns of a receipt when the person imports a Takeout export or fetches from Gmail ([ADR 0034](/decisions/0034-the-window-fetches-from-gmail-for-a-person-with-an-oauth-client.md)). It does not record when the window was opened or when the receipts were last read.
* Each line of a receipt is a purchase of one product. A substitution is a purchase of the product that arrived ([ADR 0022](/decisions/0022-three-more-rows-of-a-freshdirect-receipt.md)).

The program has no connection to the shop, so it cannot know when an order is placed. The maintainer's words for the rule that follows from it: the program "needs to know the state of use by the user and when otherwise it'll easily go out of sync".

## Decision

An order list is the ticked rows that a person saved. A sync is an import of a Takeout export or a fetch from Gmail that ended.

**The order list**

* **R1.** The system shall name the control that makes the text of the ticked rows "I'm ready to order".
* **R2.** When the person uses "I'm ready to order", the system shall store an order list with the day and the time, and one line for each ticked row: its text, its quantity, its product when the program knows it, and the list that the row was in. The system shall then show the text of the lines for a copy, as before this record.
* **R3.** While an order list waits for its receipt, the system shall show the control with the word "Ordered" and without use, and shall let the person change no tick and no addition of the screen "Next order". The system shall say above the lists, for each order list that waits for the receipt of an order that was placed, one sentence with the day and the time at which the list was stored, in this form: "Your order on 12/25/2026 at 3 PM is waiting for a receipt".
* **R4.** While an order list waits for its receipt, the system shall offer two controls: "Change what I ordered" and "Start another order".
* **R5.** When the person uses "Change what I ordered", the system shall say three things before it changes the screen: that the control is for an order that is not placed yet; that a change after the order is placed makes the later comparison wrong; and that the program asks because it has no connection to the receipts of the shop yet.
* **R6.** When the person goes on after the words of R5, the system shall let the person change the ticks again. When the person then uses "I'm ready to order", the system shall store a new order list and shall mark the earlier one as replaced.
* **R7.** When the person uses "Start another order", the system shall keep the order list that waits, and shall give the screen "Next order" for a new order list.
* **R8.** The system shall delete no order list, no line and no answer of this record.

**The use of the window and the sync**

* **R9.** The system shall store the day and the time of each opening of the window, and the day and the time at which each sync ended.
* **R10.** When the window opens and the last sync ended on an earlier day, or no sync ended yet, the system shall show on the screen "Next order" how many days ago the window was last opened and how many days ago the receipts were last read, with a control "Read new receipts".
* **R11.** When the person uses "Read new receipts", the system shall start the fetch from Gmail when a sign-in is stored, and shall show the steps of the Takeout export when none is stored.
* **R12.** The system shall keep each control of the screen in use while the line of R10 is shown.

**The receipt of an order list**

* **R13.** When a sync stores new grocery orders, the system shall take them in the order of their delivery dates, and shall give each one the oldest order list that waits and that was stored on or before the delivery date.
* **R14.** If no order list waits that was stored on or before the delivery date of a new grocery order, then the system shall mark that order "no list" and shall compare it with nothing.
* **R15.** When an order list gets its receipt, the system shall no longer hold the screen of R3 for that list.
* **R16.** When a sync ended and an order list that was stored 24 hours ago or earlier still has no receipt, the system shall ask "Did you place the order?" with the day of the list and two answers: "Yes, it's still coming" and "No, I didn't order".
* **R17.** When the answer is "Yes, it's still coming", the system shall keep the order list waiting and shall ask again only after a later sync.
* **R18.** When the answer is "No, I didn't order", the system shall mark the order list "not ordered", shall give it no receipt after that, and shall no longer hold the screen of R3 for it.

**The comparison**

* **R19.** The system shall count a line of an order list as bought when the receipt has a purchase of the product of the line. Two names that the person merged are one product ([ADR 0023](/decisions/0023-merge-receipt-names-on-a-page.md)).
* **R20.** When the receipt has no purchase of the product of a line and has a purchase of a product with the same name and another size, the system shall count the line as bought and shall record "bought in another size".
* **R21.** When a line has no product, the system shall count it as bought when the words of the line name a line of the receipt, by the match of a thing and a product of [ADR 0030](/decisions/0030-the-basket-of-a-dish.md).
* **R22.** The system shall store, for each receipt that it compared, which of its purchases were on no line of the order list. It shall ask nothing about them and shall show nothing of them.

**The differences**

* **R23.** When a comparison finds lines that are not bought, the system shall show them on the screen "Next order" above the lists, under the day of their order list, with how many they are.
* **R24.** The system shall offer two answers for each such line and no other: "I forgot" and "The shop didn't have it". The system shall store the answer of a line, and shall offer a control on the line that asks again.
* **R25.** If the person gives a line no answer, then the system shall store "no reason given" for it, and each other control of the screen shall work.
* **R26.** When a line has one of the two answers, the system shall offer the control "Add to next order" on that line. When the product of the line is an essential of the next order, the system shall say so and shall offer no control. The system shall add no item by itself.
* **R27.** The system shall show the lines of R23 until the person uses "Done with this order", and shall not show them after that. The first text of this record also ended them when each line had an answer; the control of R26 comes after an answer, so the lines stay for it.

**The store and the command line**

* **R28.** The system shall keep the times of R9 in the database file and in no log.
* **R29.** The system shall offer nothing of this record in the command line.

## What the record leaves out

* **A sync over IMAP.** The maintainer named it as "a future feature". The sync is the Takeout import or the fetch from Gmail.
* **A picture of a receipt.** "in a future feature user can take a picture of receipt and upload it".
* **A receipt that the person gives to an order list by hand.** For an order that was placed without the control, and for a receipt that went to the wrong list: "user can map the receipt back to the order in a future feature but this is a pain in the ass to program and to use so let's leave this for now".
* **The mail that says that an order was placed.** The program stores that such a mail is there and does not read it. This record adds no reader.
* **The nine reasons of ADR 0038 for a line that is not bought.** His first description was that the system "present all the reasons again". In the interview he chose two answers: "either forgot or shop doesn't have it -- i'm assuming user really did want to order but things intervened".
* **A question about a purchase that was on no line.** "we should just store them as part of their history". The purchases are in the history as each purchase is, and the habit rule suggests a product that is bought often.
* **A day after which an order list ends by itself.** A session proposed 14 days. He said: "i don't know if 14 days makes a lot of sense since the app will be frequently closed and opened". R16 asks the person.

## What could go wrong

1. The person uses "I'm ready to order" and places no order. R16 asks after a sync, and R18 ends the list.
2. The person places an order without the control. R14 marks the receipt "no list". A receipt for a list by hand is left out.
3. The person changes the order list after the order is placed. R5 says not to; the program cannot know. The maintainer: "this is a known bug for now and can't be fixed without better syncing". R8 keeps the earlier list.
4. The person changes the order at the site of the shop. A thing that was taken off there is a line that is not bought, and neither answer of R24 is true for it. The maintainer: "this is a known gap and would require me to use the application more in order to get a sense of what the user is up when this happens".
5. A receipt gets the wrong order list, when two lists wait and one order was not placed. R18 ends the list that was not ordered. The maintainer on R13: "Let's try this for now but I don't think this will work easily."
6. The match of R20 or R21 is wrong: the screen asks about a thing that was bought, or does not ask about a thing that was not. The rules are a first form; see the Open questions.
7. The person does not sync. The order lists wait, R10 says so each time the window opens, and R7 keeps the screen in use.
8. The screen "Next order" has too much on it. Step 1 is the mock-up, and a thing that the maintainer takes out there is not built.

## How each requirement is tested

The seam of a test in the table is a method of `App` with a database in a temporary file and the receipts of `tests/fixtures/synthetic/`, unless the row names another one.

| Requirement | Seam | The observation that passes or fails |
| --- | --- | --- |
| R1, R3, R4, R5 | The screen, by the mock-up of step 1 and by hand in step 4 | The words of the control, the locked rows, the two controls and the three statements are on the screen. |
| R2 | `App` | After the control, the store holds one order list with the day and one line for each ticked row; a line of an essential has its product. The view has the text. |
| R6, R8 | `App` | After a change and a second use of the control, the store holds both order lists, and the first one is marked as replaced. |
| R7 | `App` | After "Start another order" the view has rows that can be ticked, and the store holds the first order list as waiting. |
| R9, R28 | `App`, and the store | After two openings and one sync, the store holds two openings and one end of a sync. No log line of the run holds a time of them. |
| R10, R12 | `App` | With a sync that ended on the day before, the view has the line with "1 day"; with a sync of the same day, it has none. |
| R11 | `App` | With a stored sign-in the control starts the fetch; with none, the view names the steps of the export. |
| R13, R15 | `App` | With two order lists that wait and one import of two receipts, each list has the receipt of its turn, and the view holds no screen of R3. |
| R14 | `App` | A receipt with a delivery date before the first order list is marked "no list". |
| R16, R17, R18 | `App` | After a sync with no receipt, the view asks for an order list of 25 hours and not for one of 23 hours. After "yes", the next view does not ask and the one after a later sync does. After "no", the list is "not ordered" and a later receipt does not get it. |
| R19, R20, R21 | The domain function of the comparison | A line with the product of a purchase is bought. A line whose product has another size on the receipt is bought, with the mark. A line with no product and the words of a purchase is bought. A line with none of the three is not bought. |
| R22 | `App` | The store names each purchase of the receipt that was on no line; the view has none of them. |
| R23, R27 | `App` | The view has the lines that are not bought under the day of their list. After "Done with this order" the view has none, and the answers are in the store. |
| R24, R25 | `App` | The view offers two answers. The store holds the answer that was given, and "no reason given" for a line without one. |
| R26 | `App` | After an answer the line has the control; after its use the next order has an addition with the text of the line. A line whose product is an essential has no control. |
| R29 | `tests/cli.rs` | The list of the commands is the one of before this record. |

## Consequences

* For the person: the control at the end of the screen has a new name and a new effect: the screen is locked until the receipt is read. The screen "Next order" gets up to three things above its lists: the line of the sync, the question of R16, and the lines that were not bought.
* For the store: the order lists and their lines, the openings of the window, the ends of the syncs, the comparisons and the answers are new data. They come from the person and from receipts that are read already; no new part of a mail is read. The openings say on which days the person was at the computer; the database file and its backups hold them.
* For a later analysis: an order list and its receipt say, for each suggestion, if it was bought. This is the first record of an outcome in the program. Step 5 of ADR 0038, the lifetime and the reminder, can be tested on it.
* For the documents: the application concept, the schema reference and the terminology change with the step that builds each part.

## The steps

One step is one pull request. A step that changes the screen gives an installer, and the maintainer tries it before the step is merged.

1. **The mock-up and the maintainer's answer to it.** Done on 2026-12-10: https://claude.ai/artifact/GYfnHdCD1h62rrUgCTKqmt, in `.scratch/mockup/ready-to-order-mockup.html`. His answer to the whole page: "ok this looks reasaonable". He took nothing out. So the parts are built as the page has them: the three controls in one line with a sentence that says which is for what; the words of R5 in a modal; the line of the sync and the question of R16 as lines above the lists; and the lines that were not bought as a section above the lists. One page with each state: the line of the sync, "I'm ready to order", the locked screen with "Ordered", "Change what I ordered" and "Start another order", the question of R16, and the lines that were not bought. Nothing is built before his answer, and a thing that he takes out is taken out of this record.
2. **The store.** Done on 2026-12-10. The order lists and their lines, the openings, the ends of the syncs, the comparisons and the answers, with tests. No screen. R8, R28. The migration `0004_order_lists.sql` makes the seven tables. The domain has the states of an order list with their transitions, a line and a list in `domain::order_list`, and four more lists of values. The ports `OrderLists` and `Usage` store and read a list and its state, an opening and the end of a sync. The tables of the comparison and of the answers have no port yet: step 5 adds the methods that it needs, so that no method is written before its use. The tests are at the seam of the store.
3. **The line of the sync.** Done on 2026-12-10. R9, R10, R11, R12. The shell tells the program when the window opens (`App::window_opened`), and an import or a fetch that ends stores a sync. The view of the next order has the line when no sync ended on the day of the screen; `domain::usage::SyncLine` counts the days, and a time is a day in the time zone of the computer. "Read new receipts" goes to the screen "Get your receipts", and starts the fetch from Gmail there when a client and a sign-in are stored. For a person with a sign-in the window fetches by itself when it opens, as before this record, so the line is on the screen only until that fetch ends. What this step does not have: no one saw the line on a screen before the pull request, because the session has no browser and the shell does not build on Linux; R28 has no test of its own, and holds because no line of the code writes a time to a log.
4. **"I'm ready to order".** Done on 2026-12-10. R1 to R7. The page names each ticked row by its list and its number, and the program writes the text of each line from its own lists: no text of the page is stored. An order list that waits holds the screen until the person sets it aside; the migration `0005_order_list_set_aside.sql` adds why a list was set aside, "changing" or "another", so that the state is the same when the window opens again. While a list holds the screen, the program refuses a tick that is taken off or put back, an addition and its removal, also from the screens "Recipes" and "What we eat at home", with words that name the two controls. A reason for a product that was left out, and the days away, can still be given: they are answers, and no change of the list. A row that the page names two times is one line; an addition and an essential of one product are two lines, which step 5 takes into account. A list that was set aside with "Change what I ordered" is marked as replaced when the next list is stored; when no list is stored after it, it keeps waiting, because the order was not changed. The maintainer tried the installer on 2026-12-11 and said: "maybe when something is ordered the program should say 'Waiting for order receipt' so it's clear that the program isn't just locking things for no reason"; and then: "it should be something like 'Your order on 12/25/2026 at 3 PM is waiting for a receipt' and it does this for all orders". R3 has that form now: one sentence for each order list that waits, also for one that was set aside with "Start another order", and none for a list that the person changes. What this step does not have: no one saw the screen before the pull request; and while the screen is held, the rows show the ticks of the program and not the ticks of the stored list, whose lines are in the text for the copy.
5. **The comparison.** R13 to R27, R29. It is built in two parts, each one pull request, so that the part with no screen is small.
   * **Part 1, the pairing and the comparison.** Done on 2026-12-11. R13, R14, R15, R19, R20, R21, R22. After an import or a fetch of the window, each grocery order that has no pairing gets the oldest order list that waits and that was stored on or before the day of its delivery; the two are compared by `domain::order_list::compare`, and one transaction stores the pairing, how the receipt has each line, the products that no line names, and the end of the wait of the list. An order with no such list is marked as an order with no list; on the first run this is each order that the store has. A list that the person changes gets no receipt. The screen of step 4 is free when its list gets a receipt, with no control. Nothing shows the result yet.
   * **Part 2, the differences and the question.** Done on 2026-12-11. R16, R17, R18, R23 to R27, R29. The view of the next order has the question "Did you place the order?" for the oldest order list that waits, was stored 24 hours ago or earlier and has no receipt after a sync; `StoredOrderList::asks_if_placed` is the rule, and the migration `0006_order_list_still_coming.sql` adds the time of "Yes, it's still coming", so that the screen asks again only after a later sync. The view has the lines that were not bought for each compared list, with the two answers, "change", and "Add to next order", which makes an addition with the reason "ran out, need to replace". `App` has five methods for it, and the shell passes their values through. One point is not as R27 says: the lines stay until the person uses "Done with this order", also when each line has an answer, because the control of R26 comes after the answer and would go with the lines. R29 holds with no change: no command of the command line was added. The first form of R16 waited 3 days. The maintainer said on 2026-12-12: "can the user be nudged after 24 hours of user hitting the 'I'm ready to order' button? I think 3 days is too long and the user can ignore the notification if need be"; R16 has 24 hours now, counted from the time at which the list was stored. What this part does not have: no one saw the screen before the pull request.

## Open questions

* **The match of R19 to R21.** He said: "this will require some more experience with the way receipts are made -- i think it's fine for now but real-world data is obviously needed". Some orders with the comparison answer it. The first one, delivered on 2026-12-13 and read in a copy of his store on 2026-12-14: of eight lines, four were bought as their product and two in another size, each rightly; two were not on the receipt, and for each the receipt had a close product of another name on no line. R20 holds on that order, and no rule finds a close product: [ADR 0042](/decisions/0042-the-program-asks-if-a-close-product-was-bought-in-place-of-a-line.md) proposes one. The order had no line that the person typed, so it says nothing of R21.
* **The pairing of R13.** He doubts that it holds. On 2026-12-14 he said of his first order with an order list: "Paired correctly"; six order lists of trials were set aside before it and got nothing. One order is one answer. Use answers it; the way out is a receipt for a list by hand, which is left out.

## Alternatives

* **The answers are the record, and no list is stored.** The state of before this record. Not taken: an answer says what the person intended, and nothing says what was bought.
* **Each use of the control stores a list, with no lock.** Proposed by the session. Not taken: the maintainer wants one clear state, "Ordered", and a control with a warning to leave it.
* **An order list ends after 14 days.** Not taken; see what the record leaves out.
* **The nine reasons for a line that is not bought, and one more for the shop.** Proposed by the session. Not taken: he chose two answers.
* **A line "7 more items were on the receipt".** Proposed by the session. Not taken: the purchases are stored and not shown.
* **The comparison before the line of the sync.** Not taken: a comparison says nothing while the program does not know if its receipts are current.
