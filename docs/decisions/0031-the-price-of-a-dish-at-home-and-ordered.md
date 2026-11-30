---
type: Architecture Decision
title: The price of a dish at home and ordered
description: Which two prices the basket of a dish prints, what each is a price of, and why the program does not say which is less.
tags: [decision, recipes, grocery, restaurants]
generated: { by: "process:claude-code", at: "2026-11-30T22:00:00Z" }
updated: 2026-11-30
sources:
  - id: rules
    resource: ../../src/domain/basket.rs
    title: The cost at home, the price last paid and the ordered dish
  - id: adr-0030
    resource: 0030-the-basket-of-a-dish.md
    title: ADR 0030, the basket
  - id: adr-0027
    resource: 0027-what-the-household-eats-most.md
    title: ADR 0027, the dishes that are ordered most
---

# ADR 0031: The price of a dish at home and ordered

## Status

Accepted. The maintainer asked for the comparison on 2026-11-29, with the label "your version" for the price at home.

## Context

The maintainer said on 2026-11-28 what the tool is for: to see whether the household makes more of its food itself. A price is of interest only as the latest price paid. The basket of [ADR 0030](/decisions/0030-the-basket-of-a-dish.md) names a product for a thing when the household bought one. The report of [ADR 0027](/decisions/0027-what-the-household-eats-most.md) has the median price of one of each dish that is ordered.

The two prices are not of the same amount of food. A store sells a pack; a recipe uses a part of it and makes two pizzas or four servings; an order is of one dish.

## Decision

* The basket prints, for each product, the price last paid with the day.
* The price last paid is from the latest line of the product. For a product that is sold by the piece it is the price of one: the price of the line by its quantity, to the cent, half away from zero. For a product that is sold by weight it is the price of the line.
* Below the things of a dish the basket prints the cost at home, "your version": the sum of the prices last paid, how many of the things of the dish have a price, and how much the recipe makes. Each thing of the dish is counted, also one that a basket above lists. The pantry is not counted.
* Below it the basket prints what the dish costs ordered: the median price of one, the name of the dish on the orders, and on how many orders it is. Of the dishes that a recipe is for, it is the one on the most orders that has a price.
* The system shall not say which of the two is less, and shall print no difference.
* When no thing has a price, the basket says so. When no order has the dish, the basket prints no ordered price.

## Consequences

* The reader makes the comparison, with what each number is of beside it. A sum of packs for a recipe that serves four beside the price of one dish is not a saving, and the text does not say that it is.
* The cost at home is too low while things have no price, and the text says how many have one.
* A price last paid can be years old: the day is beside it.
* The swap of the household is in the price: brown rice is priced, not the rice of the recipe.
* The restaurant price has no tax, tip or fee, and no change of prices over the years.
* No new table and no new statement: the use case reads the dishes through the port of `qm eaten`.

## Alternatives

* **A price for the amounts of the recipe.** Not done: the program would have to read the amounts of a recipe and the sizes of packs in one unit. The maintainer wants the amounts on the recipe only.
* **A line that says how much is saved.** Not done: the two numbers are of two amounts of food.
* **The line price for each product.** Tried on the orders of the maintainer: a line of three dozens of eggs gave the price of three. The price of one piece replaced it.

## Runs

* The tests: 3 more of the rule (the cost at home, the ordered dish, the price last paid with its rounding), the printed text, and the test against PostgreSQL, which now reads the price of the synthetic receipt.
* One run on the orders of the maintainer on 2026-11-30, read by a session.
