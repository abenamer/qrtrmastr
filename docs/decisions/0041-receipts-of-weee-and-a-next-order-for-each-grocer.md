---
type: Architecture Decision
title: Receipts of Weee, and a next order for each grocer
description: The program reads the order mail of Weee as the receipt of a second grocer; each order, product and order list belongs to one grocer; the screens "Next order" and "What we eat at home" get one tab for each grocer, with the same parts and the same rule; the fetch from Gmail reads the mail of Weee too. The risks, the open questions and the seven steps.
tags: [decision, parser, recommendation, desktop, app]
generated: { by: "process:claude-code", at: "2026-12-12T17:34:00Z" }
updated: 2026-12-15
sources:
  - id: weee-parser
    resource: ../../src/adapters/receipts/weee.rs
    title: The parser of the order mail of Weee
  - id: senders
    resource: ../../src/adapters/config.rs
    title: The sender addresses and the platform of each one
  - id: classify
    resource: ../../src/adapters/mail/classify.rs
    title: The kind of a mail from its subject
  - id: registry
    resource: ../../src/adapters/receipts/registry.rs
    title: The parsers of the receipts
  - id: outline
    resource: ../../src/adapters/receipts/outline.rs
    title: The layout of a mail with each letter and digit masked
  - id: schema
    resource: ../../migrations-sqlite/0001_schema.sql
    title: The grocery orders and the list of the platforms
  - id: adr-0009
    resource: 0009-qm-due-ranks-by-recent-habit.md
    title: ADR 0009, qm due ranks by recent habit
  - id: adr-0021
    resource: 0021-store-the-extracted-items-and-not-the-mail.md
    title: ADR 0021, store the extracted items and not the mail
  - id: adr-0034
    resource: 0034-the-window-fetches-from-gmail-for-a-person-with-an-oauth-client.md
    title: ADR 0034, the window fetches from Gmail
  - id: adr-0038
    resource: 0038-the-program-asks-why-a-suggested-product-is-left-out.md
    title: ADR 0038, the program asks why a suggested product is left out
  - id: adr-0039
    resource: 0039-the-program-compares-the-order-list-with-the-receipt.md
    title: ADR 0039, the program compares the order list with the receipt
---

# ADR 0041: Receipts of Weee, and a next order for each grocer

## Status

Accepted by the maintainer on 2026-12-12, with the word "accepted". Each of its seven steps is done.

He decided each point of the Decision in an interview with a session on 2026-12-12, and said "yes" to its summary after one change, which is R14. Of the words of the record he said: "grocers, shops, restaurants is the right division". What a mail of Weee holds is not known yet: step 3 shows its layout, and a part of the Decision can change with it.

## Context

The maintainer, on 2026-12-12: "let's set up a branch for working on receipts with this: from sayweee.com with the words 'order confirmation notification' in the subject header".

What he said of the two grocers: "the freshdirect and weee purchases should be functionally equivalent and preferably look alike as they both have the same order/receipt cycle". He chose a next order for each grocer: "next order per shop -- we'd have to figure out the UX for this as it gets more complicated".

What the program does today:

* It has one grocer. A grocery order is an order of FreshDirect: the form of its number, the lists of the next order, the habit rule ([ADR 0009](/decisions/0009-qm-due-ranks-by-recent-habit.md)) and the comparison of an order list with a receipt ([ADR 0039](/decisions/0039-the-program-compares-the-order-list-with-the-receipt.md)) read each grocery order that the store has.
* A sender is known by its exact address, and the kind of a mail by words of its subject. The store has a fixed list of platforms; another platform needs a migration.
* A product is known by the name and the size that a receipt prints. Nothing says which grocer a product is of.
* `qm outline` prints the layout of the mail of one platform with each letter and each digit masked, and stores nothing. The parsers of the other platforms were written from such a layout and from no mail.

The maintainer said that the exact address is `noreply@sayweee.com`, that the mail is in English, and that Weee sends one mail for an order: "it's just the one notification mail and that's all you get". His Takeout export has many of these mails. He orders from Weee less often than from FreshDirect.

## Decision

A grocer is a shop whose receipts give grocery orders: FreshDirect, and now Weee.

**Each thing belongs to one grocer**

* **R1.** The system shall store, for each grocery order, each product and each order list, the one grocer that it belongs to.
* **R2.** When the system first stores the grocers, it shall give each grocery order, each product and each order list of that time the grocer FreshDirect, and shall change no other value of them.
* **R3.** When the import makes a product for a line of a receipt, the system shall give the product the grocer of that receipt. A name and a size that two grocers print are two products.
* **R4.** The system shall work out the essentials, the extras, the reminders and the stocks of a grocer from the orders of that grocer only.
* **R5.** The system shall give a grocery order only an order list of the same grocer.
* **R6.** The system shall show on a tab of one grocer no order, no product and no order list of another grocer.
* **R7.** The system shall use one set of days away for each grocer: the days are of the household.

**The mail of Weee**

* **R8.** The system shall take a mail of the sender `noreply@sayweee.com` as a mail of Weee, and a mail of that sender whose subject has the words "order confirmation notification" as the receipt of an order.
* **R9.** If a mail of that sender has another subject, then the system shall store its record with the kind "unknown" and shall not read it.
* **R10.** The system shall read from a receipt of Weee the order with its number and its day, and each item with its name, its quantity and its price.
* **R11.** If the prices of the items of a receipt of Weee do not sum to its subtotal, then the system shall store the order as an order that does not reconcile. If the system cannot read the receipt, then it shall store a failed attempt and no order.
* **R12.** The system shall store of a mail of Weee the items that it reads, and no subject and no body ([ADR 0021](/decisions/0021-store-the-extracted-items-and-not-the-mail.md)). It shall store one order for a mail that it gets two times.

**The screens**

* **R13.** The screen "Next order" shall have one tab for each grocer. Each tab shall have each part of the screen for that grocer: the lists, "I'm ready to order", the sentences of the order lists that wait, the question about an order with no receipt, and the lines that a receipt does not have.
* **R14.** The screen "What we eat at home" shall have the same tabs. Each tab shall list the products of that grocer only, and a tick shall add the product to the next order of that grocer.
* **R15.** The system shall use the habit rule with the same numbers for each grocer.

**The fetch from Gmail and the command line**

* **R16.** The fetch from Gmail of the window shall read the mail of the sender of R8 too, and the statement of its risk shall name the two grocers.
* **R17.** `qm outline` shall print the layouts of the mail of Weee when the platform is `weee`.
* **R18.** The other commands shall work on the orders of FreshDirect, as before this record. One command changed on 2026-12-13, on the word of the maintainer ("let's do merging weee names"): `qm merge --grocer weee` shows and merges the names of Weee. Without the option the command is of FreshDirect, as before.

## What the record leaves out

* **One list of what the household eats from both grocers.** A first form of R14 was one list with the grocer on each row and a filter. The maintainer then said: "What we eat at home may need to be changed to What we eat from Freshdirect and What we eat from Weee", and chose the tabs. With the tabs there is no list of both.
* **A third grocer, and a way for a person to add one.** The record is for Weee.
* **A next order for each grocer in the command line.** R18 keeps the commands as they are; he is the only person who uses them.
* **A later mail of Weee**, such as one for money that is paid back. He said that there is none.
* **Another rule for a grocer with few orders.** A session said that the habit rule can name too many essentials for a shop with a small number of orders. He said: "same rule for weee -- if i get annoyed that's a me problem".

## What could go wrong

1. **A Weee order is counted for FreshDirect.** This is the largest risk: the maintainer said "i assume there will be sayweee orders leaking into the UX", and then "we need any new weee data to fall into a weee bucket". R1 to R6 are the answer, and step 1 builds them before a Weee order can be stored. The test of step 5: after an import of a Weee order, the next order of FreshDirect is the one of before.
2. The parser reads a mail of Weee wrongly. R11 stores an order that does not reconcile as such, and a mail that cannot be read as a failed attempt; the report of the import counts both.
3. Weee changes the layout of its mail. The new mail is not read and is counted. The parser has a version, and a new layout gets a new version.
4. A mail of Weee that is no order has a subject of that kind. R8 and R9 take only the words of R8 as a receipt.
5. One order comes two times, from a Takeout export and from Gmail. R12 stores it one time.
6. The number of an order of Weee does not have the form of a number of FreshDirect. R1 stores the grocer with the order, and each grocer has the form of its own number.
7. One name is on the receipts of both grocers. R3 makes two products.
8. The data of today. R2 gives each thing the grocer FreshDirect, and nothing is read again.
9. The mail of Weee does not hold a thing that the program needs, such as the day of the delivery or the size of an item. The layout of step 3 shows it. The session then stops and asks the maintainer before it builds another way.

## How each requirement is tested

The seam of a test in the table is a method of `App` or a use case over `SqliteStore`, with a database in memory or in a temporary file and the receipts of `tests/fixtures/synthetic/`, unless the row names another one. The receipt of Weee in the tests is made for the tests from the layout of step 3, with invented products.

| Requirement | Seam | The observation that passes or fails |
| --- | --- | --- |
| R1, R2 | `tests/sqlite.rs`, with a database of before the migration | After the migration each order, product and order list has the grocer `freshdirect`, and each other value is the one of before. |
| R3 | The import, over the store | A receipt of each grocer with one name and size gives two products, each with its grocer. |
| R4, R6 | `App` | After an import of a Weee order, the view of the next order of FreshDirect is equal to the view of before. The view of Weee has the products of that order and none of FreshDirect. |
| R5 | The pairing, over the store | With an order list of each grocer that waits, a receipt of Weee gets the list of Weee, and the list of FreshDirect still waits. |
| R7 | `App` | With days away that hold the day, a tick that is taken off on each tab gets the reason "We're away". |
| R8, R9 | The classification of a mail | A mail of the sender with the words is a receipt of Weee; one with another subject is of the kind "unknown"; a mail of another sender with the words is not a mail of Weee. |
| R10, R11 | The parser, on the receipt of the tests | The order has its number, its day and each item. A receipt with one price changed does not reconcile. A page with no table of items is a failed attempt. The numbers on the stored orders are in the Runs table. |
| R12 | The import, over the store | The table of the messages has no subject and no body. A second import of the same mail stores no second order. |
| R13, R14 | The screen, by the mock-up of step 4 and by hand; `App` for the content of a tab | Each screen has two tabs. The view of a tab has only the things of its grocer, and a tick on the tab of Weee makes an addition of Weee. |
| R15 | `App` | With the same orders for each grocer, the two views have the same essentials and extras. |
| R16 | `App`, with the addresses of Google of a test | The fetch asks for the mail of both senders. The page has the statement of the risk word for word. |
| R17 | `tests/cli.rs` | `qm outline --platform weee` prints layouts and stores nothing. |
| R18 | `tests/cli.rs` | After an import of a Weee order, `qm due` prints what it printed before. |

## Runs

The parser of Weee is a parser version, and the habit rule for a second grocer is a rule about suggestions. Step 5 fills the first table from the stored orders of the maintainer, and step 6 fills the second one. The second table is a record and no condition: he chose the rule.

| Day | Parser and version | Mails of Weee | Orders | That reconcile | Not read |
| --- | --- | --- | --- | --- | --- |
| 2026-12-13 | `weee_receipt` 1 | 25 receipts of 117 mails | 25 | 24 | 0 |
| 2026-12-13, with the check of a coupon on a line | `weee_receipt` 1 | 25 receipts of 117 mails | 25 | 25 | 0 |

The maintainer ran `qm import` over his Takeout export, and the counts are of his store: 25 orders with 172 lines, and 92 mails of another subject that are not read. One order does not reconcile: its lines sum to $106.89 and its subtotal is $108.60, and no row of it was left unread. He then gave the table of that mail: its coupon is $1.71, the gap. Weee prints a coupon in two ways: the prices of the lines as they are before the coupon, or with the coupon taken off a line, and then the lines sum to the subtotal without the coupon. The check of the amounts takes both since that day: the lines sum to the subtotal, or to the subtotal without the discount; the check of the amount paid did not change. The next import of the maintainer read that order again, and it reconciles: the second row. The parser was tested on made-up pages of the three designs before this run. A first form of it read none of the 25 mails: it looked for the words "Order number", and the mail prints "Order details".

| Day | Grocer | Orders | Essentials | Extras |
| --- | --- | --- | --- | --- |
| 2026-12-13 | FreshDirect | 516 | 11 | 10 |
| 2026-12-13 | Weee | 25 | 4 | 10 |

The numbers are of the window of the maintainer, after a Takeout import in it. He said of the tab of Weee: "the Weee essentials are not bad at all". The count of a product on "Next order" is of each size of its name together (ADR 0010): Weee printed one pack of tea in four ways, and the screen counts them as one item.

## Consequences

* For the person: Weee is a second grocer with the whole cycle of FreshDirect. The two screens have a tab for each grocer; the screen of FreshDirect is as it is today, on its tab.
* For the store: one more platform, and the grocer of each order, product and order list. A migration adds them; it reads no mail again.
* For the fetch from Gmail: it reads the mail of one more sender. [ADR 0034](/decisions/0034-the-window-fetches-from-gmail-for-a-person-with-an-oauth-client.md) asks for the heavier review of each change of the fetch, and for the statement of the risk in the same change.
* For the checks: the parser of Weee reads bytes of another party, so it gets a fuzz target and seeds, as each reader of outside bytes has.
* For the documents: the import concept, the identity concept, the recommendation concept, the schema reference, the configuration reference and the terminology change with the step that builds each part.

## The steps

One step is one pull request, apart from step 3. A step that changes a screen gives an installer, and the maintainer tries it before the step is merged.

1. **The grocer of each thing.** Done on 2026-12-12. R1, R2, R4, R5, R6, R7, R18. The migration `0007_grocers.sql` adds the grocer to the orders, the products, the aliases, the additions and the order lists, with FreshDirect for each row of before; it adds columns and rebuilds no table. Each query of a next order takes a grocer: the purchases, the days of the deliveries, the products, the additions, the events of the question "Why?", and the order lists. A use case reads the first grocer, FreshDirect, when its caller names no other, so each command and each screen is as before; step 6 names the grocer of a tab. The pairing gives an order only a list of its grocer. Two things of the Decision are not in this step and are of a later one: one name and size at two grocers as two products (R3) needs the key of the aliases with the grocer in it, which is a table that must be made again, and step 2 makes a table again for the list of the platforms, so both are there; and a number of an order of Weee in a form of its own (risk 6) is of step 5, with the parser. Each order, product and order list gets its grocer, each thing of today is of FreshDirect, and each screen and each command asks for the things of one grocer. Nothing that a person sees changes. This step is before each other one, so that no Weee order is stored without its grocer.
2. **Weee as a platform.** Done on 2026-12-12. R8, R9, R17. The sender and the words of the subject, and no parser: a mail of Weee is stored as a record that is not read yet. The migration `0008_weee_platform.sql` makes two tables again, each row kept: the messages take the platform `weee`, and the key of an alias is the grocer, the name and the size. The import gives the grocer of the receipt, and writes it on the order, the product and the alias. The program switches the enforcement of the references off while the migrations run, and checks each reference after them ([the schema](/reference/schema.md)). The fetch from Gmail does not search for the mail of Weee before step 7: the sender is left out of its search.
3. **The layout.** The maintainer runs `qm outline --takeout <his export> --platform weee` and gives the session what it prints: letters and digits are masked. No pull request. When the layout does not hold a thing of R10, the session asks him. Done on 2026-12-12. The maintainer ran the outline over his export: 25 order mails from 2021-01 to 2026-09, in three designs. From 2021-01 to 2021-07, a table of the items with no line "Items" and totals with a colon. From 2021-09 to 2023-05, the line "Items" and a table "Ordered items, Quantity, Price". Since 2023-12, offers of other products first, then the line "Items", and for each item a line with the name and a line with the quantity and the price. Each design prints the number of the order (8 or 9 digits), the day of the order, the day of the delivery, and the totals. Two pictures of his of the second design gave the labels "Shipping", "Tips" and "Coupon", and showed that the price is the price of one piece and that the subtotal, the shipping and the tips without the coupon are the amount paid. The size is the end of the name with no sign before it. He said of the three designs: "learn all of them".
4. **The mock-up and the maintainer's answer to it.** Done on 2026-12-13. The two screens with their tabs. Nothing of a screen is built before his answer. He said of the mock-up: "grocer tabs looks good". It shows: a tab is plain text with a line under the open one, in the colours that the window has; a tab says "waiting for a receipt" while an order list of its grocer waits; "I'm ready to order from Weee" holds the tab of Weee only; and a tab of a grocer with too few orders for a habit says why it has no essentials.
5. **The parser of Weee.** Done on 2026-12-13, with the first row of the Runs table. R3, R10, R11, R12, with its fuzz target and the first Runs table. The orders of Weee are stored with their grocer; no screen shows them yet, and the screens of FreshDirect are as before. The parser `weee_receipt`, version 1, reads the page as lines of cells and not as the tags of one design, so one parser reads the three designs. An item is a row of three cells, or a line "quantity price" below the line of its name; nothing above the head of the items is an item. A line with an amount below zero is a discount, and the migration `0009_order_discount.sql` adds its column to the orders. The number of an order has the form of its grocer: 11 or 13 digits of FreshDirect, 8 to 10 of Weee, so one number is of one grocer and stays the key of an order. A name of Weee is split into the name and the size at its end by a rule of its own. The page of the merges lists the aliases of FreshDirect, and the store refuses a move to a product of another grocer. The fuzz target `receipt` runs the parser too, with two seeds.
6. **The tabs.** Done on 2026-12-13: the maintainer tried the installer, and the second Runs table has what his window showed. R13, R14, R15. The window keeps the grocer whose tab is open, FreshDirect at its start, and each method of the two screens works on that grocer: the lists by the habit rule with the same numbers, the additions, the question "Why?", the order lists and their receipts, and the products of "What we eat at home". The page opens a tab with `show_grocer` and loads the screen again. The screen "Recipes" is of FreshDirect, with its prices and its additions, and opens that tab: the record did not decide recipes for a second grocer. The sentence of an order list that waits names its grocer: "Your Weee order on ... is waiting for a receipt".
7. **The fetch from Gmail.** Done on 2026-12-13, and merged on that day at the word of the maintainer. Not shown on his mailbox: he had no new order mail of Weee on that day, and the fetch after his next order of Weee is the first run on real mail. R16, with the heavier review of ADR 0034. The fetch asks Gmail for the mail of each sender of the import, the one of Weee too, in the window and in `qm fetch`. The statement of the risk names the two grocers: its second sentence about the mail is "The program asks Gmail for the mail of the senders of receipts, of the grocers FreshDirect and Weee and of restaurant platforms, and stores only the items that it finds, but the permission is for all your mail." Each other word of the statement is as ADR 0034 has it. The sender of Weee also sends mail that is no order; the fetch reads those mails and stores a record of each with the kind "unknown" and nothing of their text, as a Takeout import does (R9).

## What a later step must do before an order of Weee is stored

The review of step 1 read each query of the program and found no place where the two grocers mix today, because each row is of FreshDirect and nothing writes another grocer. It named the places that mix them when an order of Weee is there. Each one is of a step of this record, and that step is not done without it:

* **Step 2, done: the key of an alias has the grocer.** The import finds an alias by the name and the size and writes no grocer. A line of Weee with a name and a size of FreshDirect would get the product of FreshDirect. The alias gets the key grocer, name and size, which needs the table made again, and the import gives and writes the grocer of the receipt.
* **Step 5, done: a merge is of one grocer.** The merge page lists the aliases of each grocer, and a move can point an alias of one grocer at a product of the other. Until the open question below has an answer, the program refuses such a move and suggests none.
* **Step 5, done: the number of an order has the form of its grocer.** The type of an order number takes the form of FreshDirect only. One number of Weee in another form would make the read of the orders with no pairing fail, and the pairing of FreshDirect would stop with no word, because a pairing that fails does not make an import fail.
* **Step 5, done: the name of a product is of its grocer.** A product is of one grocer and no alias moves to a product of another grocer, so the lines of a product are of its grocer. The latest name of a product is read from the lines of each grocer.

## Open questions

* **What a mail of Weee holds.** Answered on 2026-12-12 by step 3; the steps say what it found. Open: a mail with a tax, which no mail that was seen has, and how a mail prints Weee points that pay a part of an order.
* **A merge of a product of Weee with one of FreshDirect.** The maintainer joins two names that are one item to him ([ADR 0023](/decisions/0023-merge-receipt-names-on-a-page.md)). The interview did not say if a product of one grocer can be joined with one of the other, and what a tab then suggests. Until it has an answer, a merge is of the products of one grocer. Since 2026-12-13 the names of Weee are merged with each other, with the page and the rules of FreshDirect: the maintainer ran a count over his store that showed names of one product of one size under two names, such as a name with the word "Deal" before it. A merge of a name of one grocer with a name of the other is still open.
* **The look of the tabs.** Answered on 2026-12-13 by the mock-up of step 4.

## Alternatives

* **The history of Weee only, and a next order for FreshDirect only.** Proposed by the session as a first form. Not taken: he wants the two grocers equal.
* **One household with the purchases of both grocers in one next order.** Not taken: a next order would suggest a product that the grocer of that order does not sell.
* **Two records: the parser, then the screens.** Proposed by the session. Not taken: to the maintainer it is one thing. The steps keep the order: the parser is built before the tabs.
* **One entry in the list at the side for each grocer, or one long screen with both.** Not taken: he chose the tabs, "for now".
* **A product is of no grocer, and one name is one product.** The state of today. Not taken: "products belong to the shop it was bought from".
