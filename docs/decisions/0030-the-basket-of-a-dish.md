---
type: Architecture Decision
title: The basket of a dish
description: What the list to buy for a dish holds, how a thing of a recipe finds a product of the grocery orders, which things are of the pantry, and what the basket does not say.
tags: [decision, recipes, grocery]
generated: { by: "process:claude-code", at: "2026-11-30T20:00:00Z" }
updated: 2026-11-30
sources:
  - id: rules
    resource: ../../src/domain/basket.rs
    title: The basket and the rule that finds a product
  - id: adr-0028
    resource: 0028-recipes-for-the-dishes-that-are-ordered-most.md
    title: ADR 0028, the recipes
  - id: adr-0029
    resource: 0029-home-swaps-in-plain-words.md
    title: ADR 0029, the home swaps
---

# ADR 0030: The basket of a dish

## Status

Accepted. The maintainer decided the form of the basket on 2026-11-29 and on 2026-11-30.

## Context

The household wants to see what it must buy to cook a dish that it orders. The maintainer decided: the basket is grouped by dish, and the usual order comes after it; the things can be generic at first, and the receipts that come in give them their products; the basket leads with the main things to buy and puts the things of a pantry away; the amounts are on the recipe and not in the basket; a user does not fuss about the exact words of an ingredient.

The names of the products of a store are long: `Sixty South Farm-Raised Atlantic Salmon Fillet`, `Red Onion, Large`, `Sushi Chef Nori (Toasted Seaweed Sheets)`. A product with the word of an ingredient in its name is often another thing: chips of avocado oil, a hummus with olive oil, a challah with egg.

## Decision

* `qm basket NAME...` prints one basket for each dish that the user names, in that order. A basket has the things to buy, then the things that a basket above lists, then the things of the pantry in one line. It has no amount.
* The things are the ingredients of the recipe and of the recipes that it needs, after the home swaps ([ADR 0029](/decisions/0029-home-swaps-in-plain-words.md)). A thing that a swap changed keeps what the recipe says, in a line below it.
* A thing that two dishes need is in the basket of the first, with the name of the other.
* A thing is of the pantry when it is of one of these kinds, by the rule of the last word of ADR 0029: salt, pepper, sugar, oil, vinegar, flour, cornstarch, cornmeal, yeast, soy sauce, oregano, turmeric, sesame seeds. Water is in no basket.
* A product is of the kind of a thing when each word of the thing is a word of the name of the product and the last word of both is the same. Of the name of a product the rule reads the text before the first comma, parenthesis, ` with ` or ` in `, and not a word of form at its end (`fillet`, `cheese`, `pack`). So `avocado` finds `Hass Avocados, Ready-to-Eat` and not `Avocado Oil Potato Chips`.
* Of the products of the kind, the basket names the one that the household bought last, with the day; of two of one day, the one on more orders. The latest product is the one that the store sells now.
* When no product is of the kind, the basket says that the thing is new to the orders, and names it in plain words. When a later receipt has a product of the kind, the next basket names it. Nothing is stored for a basket.
* The basket ends with a line that names `qm recipe` for the amounts and `qm due` for the usual order.

## Consequences

* The match is loose, and the basket shows the product, so the user sees a wrong one. A wrong one is possible: `parmesan` can find a product whose name starts with the word and goes on after a comma.
* A product that is named by its kind first is not found. The thing then stays in plain words, which is right but less of a help.
* The list of the pantry is a list in the source. A household with another pantry cannot change it yet.
* The basket does not know what is in the kitchen. It says what a dish needs, not what is missing.
* On the orders of the maintainer on 2026-11-30, a script of the session with this rule found a product for 38 of the 62 items of the recipe file; the script is not in the repository. Of the four dishes of the first run, each main thing with a product had the product that a person expects.
* No new table and no new statement: the use case reads the purchases, the labels of the products and the swaps through the ports that exist.

## Alternatives

* **One merged list for all dishes.** Refused by the maintainer on 2026-11-29: the basket is grouped by dish.
* **The amounts in the basket.** Refused by the maintainer: the recipe has them, and a store sells packs.
* **The product on the most orders.** Not done: a product of years ago that the store no longer sells came first for the eggs and the salmon.
* **The user picks a product for each thing.** Not done now: the maintainer wants no work on exact names. The merge of [ADR 0023](/decisions/0023-merge-receipt-names-on-a-page.md) stays the place where a user says that two names are one item.

## Runs

* The tests: 5 of the rule on made-up names, one of the printed text, one against PostgreSQL with the recipe file of the source and the synthetic receipt.
* One run on the orders of the maintainer on 2026-11-30, read by a session: four dishes, each with its basket.
