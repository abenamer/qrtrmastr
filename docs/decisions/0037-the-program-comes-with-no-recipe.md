---
type: Architecture Decision
title: The program comes with no recipe
description: Why the ten recipes that a session wrote are removed from the program, where the recipes of the commands and of the window come from now, and what a new installation shows.
tags: [decision, recipes, desktop, app]
generated: { by: "process:claude-code", at: "2026-12-03T23:00:00Z" }
updated: 2026-12-03
sources:
  - id: book
    resource: ../../src/domain/recipe_page.rs
    title: The book of the kept recipes
  - id: rules
    resource: ../../src/domain/recipe.rs
    title: A recipe and the checks of the book
  - id: adr-0028
    resource: 0028-recipes-for-the-dishes-that-are-ordered-most.md
    title: ADR 0028, recipes for the dishes that are ordered most
  - id: adr-0036
    resource: 0036-a-recipe-from-a-page-that-the-person-chooses.md
    title: ADR 0036, a recipe from a page that the person chooses
---

# ADR 0037: The program comes with no recipe

## Status

Accepted. The maintainer decided it on 2026-12-03. It replaces the first decision of [ADR 0028](/decisions/0028-recipes-for-the-dishes-that-are-ordered-most.md), that the recipes are a file of the program, and the line of [ADR 0036](/decisions/0036-a-recipe-from-a-page-that-the-person-chooses.md) that says that the ten recipes of the program stay.

## Context

The program had ten recipes in one file of its source, which a session wrote from published pages (ADR 0028). Each installer carried them. Since ADR 0036 a person keeps a recipe for a dish from a page that they choose, and the maintainer refused that a session writes more recipes.

The maintainer tried the window from the installer of pull request 88. The screen "What we eat" showed the mark "recipe" beside dishes for which he kept nothing: the mark was for the ten recipes. He asked what they are, and decided:

* "there should be no default recipes when the user first opens a newly installed qrtrmastr desktop app".
* Asked if the commands keep the ten recipes: "it should not ship with any recipes".

The reasons are his earlier ones: he chooses each recipe himself, and a recipe that a session wrote is a recipe that a model wrote.

## Decision

* The file of the ten recipes and its reader are removed. The program holds no recipe in its source.
* The system shall make the book of recipes from the recipes that the person kept, and from nothing else. One function makes it, `book_of` in `src/domain/recipe_page.rs`. A kept recipe has the name of its dish in the book.
* When a command or a screen needs a recipe, the system shall read the kept recipes from the store: `qm recipe`, `qm basket`, `qm swap`, `qm eaten`, and the screens "What we eat" and "Recipes".
* While no recipe is kept, the system shall show no recipe and no mark of one: `qm recipe` says that no recipe is kept and where a person keeps one; a name finds no recipe, with status 1; the screen "What we eat" has no mark.
* A person keeps a recipe in the window, on the screen "Recipes". No command keeps one.
* The form of a recipe and the checks of the book (ADR 0028) stay: the basket ([ADR 0030](/decisions/0030-the-basket-of-a-dish.md)) and the home swaps ([ADR 0029](/decisions/0029-home-swaps-in-plain-words.md)) read them as before.

## Consequences

* A new installation has no recipe until the person keeps one. The maintainer keeps the recipes that he wants again, from pages.
* A kept recipe has no parts, no note and no recipe that it needs first: the book of kept recipes has none of these. The code that reads them stays, because the form of a recipe stays.
* The items of a kept recipe come from a rule (ADR 0036), not from a session. A home swap and a basket match on what the rule found; the misses of the rule are in ADR 0036.
* A kept recipe with no line that names an item has nothing for a basket and is not in the book. When the store holds one dish in two ways of capitals, the first is in the book.
* `qm recipe` opens the database also for the list; before, the list needed none.
* The records of the ten recipes, of the pages that were read and of their limits stay in ADR 0028 as history.

## Alternatives considered

* **The window shows no recipe of the program, and the commands keep the ten.** Refused by the maintainer: the program comes with none.
* **Remove `qm recipe`, `qm basket` and `qm swap`.** Not taken: the home swaps and the basket are steps of the window that are to come ([ADR 0033](/decisions/0033-the-desktop-window-is-a-thin-tauri-shell.md)), and they need recipes to work on.

## Runs

* 2026-12-03: `cargo test --lib recipe` (30 passed), `cargo test --test cli` and `cargo test --test app`, and `scripts/check.sh all`; the log of that day has the results.
