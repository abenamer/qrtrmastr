---
type: Architecture Decision
title: Recipes for the dishes that are ordered most
description: Why the recipes are a file of the program that a session wrote from published pages, what a recipe holds and does not hold, which pages were read, and the limits.
tags: [decision, restaurants, recipes]
generated: { by: "process:claude-code", at: "2026-11-30T08:00:00Z" }
updated: 2026-12-03
sources:
  - id: adr-0037
    resource: 0037-the-program-comes-with-no-recipe.md
    title: ADR 0037, the program comes with no recipe
  - id: rules
    resource: ../../src/domain/recipe.rs
    title: A recipe and the checks of the book
  - id: adr-0027
    resource: 0027-what-the-household-eats-most.md
    title: ADR 0027, the dishes that are ordered most
---

# ADR 0028: Recipes for the dishes that are ordered most

## Status

Replaced in part by [ADR 0037](/decisions/0037-the-program-comes-with-no-recipe.md) on 2026-12-03: the program comes with no recipe, and the file of the ten recipes and its reader are removed. The form of a recipe and the checks of the book stay. The rest of this record is history.

Accepted before that: the maintainer decided on 2026-11-29 where the recipes come from and how many there are at first.

## Context

[ADR 0027](/decisions/0027-what-the-household-eats-most.md) says which dishes the household orders most. The next step of the same piece is a recipe for each such dish: the ingredients that a later step turns into a basket of things to buy.

Three sources of a recipe were put to the maintainer: a session looks the recipes up one time and writes them into a file; the program reads a recipe from the web when a dish needs one; a language model on the machine writes a list of ingredients. He chose the first, and about ten dishes at first.

## Decision

* The recipes are one file of the source, `src/adapters/recipes/recipes.toml`, which is a part of the program. The program reads nothing from the web for a recipe.
* A recipe holds its name, the dishes of `qm eaten` that it is for, how much it makes, the ingredients with the amounts that the page prints, the site, the title and the address of the page, and the day when the page was read. It does not hold the method: the page has it.
* A session writes a recipe from the page of the recipe, which it reads on that day, and writes no amount from memory. If no page of a dish can be read, then the dish has no recipe.
* Each ingredient has an item: its plain name in small letters, the same for the same thing in each recipe. A later step matches a home substitution and a product of the store on the item.
* A recipe is for the dish as the household orders it. The 53 orders of "Margherita Pizza" have pepperoni, so the recipe of that dish is a pepperoni pizza.
* A recipe that needs another recipe names it: a roll that asks for sushi rice names the recipe of the sushi rice.
* The book of the recipes is checked: each recipe has a name of its own, an ingredient, and an `https` address; an item is in small letters; a dish has one recipe; a recipe that is used is in the book. A test reads the file of the source, so a mistake in the file fails a change and not a run.
* `qm recipe` lists the recipes; `qm recipe NAME` prints one, by the name of the recipe or of a dish. `qm eaten` names the recipe of a dish that has one.

## Consequences

* A new recipe is a change of the source: a person or a session edits the file, and the change goes through a pull request.
* A recipe is one published recipe and not the dish of the restaurant. Two cases in the first file: the source of the salmon roll and of the tuna roll rolls the fish with cucumber, and the file marks the cucumber as optional and says so in a note; the pizza of the source is two small pizzas, and the household orders one large.
* The amounts are text as the page prints them, in cups, grams or pieces. The program does no arithmetic on them yet.
* An ingredient list is a list of facts, and each recipe names its page. The text of a method is not copied.
* The file names dishes that the maintainer orders. It holds no restaurant, no date and no price.
* The reader of the file is the reader of the settings file, so the program has no new dependency.
* The file is a part of the source and not outside data. Its text still goes through the encoding for the terminal when it is printed.

## Alternatives

* **The program reads a recipe from the web.** Refused by the maintainer. Of 18 pages that a session asked for on 2026-11-29, 6 were refused to an automated reader: a program would meet the same.
* **A language model writes the ingredients.** Refused by the maintainer: a list of a model is a guess and no tested recipe.
* **Store the recipes in the database.** Not done: a recipe is not data of the user, and a file in the source is reviewed and has a history.

## Runs

* 2026-11-29, pages read: 11 recipes from 10 pages of 6 sites (Just One Cookbook, Food Network, RecipeTin Japan, RecipeTin Eats, The Woks of Life, Smitten Kitchen). 109 ingredient lines, 62 items.
* Pages that could not be read: the first choice for the pizza, the miso soup and the avocado salad (another page was read for each), a page for the tuna avocado roll that held no recipe (another was read), and two pages for the salmon skin roll. The salmon skin roll, on 23 orders, has no recipe.
* Of the 11 dishes on the most orders in `qm eaten` on the store of the maintainer, 10 have a recipe: Margherita Pizza, Salmon Avocado Roll, Chicken with Broccoli, Salmon Roll, Tuna Avocado Roll, Avocado Salad, Tuna Roll, Coconut Rice, Fried Rice, Miso Soup; and Shrimp Fried Rice shares the recipe of Fried Rice.
* The tests: 2 of the checks of the book, 2 of the reader (one reads the file of the source), 2 of the text of `qm recipe` and of `qm eaten`.
