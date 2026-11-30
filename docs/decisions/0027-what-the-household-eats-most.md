---
type: Architecture Decision
title: What the household eats most
description: Why the report of the most ordered dishes gives each dish with the options that it usually has, how a dish and an option are read from the stored lines, and the counts on the orders of the maintainer.
tags: [decision, restaurants, recommendation]
generated: { by: "process:claude-code", at: "2026-11-30T06:00:00Z" }
updated: 2026-11-29
sources:
  - id: rules
    resource: ../../src/domain/eaten.rs
    title: The rules of the report
  - id: use-case
    resource: ../../src/application/eaten.rs
    title: The use case of `qm eaten`
  - id: adr-0024
    resource: 0024-the-dishes-of-a-seamless-receipt.md
    title: ADR 0024, the restaurant orders and their dishes
---

# ADR 0027: What the household eats most

## Status

Accepted. The maintainer asked on 2026-11-29 for the next piece: the foods that are eaten most, recipes to match, and baskets of items to buy. This record is the first step of it, the list of the dishes. He decided the design of the later steps the same day; they have no code yet.

## Context

The store holds 621 restaurant orders with 1,909 dish lines ([ADR 0024](/decisions/0024-the-dishes-of-a-seamless-receipt.md), [ADR 0025](/decisions/0025-toast-receipts-and-what-square-and-clover-hold.md), [ADR 0026](/decisions/0026-the-user-says-which-shops-of-square-sell-food.md)). The purpose of the program is to decide what to cook at home in place of an order. The first question is what the household orders most.

A first count by the name of the dish put "Margherita Pizza" on top, with 53 orders. The maintainer said that each of those pizzas had pepperoni on it. The options of a dish are stored beside its name, and they said so: pepperoni on almost each order, the large size on most, sausage on a half of the pizza on some. A recipe for the name of the menu would be a recipe for a dish that the household does not eat. 56 lines of 100 have options.

## Decision

* The system shall count a dish by its name without the number of the menu (`74. `, `E3. `) and without regard to capitals, over the orders of each restaurant and platform.
* The system shall give each dish with its options. An option is a part of the stored detail between bullets or semicolons, without a note in parentheses and without an amount: `Pepperoni (Left Half) (+ $2.75)` is the option `Pepperoni`.
* An option that is on a half of the orders of the dish or more is one that the dish usually has. An option that is on a fifth or more, and on fewer than a half, is one that it sometimes has. An option on fewer orders is not shown.
* An option whose first word is a word of size (`Large`, `Quart`, `Regular`) is a size; each other option is a choice. The report shows both in one list; a later step reads the kind.
* The price of one of a dish is the median, over its lines, of the price of the line divided by its quantity, rounded to the cent, half away from zero.
* A dish whose name has a drink word and no food word is a drink. The report leaves the drinks out unless the user asks for them, and says how many it left out.
* A line with the name `Custom Amount`, which a shop gives to an amount that was typed, is no dish.
* `qm eaten` prints the report as a table; `qm eaten --html` prints one web page that allows no script and loads nothing.

## Consequences

* Two restaurants that give one name to two dishes are one dish in the report, and one dish under two names is two. No one merges dishes yet; the page of [ADR 0023](/decisions/0023-merge-receipt-names-on-a-page.md) is for grocery products.
* The lists of size words, drink words and food words are short and of English menus. A drink that the list does not know is shown as a dish, and the user sees it. The words were read against the names in the store of the maintainer: before the food words, four things to eat were taken for drinks (a coffee cake, a cookie with chocolate).
* An option is what a receipt prints. "Regular Roll" on a sushi roll is a size of the roll. The report does not know what the household does at home in place of an option; that is the later step of the home substitutions.
* The name of a dish and an option are text of a receipt: the table encodes them for the terminal, and the page escapes them.

## Alternatives

* **Count by the name of the menu alone.** The first count. It names a dish that the household does not eat.
* **Make each set of options a dish of its own.** Refused: the 53 pizzas would be many dishes of a few orders each, by the half that the sausage was on.
* **Leave the drinks in.** Refused as the default: a can of soda is on many orders and is nothing to cook.

## Runs

* 2026-11-29, the store of the maintainer, 621 orders: 742 dishes, 83 on five orders or more, 96 drinks left out. The first six: Margherita Pizza, 53 orders at 4 restaurants, usually Pepperoni and Large, sometimes Sausage; Salmon Avocado Roll, 34 orders, usually Regular Roll; Chicken with Broccoli, 34 orders at 3 restaurants (23 at one before the numbers of the menu were cut), usually Quart, sometimes White Rice; Salmon Roll, 31; Tuna Avocado Roll, 24; Salmon Skin Roll, 23.
* The tests use made-up lines: 7 tests of the rules, one of the table, one of the page, one against PostgreSQL.
