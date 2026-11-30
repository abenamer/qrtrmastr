---
type: Architecture Decision
title: The dishes of a Seamless receipt
description: Why the program reads the restaurant, the day and each dish with its price from a Seamless or Grubhub receipt and nothing else, how the parser was written from masked outlines, where the orders are stored, and the counts on the mail of the maintainer.
tags: [decision, parsing, restaurants]
generated: { by: "process:claude-code", at: "2026-11-29T20:00:00Z" }
updated: 2026-11-29
sources:
  - id: parser
    resource: ../../src/adapters/receipts/seamless.rs
    title: The parser of a Seamless receipt, version 2
  - id: domain
    resource: ../../src/domain/meal.rs
    title: A restaurant order and its dishes
  - id: use-case
    resource: ../../src/application/meals.rs
    title: The parse step of the restaurant receipts
  - id: migration
    resource: ../../migrations/0008_restaurant_orders.sql
    title: The tables of the restaurant orders
  - id: migration-0009
    resource: ../../migrations/0009_one_restaurant_order_for_a_number.sql
    title: One order for one order number
  - id: adr-0007
    resource: 0007-restaurant-mail-is-stored-at-import-and-parsed-later.md
    title: ADR 0007, which stored the restaurant mail to wait for a parser
---

# ADR 0024: The dishes of a Seamless receipt

## Status

Accepted. The maintainer said on 2026-11-29 to work on the restaurant receipts and what he needs from one: the name of each dish, its price and the date of the order, to guess whether the dish is ordered again.

## Context

The store holds the records of the mail of six restaurant platforms, and no parser read them ([ADR 0007](/decisions/0007-restaurant-mail-is-stored-at-import-and-parsed-later.md)). Counts of 2026-11-29 on the database of the maintainer: 456 receipts, of which 333 are of Seamless (2021 to 2026), 70 of Square, 33 of Toast, 12 of Clover, 7 of Grubhub and 1 of DoorDash.

The store keeps no text of a mail ([ADR 0021](/decisions/0021-store-the-extracted-items-and-not-the-mail.md)), and a session does not read a mail. The form of a Seamless receipt was read from masked outlines (`qm outline`). The receipts of 2021 to 2026 have one form: the name of the restaurant on a line of its own before a line `Total: $...`, a line with the day and the time of the order, the number of the order, one table row for each dish with a count, a name and a price cell, and a row `Items subtotal`. A Grubhub receipt has the same form: the two are one company.

## Decision

* When a receipt of Seamless or Grubhub is imported, the system shall read the restaurant, the day of the order, the number of the order, each dish and the subtotal of the dishes, and shall store them as a restaurant order.
* A dish is a table row of three cells: a count of one to three digits, a name, and a cell with an amount. The name of the dish is the text before the first bullet of the name cell; the text after it is the detail of the dish, its options.
* The price of a dish line is the first amount of its price cell. The cell of a dish with options prints the price of the line, which holds the options, and then the price of each option again.
* When the prices of the dishes sum to the subtotal of the receipt and no dish row was left unread, the attempt has the outcome `ok`; else `partial`. The check is to the cent.
* If a page has no row `Items subtotal`, then the outcome is `unsupported`. If it has the row and no dish row, or no name of a restaurant, then the outcome is `failed`, with that reason.
* The name of the restaurant is the line of one text before the line `Total:`. When the page has no such line, it is the text of the first bold element that stands directly after the words `order from`: the mail that confirms an order says `Your delivery order from` and then the name in bold. This is rule version 2, of 2026-11-29. The maintainer gave the wording of that sentence from one of his mails.
* When a mail of Seamless or Grubhub has the kind `unknown`, the system shall give its page to the parser. If the parser reads an order, the system shall store it as for a receipt. If the page has not the form, the system shall write nothing for the mail and leave its state. The subject rules know the receipt of today; the mail that confirms an order has another subject and holds the same dishes.
* One order number of a platform is one order. If a second mail has the order number of a stored order of another mail, then the system shall write the attempt and the state of that mail and no second order.
* If the receipt prints no day that the parser reads, then the system shall store the day of the `Date` header of the mail, in UTC.
* The system shall not read the fees, the tax, the tip and the discounts of a restaurant order. It stores the subtotal of the dishes and the amount of the line `Total:`.
* An attempt over a restaurant receipt writes what an attempt over a grocery receipt writes: one row of `parse_attempts` and one guarded transition of the message, in one transaction with the order. A receipt whose last attempt was not `ok` gets a new attempt when its mail is read again.

## Consequences

* Two new tables, `restaurant_orders` and `restaurant_order_lines` (migration 0008). An order belongs to one message, and a new attempt over the message replaces it.
* A dish has no identity beyond its name and its restaurant yet: nothing merges two names of one dish. The page of [ADR 0023](/decisions/0023-merge-receipt-names-on-a-page.md) is for grocery products.
* The name of a restaurant and the name of a dish are text of a mail. Each is one line of at most 300 bytes with no control character, or the row is not read.
* The name of the restaurant is found by its place, and a line with an amount or a day is refused as a name. The name and the options of a dish are the text of the name cell of its row, so a text that the platform prints in that cell is stored with them. A reading of 2026-11-29 on the mail of the maintainer: the 75 names of restaurants are names of restaurants; no name and no option of a dish has the shape of a phone number or a word of an address or of a delivery note; 13 hold the word "please".
* An order has no tag that says whether its mail had a DKIM pass, as a grocery order has. The record of the message has it (`raw_messages.dkim_pass`), and the order names its message.
* A unique index on the platform and the order number holds the rule of one order for one number (migration 0009). The mail that is read first gives the order; the dishes of the two mails are the same. A message whose new attempt fails keeps the order of its earlier attempt, as a grocery order does.
* The mail that is read first is the one with the earlier `Date` header, which its sender writes. A forged mail from the address of the platform, with the number of a real order and an earlier date, takes the place of the real order when the two are read for the first time in one run. The sender must know the number of the order. The record of each message says whether it had a DKIM pass; the rule does not read it. This limit is accepted for a tool of one user.
* The pages of the unsorted mails of the two platforms are in memory during an import, as the pages of the receipts are. Most unsorted mails of another platform are no order, and no parser reads them.
* The parser names two labels that the outline keeps, `Items subtotal` and `Total:`. A change of either word by the platform makes each later receipt `unsupported` or `failed`, which the report of the import shows.
* The platforms without a parser get no attempt: their receipts stay in the state `fetched`. Since [ADR 0025](/decisions/0025-toast-receipts-and-what-square-and-clover-hold.md) Toast has a parser, and Square, Clover and DoorDash have none.
* 19 mails of the maintainer fail with "no restaurant name", most of them of June to October 2021: their first sentence thanks for the order and does not name the restaurant in bold after `order from`. An outline does not show the words of the line that names it, so no rule was written for it.
* The mails of 2016 and 2017 have an older form, with a row `Subtotal` and no row `Items subtotal`, and their page does not name the restaurant. The parser does not read them: 111 mails of the maintainer.
* The target `receipt` of the fuzz tests reads each page also with this parser. No new target: the bytes are the same page.

## Alternatives

* **Read the receipts with a language model.** Not needed for this platform: the receipts of five years have one form, and the sum of the dishes against the subtotal says for each receipt whether it was read. The question is open again for a platform whose receipts have no fixed form.
* **Store the fees, the tax and the tip.** Refused for now: the maintainer asked for the dish, its price and the date. The total is stored as one amount.
* **Add the amounts of the price cell of a dish.** The first version of the rule. On the mail of the maintainer 155 of 323 orders then had dishes that summed to more than the subtotal; the first amount alone gives the subtotal in each of the 323.
* **Read the name of the restaurant from the subject of the mail.** Not done: the parser gets the page and not the subject, and 12 receipts do not justify a second input.

## Runs

* 2026-11-29, `qm outline` over the Seamless receipts of the mail of the maintainer: 328 receipts; each has a row of the items subtotal, the sales tax, the tip and the total.
* 2026-11-29, version 1 with the sum of the amounts as the price of a dish, an import of the same mail into an empty database: 323 orders (316 Seamless, 7 Grubhub), 920 dishes; in 168 orders the dishes sum to the subtotal, and in 155 they sum to more. In 150 of the 155 the gap is the sum of the amounts that the detail of the dishes prints.
* 2026-11-29, version 1 with the first amount as the price, the same mail read again: 323 orders, 75 restaurants, 920 dishes with 366 different names, October 2021 to October 2026. In each of the 323 orders the dishes sum to the subtotal. No dish row was left unread. 12 Seamless receipts of June to August 2021 failed with "no restaurant name before the total".
* The store of the maintainer counted 333 Seamless receipts and the export 328: the five came by `qm fetch` after the export was made.
* 2026-11-29, `qm outline` over the 340 Seamless mails of the kind `unknown`: 338 have a tip row, 269 a dish row, 227 the row `Items subtotal` and 111 the row `Subtotal`. They are mails that confirm an order and not offers.
* 2026-11-29, version 2, an import of the same export into an empty database: 542 orders (535 Seamless, 7 Grubhub) of 117 restaurants, 1,610 dishes with 586 names, September 2017 to October 2026. The dishes of each of the 542 orders sum to the subtotal. 219 of the unsorted mails gave an order; none was a second mail of an order. 19 mails failed with "no restaurant name"; 114 unsorted mails were left as they are. The names of the restaurants were read and are names of restaurants.
* The tests use made-up receipts in the form of the outlines: 9 tests of the parser, 2 of the domain, and two against PostgreSQL (an order with its dishes, an order that does not add up, a page of another form, and a second run; an unsorted mail with an order, an unsorted mail without one, and a second mail of an order).
