---
type: Architecture Decision
title: The desktop window is a thin Tauri shell
description: Why the program gets a window built with Tauri for Windows and macOS, where the code of a screen lives, how the window is built and tested when it does not run on the machine of the developer, and what the first step holds.
tags: [decision, desktop, app]
generated: { by: "process:claude-code", at: "2026-12-01T00:30:00Z" }
updated: 2026-12-04
sources:
  - id: adapter
    resource: ../../src/adapters/app/mod.rs
    title: The inbound adapter of the window
  - id: shell
    resource: ../../app/src-tauri/src/main.rs
    title: The shell
  - id: workflow
    resource: ../../.github/workflows/app.yml
    title: The workflow that builds the installers
  - id: adr-0032
    resource: 0032-the-store-is-one-sqlite-file.md
    title: ADR 0032, the store is one SQLite file
---

# ADR 0033: The desktop window is a thin Tauri shell

## Status

Accepted. The maintainer decided each point of the Context on 2026-11-29 and 2026-11-30.

## Context

The maintainer wants a desktop program that a few friends install fast, with no command line. His decisions:

* The window is built with Tauri: the screens are web pages, and the program behind them is the Rust code that exists. A toolkit in Rust only and a page in the browser of the user were the other two.
* The first version is complete: it shows the screens of the mock-up, and it also takes a Takeout file, imports, asks which shops of Square sell food, adds a home swap and merges products.
* Installers for Windows and macOS. No program for Linux now.
* The installers are not signed. The program is for the maintainer and a few friends, who are told of the warning of the operating system. Signing comes back when the program goes to more people.

The maintainer works on Windows 11 in WSL. The Linux side has no library of a desktop, and he wants nothing installed there. A try to check the shell for Windows from Linux failed: two dependencies of the library compile C, and Linux has no compiler for Windows.

## Decision

* The window is a package of its own, `app/src-tauri`, with its own lockfile. The dependencies of Tauri, about 540 packages, are not dependencies of the `qm` command, and the checks of the program are as they were.
* The shell is thin. `src/adapters/app` of the library is the inbound adapter of the window: one method of `App` for each thing that a screen shows or does, which calls a use case and gives a view. A view is a wire type (REAS-DATA-001). The shell gives each command of a screen to one method and adds no rule and no statement.
* The system shall test each behaviour of a screen in the library, without a window: `tests/app.rs` compares the JSON that a screen gets.
* The screens are plain HTML, CSS and JavaScript in `app/ui`, with no framework and no package of JavaScript. A text of the program goes into the page as text, never as HTML: a name of a dish is a text that a restaurant wrote. The content security policy lets the page load from itself only.
* The window has the permissions of the core of Tauri and no other: no file access, no shell and no network from the page.
* A person chooses a Takeout export in the file chooser of the operating system. The shell opens the chooser from Rust, with the dialog plugin of Tauri, keeps the path that the person chose, and shows it to the page; the import reads that path and no other. The page names no file, has no permission of the plugin and cannot open a file. The import is the import of `qm import`, with the senders that the program knows. One import runs at a time, and the page asks for the number of messages read while it waits.
* An answer whether a shop of Square sells food is given in the window (ADR 0026). The receipts of a shop that sells food are read by an import of the same export after the answer, which the window offers; a mail that the store has is skipped.
* The database of the window is `qm.sqlite` in the data folder that the operating system gives the program. The window makes it at the first start (ADR 0032). When it cannot open it, the window still opens and says why.
* `.github/workflows/app.yml` builds the installer for Windows and the application for macOS, for both processors of a Mac, on each pull request and on `main`, and keeps them as artifacts of the run for 14 days. It is the first place where the shell is compiled. Its jobs are not required by branch protection; the maintainer decides that.
* `scripts/check.sh lists` knows the workflow: it must run no check of its own, have no line that lets a job pass without its build, and no job with the name of a required check. `scripts/check.sh audit` reads the lockfile of the shell.
* `tauri` 2.13.0 and `tauri-build` 2.8.0 are pinned, the release of 2026-11-28. A session first pinned the release of 2026-11-18, for the preference of REAS-SEC-001 for a version that is more than a few days old. Its lockfile has `glib` 0.18.5, which has an advisory of moderate severity, and the required job `dependency-review` refuses it; the package is of the Linux side of Tauri and is not compiled here. The maintainer chose the newer release, whose lockfile does not have it, over an exception for the advisory.
* The work has seven steps, each a pull request: (1) the shell, the workflow and the screen "What we eat"; (2) a Takeout file, the import and the shops; (3) the next order; (4) a dish with its recipe, its basket and its prices; (5) the home swaps; (6) the merge of products; (7) the first start, the backup and the finish. The import was step 5 at first; the maintainer opened the first installer and said that a window that cannot import is of no use.

## Consequences

* A person installs one file. It warns: Windows shows "Windows protected your PC", and macOS refuses the first opening until the person allows it in the settings.
* The developer cannot run the window. A screen is checked in a headless browser with a stand-in for the program, and the shell is compiled only in the workflow. A fault of the shell is found one run of CI later than a fault of the library.
* The shell has no lint run and no test of its own. It is 60 lines that pass values through; `cargo clippy` for it on the two systems is a gap.
* The lockfile of the shell, 538 packages, has one advisory that `cargo audit` reports as a warning and none as a vulnerability on 2026-11-30: `chrono` is unmaintained. The release of Tauri is two days old on that day. No dependency of the shell was reviewed. `cargo deny` and the unsafe count do not read the lockfile of the shell.
* The data of the window is in another folder than the data of `qm` in WSL. A person who has both copies the file.
* A database file must open in each build. The first installer for Windows refused a database that the Linux build made: "migration 1 was previously applied but has been modified". A checkout on Windows changed the line ends of the migration file, and with them its checksum. `.gitattributes` now gives each text file the line ends of Unix in each checkout. No test runs on Windows, so no test proves it; the maintainer opens the file in the next installer.
* The screens of the JavaScript are a second language in the repository.

## Later

What the maintainer asked for and put after the seven steps:

* The headers of a table sort the table (2026-11-30, for the screen "What we eat").
* The import shows how much of the export is read, in percent of its bytes (2026-12-02). The number of messages of an export is not known before it is read; the size of each mailbox file is, also inside an archive. A mail with a large attachment moves the number more than a small mail.
* The sign-in to Google in the window (2026-12-02): step 2 of [ADR 0034](/decisions/0034-the-window-fetches-from-gmail-for-a-person-with-an-oauth-client.md). Until it is built, a person who has the window only cannot sign in.
* A pantry that starts empty and that the person stocks (2026-12-04). The pantry of a basket is a list of thirteen kinds in the source ([ADR 0030](/decisions/0030-the-basket-of-a-dish.md)), written from the ten recipes that are removed since ([ADR 0037](/decisions/0037-the-program-comes-with-no-recipe.md)). The maintainer: "i think the pantry should be empty too and maybe we should have a page that is 'stock your pantry'". Not started.
* The program goes through a purchase at the shop for the person (2026-12-02). The button "Copy ticked items" makes a list of text and puts nothing into a cart; the maintainer wants the order placed and not carried over by hand. It is a large piece of work with a sign-in at a shop and with money, and it needs a decision record of its own before any of it is built.

Before step 3, by a decision of the maintainer on 2026-12-02: the fetch from Gmail in the window, which is [ADR 0034](/decisions/0034-the-window-fetches-from-gmail-for-a-person-with-an-oauth-client.md). The page still opens no connection; the program behind it does, for a person who gives an OAuth client.

## Alternatives

* **A toolkit in Rust only (egui, Slint, Dioxus).** Refused by the maintainer: the mock-up that he approved is HTML, and the screens are text, tables and links.
* **A local server and the browser of the user.** Refused by the maintainer: it is no installed program, and a local server is a thing to secure.
* **The libraries of a desktop in WSL, or a build on Windows.** Not chosen by the maintainer: both install on his machine.
* **The shell in the package of the program.** Not done: each check of the program would then need the libraries of a desktop, and the dependencies of Tauri would be the dependencies of the command.

## Runs

* 2026-12-04: the screen "What we eat at home", asked for by the maintainer: "what we eat is actually two screens -- what we eat at home and what we eat out", and "it's helpful for the user to know the times they've purchased say milk and bread". The window had no list of the products of the grocery orders; the screen "What we eat" had the dishes of the restaurant orders only, and is "What we eat out" now. The new screen lists each product with its size, on how many orders it is, the price last paid and the day of the latest order, the product on the most orders first (`most_bought_first` in `src/domain/basket.rs`; `WhatWeBuy` in `src/application/basket.rs`, which reads the purchases as the basket does; no table and no query is new). A field finds a product by words of its name; the field asks the program nothing. Products that the person merged are one product. The maintainer saw a mock-up before the screen was finished and asked for three things in turn: a tick box on each product that puts it in the next order; the question for the reason after the tick, not a reason that the program chooses ("why not ask the the user after they tick"); and the five reasons on one line. So a tick asks "Why?" with the five reasons in few words (out of stock, running low, for a recipe, new to try, favorite); the answer adds the product by its name with that reason, and the row says so; a tick that is taken off takes that addition off. A product is ticked when the next order has an addition with the words of its name. Nothing is added before the answer. One more test in `tests/app.rs`, one in the domain, more facts in a test of the store, and 22 checks of the screen.
* Step 4, on 2026-12-03, is the screen "Recipes" of [ADR 0036](/decisions/0036-a-recipe-from-a-page-that-the-person-chooses.md): a dish with a recipe that the person chose and the things of it that the orders do not have. Its runs are in that record. The price of a dish at home beside the price ordered is not on the screen yet.
* Step 3, on 2026-12-02: the screen "Next order", which the window now opens on. It shows what `qm due` gives by the habit rule: the essentials, 10 extras, 5 products of "Remember this?", the additions by hand and the products that are left out as stocked. A person ticks rows and copies them as text, adds an item with its reason, and takes an addition off. `tests/app.rs`, 3 more tests, 21 in all: the screen with no order and after the import of a receipt, as JSON; an addition and its removal, and the refusal of a text that is no item, of a reason that is none and of a number that is on no list; the day of the clock. One test in `src/adapters/app`: each list of a report that is written by hand, with a product by weight, a reminder and a stocked product. The screen in headless Chromium with a stand-in: 18 checks, among them that a name of markup is shown as text, that a tick stays after an addition, and that the copy holds the ticked rows. The button "Copy ticked items" shows the text and selects it, and asks the window for the clipboard. The window on Windows, by the maintainer, from the installer of pull request 82, on 2026-12-02: he ran it, and the copy of the ticked items worked, so the window gives the clipboard to the page there. Not run: the window on macOS.
* Step 2, on 2026-11-30. `tests/app.rs`, 3 more tests, 7 in all: an import of a mailbox file with a grocery receipt, two receipts of Square and a mail of another sender, then the two answers and a second import that reads the receipt of the shop that sells food; an export that is not there and a name that is none, each an error with a text, and an import after the error; of two imports at one time, one runs and the other is refused. The screen in a headless browser with a stand-in, read by a session, through the whole flow. A first form showed a line that the page had hidden, because a rule of a class won over the `hidden` attribute; a rule for `[hidden]` corrects it. `tauri-plugin-dialog` is pinned at 2.9.0, the release of that day: the release of a month before does not resolve with `tauri` 2.13.0.

* Step 1, on 2026-11-30. `tests/app.rs`, 4 tests: the first start makes the database and the screen is empty; the screen has each dish with its options, its price and its recipe, as JSON; a file that is no database is an error with a text; the work of a screen can move between threads.
* The screen in a headless browser with a stand-in, read by a session: with three dishes, with none, and with an error of the program. A dish whose name is an image tag with a script was shown as its text, and the script did not run.
* The shell was not compiled before the pull request. In pull request 69 the workflow built the application for macOS at the first run and the installer for Windows at the second, after `TokenFile::save` of the Gmail adapter was made to compile on Windows; both with the release of 2026-11-18.
