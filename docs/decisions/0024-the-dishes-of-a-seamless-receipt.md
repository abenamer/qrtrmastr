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
    title: The parser of a Seamless receipt, version 1
  - id: domain
    resource: ../../src/domain/meal.rs
    title: A restaurant order and its dishes
  - id: use-case
    resource: ../../src/application/meals.rs
    title: The parse step of the restaurant receipts
  - id: migration
    resource: ../../migrations/0008_restaurant_orders.sql
    title: The tables of the restaurant orders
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
* If a page has no row `Items subtotal`, then the outcome is `unsupported`. If it has the row and no dish row, or no line with one text before the line `Total:`, then the outcome is `failed`, with that reason.
* If the receipt prints no day that the parser reads, then the system shall store the day of the `Date` header of the mail, in UTC.
* The system shall not read the fees, the tax, the tip and the discounts of a restaurant order. It stores the subtotal of the dishes and the amount of the line `Total:`.
* An attempt over a restaurant receipt writes what an attempt over a grocery receipt writes: one row of `parse_attempts` and one guarded transition of the message, in one transaction with the order. A receipt whose last attempt was not `ok` gets a new attempt when its mail is read again.

## Consequences

* Two new tables, `restaurant_orders` and `restaurant_order_lines` (migration 0008). An order belongs to one message, and a new attempt over the message replaces it.
* A dish has no identity beyond its name and its restaurant yet: nothing merges two names of one dish. The page of [ADR 0023](/decisions/0023-merge-receipt-names-on-a-page.md) is for grocery products.
* The name of a restaurant and the name of a dish are text of a mail. Each is one line of at most 300 bytes with no control character, or the row is not read.
* The name of the restaurant is found by its place, and a line with an amount or a day is refused as a name. The name and the options of a dish are the text of the name cell of its row, so a text that the platform prints in that cell is stored with them. A reading of 2026-11-29 on the mail of the maintainer: the 75 names of restaurants are names of restaurants; no name and no option of a dish has the shape of a phone number or a word of an address or of a delivery note; 13 hold the word "please".
* An order has no tag that says whether its mail had a DKIM pass, as a grocery order has. The record of the message has it (`raw_messages.dkim_pass`), and the order names its message.
* Two mails with one order number give two orders. A message whose new attempt fails keeps the order of its earlier attempt, as a grocery order does.
* The parser names two labels that the outline keeps, `Items subtotal` and `Total:`. A change of either word by the platform makes each later receipt `unsupported` or `failed`, which the report of the import shows.
* The platforms without a parser (Toast, Square, Clover, DoorDash) get no attempt: their receipts stay in the state `fetched`.
* The receipts of June to August 2021 have another form: the name of the restaurant is inside a sentence. The parser does not read them. An outline does not show the words of that sentence, so no rule was written for it.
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
* Not explained: the store of the maintainer counts 333 Seamless receipts and the import of the same export into an empty database counts 328.
* The tests use made-up receipts in the form of the outlines: 8 tests of the parser, 2 of the domain, and one against PostgreSQL (an order with its dishes, an order that does not add up, a page of another form, and a second run).
