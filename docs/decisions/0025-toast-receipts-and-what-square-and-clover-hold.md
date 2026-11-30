---
type: Architecture Decision
title: Toast receipts, and what Square and Clover receipts hold
description: Why the program reads the dishes of a Toast receipt, why it reads no Clover receipt, and why a Square receipt waits for the maintainer to say which shops sell food.
tags: [decision, parsing, restaurants]
generated: { by: "process:claude-code", at: "2026-11-30T02:00:00Z" }
updated: 2026-11-29
sources:
  - id: parser
    resource: ../../src/adapters/receipts/toast.rs
    title: The parser of a Toast receipt, version 1
  - id: parsers
    resource: ../../src/adapters/receipts/seamless.rs
    title: MealParsers, which gives each platform its parser
  - id: adr-0024
    resource: 0024-the-dishes-of-a-seamless-receipt.md
    title: ADR 0024, the restaurant orders and their store
---

# ADR 0025: Toast receipts, and what Square and Clover receipts hold

## Status

Accepted. The maintainer said on 2026-11-29 to do Square, Toast and Clover, and, when he saw what the Square receipts hold, that he will say which shops of Square sell food.

## Context

After [ADR 0024](/decisions/0024-the-dishes-of-a-seamless-receipt.md) three platforms of the store had receipts and no parser: Square with 70, Toast with 32 and Clover with 12. They are payment systems of a counter: the receipt is for a meal in the restaurant or for a thing that was carried out. The forms were read from masked outlines (`qm outline`), not from a mail.

* **Toast.** A receipt has the restaurant with its address in the first line that holds a state and a ZIP code, a row with the day and the time, one row for each dish with its price, rows of options below a dish, and the rows `Subtotal`, `Tax`, `Tip` and `Total`.
* **Clover.** 10 of the 12 receipts have the name of the shop, its address, the day and one amount. They name no item.
* **Square.** A receipt has a row for each item with its price, and a row `Total`. A trial import read 69 of the 70 receipts, and the items of 67 summed to the printed subtotal. The 36 shops are of many kinds: a coffee shop, a bakery, a ramen restaurant, and also a book shop, a car park, a theatre, the parents of a school and the office of a doctor. The items say the same: a latte and a croissant, and a parking fee and a co-payment.

## Decision

* When a receipt of Toast is imported, the system shall read the restaurant, the day, each dish with its options and its price, and the subtotal, and shall store them as a restaurant order of [ADR 0024](/decisions/0024-the-dishes-of-a-seamless-receipt.md).
* The restaurant is in the head of the receipt: the lines of one text before the first row of two cells. It is the text before the first number in the first such line that holds a state and a ZIP code. If the line starts with a number, has no street number before the state, or if the text holds an amount, a colon, an exclamation mark, an at sign or a row of dashes, or is longer than 100 bytes, then the receipt fails with "no restaurant name".
* When a row before the subtotal has a count and a name in its first cell and an amount in its second, it is a dish. In a receipt that has such rows, a row with an amount and no count is a priced option of the dish before it: its amount is added to the price of the dish. In a receipt that has none, each row with an amount is one dish.
* A line of one text below a dish is an option of that dish.
* A name or an option of the menu has no colon, no at sign, no four digits one after another, no state with a ZIP code, and at most 80 bytes. If a text below or beside a dish is not so, or its amount is below zero, then the system shall not store it, and shall count it as a row that was not read: the order is `partial`.
* If a receipt has no count before its dishes and its priced rows do not sum to the subtotal, then the receipt fails: nothing but the sum says that each row is a dish.
* The system shall store no order number for a Toast receipt: the number of a check is not one of a kind.
* The system shall read no Clover receipt: it names no dish.
* The system shall read no Square receipt until the maintainer has said, for each shop, whether it sells food. That is a later change; this decision holds what was found.

## Consequences

* The name of the server of the restaurant, which a Toast receipt prints, is in no field: a line with a colon is no option. The address of the restaurant is not stored: the name is the text before it.
* The rules read a line by its place and its form. A receipt of an order for delivery was not among the 32 of the maintainer, and it can print the name and the address of the person who ordered. The rules refuse such a line below a dish, and they read the name of the restaurant in the head only. What they cannot tell apart: a head line of a person, `Pat Example 12 Main St ...`, has the form of a restaurant; and a note without a colon and without a number, such as "no peanuts", is stored as an option.
* 4 Toast receipts of the maintainer name the restaurant in a picture and not in text. They fail with "no restaurant name", as does one whose head starts with a sentence about a gift card.
* The receipts of Square stay in the state `fetched`. The parser of a Square receipt is written and is not in the program: it comes with the change that lets the maintainer choose the shops, [ADR 0026](/decisions/0026-the-user-says-which-shops-of-square-sell-food.md).
* The office of a doctor among the shops of Square is the reason to ask before a Square receipt is stored: a tool for groceries and meals shall not hold a visit to a doctor.
* The target `receipt` of the fuzz tests reads each page also with the Toast parser.

## Alternatives

* **Store each Square receipt.** Refused by the maintainer: he picks the shops that sell food.
* **Read no Square receipt.** Refused: the coffee shops and the bakeries are there.
* **Tell a food shop from another shop by its items.** Not done: no rule tells a café from a shop by the words of a receipt, and a wrong answer stores what shall not be stored.
* **Store the total of a Clover receipt.** Not done: the maintainer asked for dishes.

## Runs

* 2026-11-29, `qm outline` over the receipts of the maintainer: 70 of Square, 32 of Toast, 12 of Clover.
* 2026-11-29, the Toast parser with the rules above, an import of the export into an empty database beside the real one: 26 of 32 receipts gave an order, of 21 restaurants, with 126 dishes of 116 names, June 2019 to November 2026. In 24 the dishes sum to the subtotal and no row was refused; two are `partial`, one of them for one line that is not of the menu. 5 failed with "no restaurant name" and one page has no subtotal row. Before the rules for lines that are not of the menu, the same import gave the same 26 orders with 25 adding up. The names of the restaurants and of the dishes were read: each is a restaurant or a dish; none has the shape of a phone number or a word of an address or of a note.
* 2026-11-29, the Square parser in the same kind of trial, before it was set aside: 69 of 70 receipts read, 67 adding up, 36 shops.
* The tests of the Toast parser use made-up receipts in the form of the outlines: 10 tests, one of which puts the name of a server, the name of a guest, a phone number, an address and a mail address below a dish and finds none of them in the receipt.
