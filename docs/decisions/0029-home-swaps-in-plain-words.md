---
type: Architecture Decision
title: Home swaps in plain words
description: Why the household says what it uses at home in place of an ingredient of a recipe in plain words and not by the exact name of the ingredient, how the words find the ingredients, and what a swap does not do.
tags: [decision, recipes, restaurants]
generated: { by: "process:claude-code", at: "2026-11-30T16:00:00Z" }
updated: 2026-11-30
sources:
  - id: rules
    resource: ../../src/domain/swap.rs
    title: A swap and the rule that finds its ingredients
  - id: migration
    resource: ../../migrations/0011_home_swaps.sql
    title: The table of the home swaps
  - id: adr-0028
    resource: 0028-recipes-for-the-dishes-that-are-ordered-most.md
    title: ADR 0028, the recipes
---

# ADR 0029: Home swaps in plain words

## Status

Accepted. The maintainer decided the list of swaps on 2026-11-29 and its form on 2026-11-30.

## Context

A recipe of [ADR 0028](/decisions/0028-recipes-for-the-dishes-that-are-ordered-most.md) is the recipe of a page. At home the household does not cook it to the letter. The maintainer gave two cases: the rice of a sushi roll is white, and at home he uses brown rice; and for a reason of diet he uses canola oil in place of coconut oil. He chose one list of swaps that applies to each dish, and said that the coconut swap is for the oil only.

The recipes name the rice of a roll in three ways: sushi rice, cooked rice, short-grain white rice. A session proposed that the user picks the exact name. The maintainer answered that a user does not fuss about the exact words of an ingredient, and that a recipe does not need that much detail. A person sees rice.

## Decision

* A swap has what a recipe says, what the household uses at home, and whether the household avoids the ingredient for a reason of diet. The user gives the first two in plain words.
* A swap means an ingredient of a recipe when each word of what the recipe says is a word of the ingredient, and the last word of the swap is the last word of the ingredient. An ingredient is named by its kind last: `rice vinegar` is a vinegar, and `sushi rice` is a rice. So `rice` means the sushi rice, the cooked rice and the jasmine rice, and not the rice vinegar; `coconut oil` means the coconut oil, and not the coconut milk and not another oil.
* The text of an ingredient after a comma says how the thing is, and the rule does not read it. A plural and its singular are one word.
* When two swaps mean one ingredient, the swap that the user made first is the one.
* The system shall not change a recipe. `qm recipe` prints the line of the page and, below it, what the household uses at home.
* `qm swap` lists the swaps, each with the recipes that it touches and the ingredient that it means in each. `qm swap add` adds one or changes the one for the same words; `qm swap remove` removes one.
* A swap that touches no recipe is kept: it waits for a recipe that has the ingredient.

## Consequences

* The user sees what a swap caught, in the list. A swap that means an ingredient that the user did not have in mind is seen there. No swap has an exception for one recipe yet; the maintainer chose swaps that apply to each dish.
* The rule reads the words of an English name. An ingredient that is named by its kind first (`oil of coconut`) is not found by the kind. The 62 items of the first recipe file are named by the kind last.
* On the recipes of today the swap of rice touches seven: the sushi rice, the four rolls, the fried rice and the coconut rice. The swap of coconut oil touches none: the coconut rice of the file has the milk of the coconut and no oil.
* A mark for a reason of diet is a mark and nothing more. The program gives no advice about a diet, and it does not know whether a swap works in a recipe.
* A new table, `home_swaps` (migration 0011). `qm recipe NAME` now reads the store for the swaps.

## Alternatives

* **The user picks the exact ingredient.** The first proposal. Refused by the maintainer: it asks a user to think about names that only the file has.
* **A swap for each recipe.** Refused by the maintainer: a habit is said one time.
* **A list of kinds of ingredients in the program.** Not done: the rule of the last word needs none, and a list is never complete.

## Runs

* The tests: 5 of the rule on made-up names, one of the two swaps of the maintainer against the recipe file of the source, one of the text of `qm swap` and of `qm recipe`, one against PostgreSQL.
