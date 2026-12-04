---
type: Architecture Decision
title: A recipe from a page that the person chooses
description: Why the desktop window reads the ingredients of a recipe from a page whose address the person pastes, with no language model and no search by the program, what the window says about a page, what is stored, what could go wrong, and the steps.
tags: [decision, desktop, app, recipes, security]
generated: { by: "process:claude-code", at: "2026-12-02T22:00:00Z" }
updated: 2026-12-04
sources:
  - id: adapter
    resource: ../../src/adapters/app/mod.rs
    title: The inbound adapter of the window
  - id: adr-0037
    resource: 0037-the-program-comes-with-no-recipe.md
    title: ADR 0037, the program comes with no recipe
  - id: adr-0028
    resource: 0028-recipes-for-the-dishes-that-are-ordered-most.md
    title: ADR 0028, recipes for the dishes that are ordered most
  - id: adr-0030
    resource: 0030-the-basket-of-a-dish.md
    title: ADR 0030, the basket of a dish
  - id: adr-0033
    resource: 0033-the-desktop-window-is-a-thin-tauri-shell.md
    title: ADR 0033, the desktop window is a thin Tauri shell
---

# ADR 0036: A recipe from a page that the person chooses

## Status

Accepted by the maintainer on 2026-12-03. He decided the points of the Context on 2026-12-02, approved a mock-up of the screen on 2026-12-03, and then accepted the record with what a session proposed in it. Step 1 is built; no screen yet. The record was proposed with the number 0035; it took 0036 when the record of REAS 1.9.1-draft reached `main` first with that number.

## Context

The program knows the dishes that the household orders most from restaurants ([ADR 0027](/decisions/0027-what-the-household-eats-most.md)). It has recipes for ten of them, which a session wrote from published pages ([ADR 0028](/decisions/0028-recipes-for-the-dishes-that-are-ordered-most.md)), and `qm basket` says what to buy for a dish ([ADR 0030](/decisions/0030-the-basket-of-a-dish.md)). The maintainer wants the window to go from the meals that he likes to recipes for them, and from a recipe to items for the next order. His decisions:

* No language model finds or writes a recipe. He said so two times: for a model inside the window, and for a session that writes more recipes.
* The person chooses the recipe. In his words: "i like the more manual concept because often the recipes are crazy".
* The window shows the meals that he eats most and suggests words to search with. He searches in his browser.
* He pastes the address of a page, and the window says whether it can read the ingredients of that page.
* Each meal has a text field of its own for that address.
* He looks at cooking.nytimes.com first: its recipes are easier to make. The window names no site: on 2026-12-03 he asked that the address of a search of that site is not shown.

What a session tried on 2026-12-02. A program that is not signed in got a recipe page of cooking.nytimes.com and read its recipe block: the name, how much it makes, and 15 ingredients, each a line of text such as "1 egg, beaten lightly with 1 teaspoon water". The block is the `application/ld+json` data of the type `Recipe` of schema.org, which many recipe sites put into a page. One page on one day was read; the site can change this.

## Decision

The screen "Recipes":

* The window gets a fourth screen, "Recipes". "What we eat" stays a plain list. The maintainer approved a mock-up of the screen on 2026-12-03.
* The screen lists the dishes of "What we eat", the one on the most orders first: for each its orders, its places, the price of one ordered and the day of the last order.
* Below a dish the window suggests words to search with: the name of the dish and the word "recipe", and the same with an option that the dish usually has. A click copies the words. The window names no site, opens no browser and runs no search.
* Each dish has a text field for the address of a recipe page, with the button "Read this recipe". A paste into the field reads the page too.
* The window answers below the field with one of these: it read the recipe, with its title, how much it makes and each ingredient line; or the page cannot be reached; or the page holds no recipe that the program can read; or the text is no address of a page. Each answer names what to do next.
* For a recipe that was read the window shows its title, how much it makes, and each ingredient line in a list, as the page has it. It asks one question, "Is this the recipe you want for this dish?", with the buttons "Keep it" and "Not this one". The maintainer asked for this on 2026-12-03: the person is not asked to check line for line, and will probably not look closely. A dish has one kept recipe; a new one takes the place of the old one.
* Because the person does not look closely, the program looks. It says in a line above the list what looks wrong, and stops nothing: the title of the recipe has no word of the name of the dish; the recipe has fewer than 3 lines or more than 40; in a third of the lines or more, and in two or more, the rule found nothing to buy. The checks read words and counts, and no meaning.
* The program holds the recipe that it read until the person keeps it or reads another page. "Keep it" gives the program the name of the dish and no recipe.
* A dish with a kept recipe shows its address in the field, with the title of the recipe.
* For a kept recipe the window shows the things of it that the orders do not have, by the basket of ADR 0030: after the home swaps, and without the things of the pantry. Each is shown with the line of the recipe below it, which says how much, and has the button "Add to next order", which adds that line with the reason "making a recipe" ([ADR 0011](/decisions/0011-essentials-extras-reminders-and-additions-with-a-reason.md)). The window does not show the item beside each line, and has no place to correct one yet: the use case of step 2 is there for it.

Reading a page:

* The system shall read only an address that starts with `https://` and names a host by a name: no address of a number, no `localhost`, no port. The last part of the name has letters only, or is a name in the form of other alphabets (`xn--`): each form of a number address that a lookup reads, such as `127.1` and `0x7f.0x1`, has a last part with a digit.
* The system shall use no proxy, also when a variable of the environment names one: a proxy looks the name up itself and gets the address of the page.
* The system shall follow no redirect. When a page answers with one, the window says that the page moved and asks for its new address.
* The system shall read at most 4 mebibytes of a page and wait at most 30 seconds, and shall send no cookie and no sign-in.
* The system shall read the `application/ld+json` blocks of the page and nothing else of it, and shall run nothing of the page. It finds the blocks in one pass over the text of the page and builds no tree of the page: the time of the reading grows with the size of the page and no faster.
* A page has a recipe when a block has the type `Recipe` and a list `recipeIngredient` with one line or more. The program takes the name, `recipeYield` and the lines. It takes no method, no picture and no text of a person.
* An ingredient line gets its item, the plain name that the basket matches on, by a rule without a model. What is in parentheses is taken off. The line is read in its parts between commas, and the item comes from the first part that names a thing: of two things with "or" between them the first; without words after it such as "to taste"; and without the words of an amount at its start, which are a number, a unit, and a word that says how the thing is cut, kept or sized. The rule is version 1 of a parser. It is tested on fixtures that are made up, and its results on a list of real lines of public pages are in this record before the screen uses it.
* The person sees each line and its item, and corrects an item that is wrong.

What is stored:

* A kept recipe is in the database of the person: the dish, the title, the address, how much it makes, the day it was read, and each ingredient line with its item. A migration adds the tables.
* A page that was read and not kept leaves nothing.
* The ten recipes of the program stay. A kept recipe of the person for a dish comes before the recipe of the program for it. (Changed on 2026-12-03 by [ADR 0037](/decisions/0037-the-program-comes-with-no-recipe.md): the program comes with no recipe, and the kept recipes are the only ones.)
* An ingredient line is a text that another party wrote. The store takes it as a parameter, and a screen shows it as text.

Where the code is:

* A reader of recipe pages in `src/adapters`, with a port of the application layer, so that a test gives it a page without a connection. The methods of `App` call the use cases (ADR 0033).
* The reader of the page gets a fuzz target with its seed, as each reader of outside bytes does ([ADR 0017](/decisions/0017-fuzz-targets-with-cargo-fuzz-and-a-budget-for-each-stage.md)).

## What could go wrong

1. The address names a machine of the person or of their network, and the window reads a page that the open web cannot. The system shall refuse an address without a host name, with a port, or with `localhost`, and shall follow no redirect. A name that leads to a private address is not prevented by this; the answer of such a page is read as a recipe page only, and nothing of it is shown but a recipe. Decided in step 1: the reader looks the name up before it asks for the page, and refuses the name when one of its addresses is not of the open web: of this computer, of a private, a shared (100.64.0.0/10) or a link-local network, of a kept or a test range, and of IPv6 each address outside `2000::/3` and the ranges in it that carry an IPv4 address. On a network that has IPv6 only and reaches IPv4 sites through `64:ff9b::/96`, the reader refuses those sites. The lookup of the operating system has no time limit of its own. The HTTP client looks the name up again when it connects. A site that gives two answers to the two lookups is not caught; the answer of such a page is still read as a recipe page only.
2. A page is very large, or never ends. The limits of size and time stop the reading.
3. A page holds a text that is made to look like a part of the window, or a script, in the name of a recipe or in an ingredient. The system shall show each text of a page as text.
4. The rule of the item reads a line wrongly. On the screen of step 3 the person does not see the item beside the line and cannot correct it there. A thing that the rule read wrongly is then missing from the things to add, or is there under a wrong name; the person sees the name of each thing before they add it. The use case that corrects an item exists since step 2 and has no place on a screen yet.
5. A site ends the reading by programs, or moves the ingredients behind its sign-in. The window then says that the page holds no recipe that it can read. Nothing else of the program needs the site.
6. The terms of a site do not allow a program to read its pages. The window reads one page for one click of the person, for their own use, and no more. Whether that is allowed for a site is a question for the person; the screen says so once.
7. The address of a page that the person pasted says what they want to cook. It is stored in the database of the person and sent to the site of the page, and to no other place. A pasted address takes the place of what the field holds, so that two addresses are not sent to the first site as one.
8. A script that runs in the page of the window can ask the program to read a page. Since step 3 it can then reach a named site of the open web over HTTPS, with an address of its choice of up to 2000 characters, and get back the title, the yield and the ingredient lines of a recipe block; it can keep what it read under the name of any dish. Before, the page could open no connection. No script of another party runs in the page: the content security policy lets the page load its own script only, and each text of a page of the web is shown as text. The program reads one page at a time.

## Consequences

* The window opens a connection of a second kind: to a site that the person names. The window of ADR 0033 opened none, and the fetch from Gmail (ADR 0034) talks to Google only.
* No model is in the path: not in the window, and not in the making of a recipe.
* The person does more by hand than with a search by the program: a search in the browser, a copy of an address, a look at the ingredients.
* A recipe of the program and a recipe of the person have two forms: the first has items that a session wrote, the second has items that a rule made. The basket works on the items of both.
* The window still cannot open the browser. The person copies the words or the address of the search.
* Step 4 of ADR 0033, "a dish with its recipe, its basket and its prices", is this work. The price of a dish at home and ordered ([ADR 0031](/decisions/0031-the-price-of-a-dish-at-home-and-ordered.md)) comes with the basket.

## The steps

Each is a pull request:

1. The reader of a recipe page and the rule of the item, with their fixtures, the fuzz target and the results of the rule on real lines. No screen.
2. The tables and the kept recipe: the use cases to try a page, to keep a recipe and to correct an item.
3. The screen "Recipes": the dishes with a field for each, the search words, the answer, the ingredients with what the basket says, and the buttons that keep a recipe and add a new ingredient to the next order.

## Runs

* 2026-12-04: the list of a kept recipe is compared with the next order. The maintainer read the list of pull request 90, which said "not in your orders" for a thing that no stored order has, and said that he expected the things of the recipe that the next order does not have. He confirmed the sentence: "To buy for it: 6 things, 4 not in your next order." Each thing now says "In your next order", with the line of the order that has it, or "Not in your next order", with the button. The next order here is its essentials and what the person added; the extras and the reminders are proposals and do not count. A line of the order has a thing when it is of the kind of the thing, by the test that finds the product of a thing (`is_the_thing` in `src/domain/basket.rs`). After an addition the thing is in the order and the count is one less. A kept recipe is one line with that count, closed until the person opens it, because the maintainer said that the open list takes too much of the height of the screen; it is open after "Keep it". The product that was bought last stays, as a line of a thing that the order does not have. An addition is the thing when it is the text of the button, when the item rule reads the thing in it, or when it is of the kind; an addition comes before an essential. Limits: a wrong match of the kind test is a wrong "In your next order", and a thing of one word is each product whose kind ends in that word ("milk" is "Oat Milk", "butter" is "Peanut Butter"); and the person ticks an essential on the screen "Next order", which this list does not read.
* 2026-12-03: the whole basket of a kept recipe on the screen, the first of three things that the window lacked beside the commands. The maintainer asked for a list of what the commands do and the window does not, and said "go" for this one. A kept recipe now shows: each line of its page, behind one click; each thing to buy in the order of the recipe, with the line that says how much, the product of that kind that was bought last with its price and its day, or "Not in your orders", and what the recipe says when a home swap changed the thing; the things of the pantry; and what the things cost at home beside what the meal costs ordered ([ADR 0030](/decisions/0030-the-basket-of-a-dish.md), [ADR 0031](/decisions/0031-the-price-of-a-dish-at-home-and-ordered.md)). Each thing has the button "Add to next order", also a thing that is in the orders: the recipe needs it bought again. A thing whose name is longer than an addition is shown without a button; before, it was not shown. The limits of the cost are the ones of ADR 0031: whole packs, no pantry, no price of one meal. 29 tests in `tests/app.rs` and 11 checks of the screen.
* The window on Windows, by the maintainer, on 2026-12-03, from the installer of pull request 88: it read a recipe page of a site, he kept the recipe, and he added four things of it to the next order: a pizza dough, a cheese, basil leaves and a seasoning mix. This is the first page of a site that the window read. He said that the additions do not say how much to buy: an addition was the name of the thing only. Since then the list of a kept recipe shows, below each thing, the line of the recipe, and the button adds that line, such as "1 pound uncooked pizza dough". When a home swap changed the thing, the button adds the name of the thing, because the line of the recipe names what the household does not buy. One more test in `tests/app.rs`, 29 in all, and 4 checks of the screen. He also asked that the button "Read this recipe" stays, beside the read at a paste: it is for an address that was typed, and for a second try. He clicked the mark "recipe" of a dish on "What we eat" and expected the Recipes screen at that meal; the mark was a text only. Since then the mark is a button that opens the Recipes screen at the meal, and a dish with a kept recipe has the mark too. 7 checks of the screen.
* Step 3, on 2026-12-03: the screen "Recipes", after a second mock-up that the maintainer approved on that day. `src/adapters/app`: `recipes`, `read_recipe`, `keep_recipe`. `tests/app.rs`, 7 more tests, 28 in all, with a function in the place of the recipe pages: a recipe read for a dish, kept, and shown with what the orders do not have; a recipe that looks wrong, with its doubts, and each refusal with its text; a recipe is kept only for the dish that it was read for, and one time; the screen with each dish, its search words and its kept recipe, as JSON; each doubt with its sentence, and one page read at a time; a kept recipe lists only what the orders do not have; a kept recipe is found for its dish in other capitals, and a keep that the store refused can be tried again. In the domain, 2 more tests: each doubt below, at and above its limit; a kept recipe in the form that the basket reads. The screen in headless Chromium with a stand-in: 22 checks, among them that a title and an ingredient line of markup are shown as text and run nothing, that "Keep it" gives the name of the dish only, and that the screen names no site. Not run: the window, and a page of a site read from it.
* The review of step 3 by a second reader, before the commit, found no way for a text of a page to run in the window and no way to keep a recipe for another dish than the one it was read for. It found faults of the screen and of the program, corrected in the step: "Not this one" showed the recipe of before a keep; a pasted address was put behind the one in the field and read as one address; a recipe that was read could be refused when it was kept, and was then lost; a kept recipe was not found when the orders print its dish in other capitals; two pages could be read at one time, and the screen could show another recipe than the one that the program held. It also named what a script in the page could do since this step, which is line 8 of the list above. Known and not corrected: the check of the title passes when the dish and the title share one word ("Fried Rice" and "Fried Chicken"), and says nothing for a name with no word of three letters; a recipe that was read for one dish is no longer there to keep after a page is read for another; a thing that was added to the next order can be added again after the screen is opened again; a dish whose name is longer than 200 characters gets no recipe.
* Step 2, on 2026-12-03: the kept recipe. A migration adds `kept_recipes` and `kept_recipe_lines`. The use cases read the recipe of a page, keep it for a dish, give the recipe of a dish, and correct the item of a line; a text with no letter takes the item of a line away. A new recipe for a dish takes the place of the old one in one transaction, with its lines and their corrected items. Each text that is read back from the store goes through the checks that a recipe of a page goes through. In the domain, 3 more tests: a recipe of a page kept for a dish; a name of a dish and an item at, below and above their limits; a kept recipe with a text that is not one of a recipe. In the use cases, 4 tests with a double at each port: a text that is no address asks for no page; one recipe for a dish; an item corrected, taken away and refused; an error of the store through each use case. Against SQLite, 5 tests: the whole path with the made-up page; a new recipe in the place of the old one, and texts with the signs of SQL; a correction on one line of one dish; a line that the store refuses, by a trigger of the test, leaves the recipe of before; a stored recipe that the domain refuses is named with its table and its number. No screen and no command yet.
* Step 1, on 2026-12-03: the address of a page, the rule of the item (version 1) and the reader of a page, with no screen. In the domain, 5 tests: an address that is taken; each refusal of an address, at, below and above its length, with seven forms of a number address; 28 lines with their items; lines with no item. In the adapter, 9 tests: a made-up page of a recipe site; a recipe as one value, in a list, in a graph and with a list of types; 16 pages that hold no recipe that can be read, and one at each limit; a block that is deep or long; which addresses are of the open web; a local server for a page, a redirect, an error, a page of the most bytes and of one more; that a name is looked up first and that one that is not public gets no request; the lookup of the system; the blocks of a page in one pass, with a page of 400,000 open elements that is read in under five seconds. A fuzz target, `recipe_page`, with four seeds: the seventh target.
* The rule on real lines. The 15 ingredient lines of one public recipe page of cooking.nytimes.com, "Deluxe Fried Rice (Yangzhou Chau Fan)", read on 2026-12-02. 14 items are the thing of the line: `peanut oil`, `salt`, `egg`, `ginger`, `chinese roast pork`, `shrimp`, `ham`, `snow peas`, `dry sherry`, `chicken stock`, `scallion`, `plain rice`, `white pepper`, `sugar`. One is wrong: "Approximately a quarter of a small head of iceberg lettuce, cut to match the snow peas" gives the whole first part and not `iceberg lettuce`, because the line starts with a word that is no amount. The first form of the rule lost the thing of "1 1/2 pounds boneless, skinless chicken thighs", a line of a test, and gave `white pepper as desired`; the rule reads the parts between commas and takes words such as "as desired" off since then. One page is a small sample: the rule was made with these lines in view, so the count says little about other pages. A person sees each item beside its line and corrects it; that correction is step 2.
* The review of step 1 by a second reader, before the commit, found what the first form got wrong, and the step corrects each: the page was built into a tree, which for a page of 800 kilobytes of open elements took 30 seconds and for 4 mebibytes many minutes, on a thread of the executor and outside each limit; an address such as `https://0x7f.0x1/` was taken, and only the check of the lookup stood before it; a proxy of the environment was used; no test held that the reader makes the check of the lookup; the shared range and others counted as the open web; a read that failed in the body was called a page that is too large; marks of direction that are not seen stayed in a title. It also found lines that the rule read wrongly, corrected since: `2 or 3 tomatoes`, `400g flour`, `1-inch piece ginger`, `1 - 2 cups flour`, `1 tablespoon hot sauce`. Wrong still, and known: `Cloves` alone gives no item, because the word is a unit; `1 T sugar` gives `t sugar`; `3 eggs / 150 g` keeps the amount after the slash; and the line of the lettuce above.
* Not run: a page of a site from the program on the machine of a person. The reader got a page from a local server over plain HTTP in its tests. No test asks a site of the open web for a page, and none looks a name up through the network.

## Alternatives

* **A language model in the window finds a recipe.** Refused by the maintainer.
* **A session writes more recipes of the program.** Refused by the maintainer: it is a model too.
* **The program searches a site and shows the titles.** A session saw that a search of cooking.nytimes.com gives its recipe links to a program. Not chosen by the maintainer: he searches in his browser and pastes the address.
* **Only cooking.nytimes.com.** The window would talk to one more host and no other. Not chosen in this record: the maintainer pastes addresses and wants to know whether each can be read, so the host is his choice. It can be the first limit if the review of step 1 asks for it.
* **A search by Google from the program.** Google does not let a program read its result pages; its search API needs a key.
