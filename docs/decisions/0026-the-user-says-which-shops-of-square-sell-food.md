---
type: Architecture Decision
title: The user says which shops of Square sell food
description: Why a Square receipt is stored only for a shop that the maintainer named as a food shop, how the choice is asked and kept, why the name of a shop without food is not kept, and how the parser reads a Square receipt.
tags: [decision, parsing, restaurants, privacy]
generated: { by: "process:claude-code", at: "2026-11-30T04:00:00Z" }
updated: 2026-11-29
sources:
  - id: parser
    resource: ../../src/adapters/receipts/square.rs
    title: The parser of a Square receipt, version 1
  - id: use-case
    resource: ../../src/application/meals.rs
    title: The parse step, which asks the choice of a shop
  - id: migration
    resource: ../../migrations/0010_shop_choices.sql
    title: The table of the shop choices
  - id: adr-0025
    resource: 0025-toast-receipts-and-what-square-and-clover-hold.md
    title: ADR 0025, which found what the Square receipts hold
---

# ADR 0026: The user says which shops of Square sell food

## Status

Accepted. The maintainer said on 2026-11-29: "i'll pick the food places for square".

## Context

Square is the payment system of shops of every kind. The 70 Square receipts of the maintainer are of 36 shops: coffee shops, bakeries and restaurants, and also a book shop, a car park, a theatre, the parents of a school and the office of a doctor ([ADR 0025](/decisions/0025-toast-receipts-and-what-square-and-clover-hold.md)). The purpose of the program is food. A visit to a doctor shall not be in its store, and no rule tells a café from a clinic by the words of a receipt.

Three ways were put to the maintainer: he names the food shops; the program stores each receipt; the program reads no Square receipt. He chose the first.

## Decision

* The system shall store a Square receipt as a restaurant order only when the user has said that its shop sells food.
* When the parse step reads a Square receipt of a shop that it does not know, the system shall remember the shop by its name as one that waits, shall store nothing of the receipt, and shall write no attempt for its message.
* When the user says that a shop sells food, the system shall keep the name of the shop. When the mail is read again, the receipts of the shop are stored.
* When the user says that a shop sells no food, the system shall remove the name of the shop, the time when the store saw it first, and each order of it, and shall keep the SHA-256 of the name in small letters. The messages of the removed orders wait again, so that a later answer "food" reads them again. When a receipt of that shop is read, the attempt has the outcome `unsupported` with the reason "the shop sells no food", and no order.
* `qm shops` asks about each shop that waits: yes, no, skip or quit. `qm shops --food NAME` and `qm shops --not-food NAME` store an answer without a question. `qm shops --list` prints the shops that sell food and the shops that wait by name, and the number of shops that sell no food.
* The report of an import says how many receipts are of shops that wait, and names the command.

### The parser

* A page is a Square receipt when it has a line of one text with an amount, a word, a name, a word, a day, a word and a time, and a row `Total` with an amount. The name of the shop and the day are in that line: the name ends at the first day of the line, and a name with an amount in it is refused. The words between them are not named, because an outline does not show them.
* A row of two cells with an amount, between that line and the row `Total`, is an item, unless its label holds a word of a list (tax, tip, fee, discount, subtotal and others) or its amount is below zero.
* The items sum to the subtotal that the receipt prints (a row whose label holds "subtotal"). Without such a row they sum to the total less the rows that are no item.
* A count after the name of an item (`Croissant × 2`) is the count of the item.
* A line of one text below an item is an option of it when it has no colon, no at sign, no amount and no four digits one after another, is no line of capital letters only, and is at most 120 bytes. Another line is not stored.
* No order number is stored.

## Consequences

* The name of a shop that waits is in the store until the user answers. That is needed to ask. Until the answer, the store holds the name of each shop of a Square receipt that an import read, also of a shop that sells no food.
* After the answer "no", the store holds a hash of the name and not the name. The hash has no secret in it: a person who has the database and a list of names of shops can test each name, and so can learn that the user paid at a shop. The store holds no item, no amount and no day of an order of such a shop. It holds, as for the mail of each platform, the record of each message with the time of its `Date` header, and one attempt for it with the reason "the shop sells no food": the times of the payments at shops without food are there, without the shops. A name that was removed is still in a backup that was made before.
* The answer for a name is for that spelling. `qm shops --not-food` with another spelling than the one of the receipts changes no shop that the store knows; the command says so and names `qm shops --list`. A name that is typed as an option stays in the history of the shell; the question of `qm shops` leaves none there.
* The mail is not stored, so an answer changes no order by itself: the user imports the mail again. The receipts of a shop that waits stay in the state `fetched` until then.
* An answer can change. From "food" to "no food" the orders of the shop are removed; from "no food" to "food" the name is kept again and the next import stores the receipts.
* The key of a shop is made by the database from the small letters of its name. A database with another locale can make another key for a name with letters outside ASCII; such a shop then waits again.
* A shop is the same shop in other capitals of its name. Two shops with one name are one shop for the choice. A shop that changes its name is a new shop and waits again.
* A word of the list inside the name of an item makes the item no item: "Taxi Roll" holds "tax". The receipt then does not add up, and the report shows it as `partial`.
* The `receipt` fuzz target reads each page also with the Square parser.

## Alternatives

* **Store each Square receipt and let the user remove the rows.** Refused by the maintainer.
* **Keep the names of the shops without food.** Not done: the list of shops where a person paid says more than the program needs, and one of the shops of the maintainer is the office of a doctor.
* **Ask in a web page, as for the merge of products.** Not needed: the answer is yes or no for a name, which a terminal asks well.
* **A list of shops in the configuration file.** Not done: the user would write each name by hand, and the program knows the names from the receipts.

## Runs

* 2026-11-29, the Square parser, before the choice of the shops existed, an import of the export of the maintainer into an empty database beside the real one: 69 of 70 receipts read, of 36 shops; the items of 67 summed to the subtotal after the rule for the printed subtotal; before it, of 13.
* The tests use made-up receipts and shops: 10 tests of the parser, one of the rule that only Square asks, three of the question and of the report text, and one against PostgreSQL (two shops wait; one is named as food and gives an order; one is named as no food, and its name and its item are in no table; the answer for the first changes, and its order and its name go).
