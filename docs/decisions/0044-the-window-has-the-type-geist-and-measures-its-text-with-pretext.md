---
type: Architecture Decision
title: The window has the type Geist and measures its text with Pretext
description: The window comes with one type file, Geist, and with a copy of the library Pretext, which measures text without the page. The script uses it for the lines of "Your order" and for the width of a button or a chip. What was read of the two before they came in, and what was not.
tags: [decision, desktop, app, dependency]
generated: { by: "process:claude-code", at: "2026-12-14T23:30:00Z" }
updated: 2026-12-14
sources:
  - id: loader
    resource: ../../app/ui/pretext.js
    title: The module that gives the library to the script of the screens
  - id: library
    resource: ../../app/ui/vendor/pretext/README.md
    title: The copy of Pretext, with its version and the sum of its package
  - id: screen
    resource: ../../app/ui/app.js
    title: The screens of the window, with the layout of "Your order" and of the controls
  - id: style
    resource: ../../app/ui/style.css
    title: The style sheet, with the type
---

# ADR 0044: The window has the type Geist and measures its text with Pretext

## Status

Accepted by the maintainer on 2026-12-14, in a conversation with a session: his words are with each point. It is built in the pull request of [ADR 0043](/decisions/0043-the-person-sees-the-order-before-the-list-is-stored.md); the maintainer tried the installer and said "looks good", and it was merged on 2026-12-14 (pull request 115).

## Context

The maintainer tried the installer of "Your order" and sent a picture: a line that takes two rows had its second row below the quantity. "the text should be indented under the quantity also please use geist font from now on". He had asked before for the library Pretext "to improve leading and kerning", as a later feature.

The session first made the indent with the text measurement of the browser and no library, and did not say so before it started. The maintainer asked: "are you using pretext yet?" The session said no and gave the two ways. His answer: "Use pretext so that you can shrink wrap the your order window -- i'm fraid the copy the list button gets misplaced at different widths". Then: "Pre-calculate the exact height of <div>s before mounting them so scrollbars don't jump", and: "you should use it for buttons and chips as well".

Until this record the window had no file of another party: its page, its style sheet and its script were of this repository, and its type was the type of the system.

## Decision

* **R1.** The window shall show each text in the type Geist, in a field and on a button too, from a file that comes with the program. The window shall ask no server for a type. When the file cannot be read, the window shall use the type of the system, as before.
* **R2.** The window shall come with a copy of the library Pretext, version 1.0.0, in `app/ui/vendor/pretext/`, with no file changed, with its licence, and with the address and the SHA-256 sum of the package that it was copied from.
* **R3.** When the script draws the lines of "Your order", it shall take from the library, before a line is on the page: the width of the part before the name, so that a second row starts below the name; and the height of the line.
* **R4.** The script shall lay the lines out for the one width of the column, 320 pixels (R13 of ADR 0043). The first form of this requirement made the column as wide as its widest row, which he asked for with the words "shrink wrap"; his later words, "lock the pinned div at a particular size at all times", take its place.
* **R5.** A line of "Your order" shall stay one text, so that a copy by hand gives `1 x Name`.
* **R6.** When a button or a chip with one text comes into the page, or its text changes, the script shall give it the width of that text from the library before the page draws it. A control shall never be wider than its row. The width has an effect where the control is one of a row of controls; a button that stands in a sentence keeps the width that the page gives it.
* **R7.** If the library is not there, or it cannot measure a text, then the window shall work as before this record, with the widths of the style sheet.

## What the record leaves out

* Leading and kerning of the whole window. The library measures; this record changes no spacing between rows or letters.
* The lists of the screens. Their rows keep the layout of the style sheet.
* A promise of a frame rate. He wrote "120fps"; nothing here measures a frame rate, and the session cannot measure one.

## What was read, and what was not

* **Pretext.** The package `@chenglou/pretext` 1.0.0 of the npm registry, MIT licence, with no dependency of its own. The session fetched the package file, wrote down its sum, and copied the files of `dist/` that the window uses. A second reader, an agent with no conclusion given to it, read the copied files for a request to a network, for code made from text, for a use of storage and for a write to the page; the log of the day has its result. No one compared the package with the source repository of the library, and no audit of an organization that ADR 0019 names covers it.
* **Geist.** The file `Geist-Variable.woff2` of the package `geist` 1.10.0 of the npm registry, SIL Open Font License 1.1, with its licence beside it. A type file is data that the browser reads; no one read the file itself.
* The content rule of the window is not changed: scripts and types only from the program itself. The library runs with the rights of the script of the screens, which can call each command of the window. That is the weight of this decision.

## Consequences

* The window has 12 files of script of another party, about 390 kilobytes, and one type file of 70 kilobytes. A new version of either is a copy made again, with a review like this one, never an edit by hand.
* The script of the screens is not a module; a small module, `app/ui/pretext.js`, gives it the functions.
* The text of the window has other widths than before, because the type changed. Each screen was built with the type of the system; the session saw only "Next order" with the new type.

## The steps

1. **The type, the library, "Your order" and the controls.** Built on 2026-12-14, in the pull request of ADR 0043. The session saw the screen "Next order" in Chromium without a window, with a stand-in for the program, at 760, 1000 and 2000 pixels: the type was Geist, a second row started below the name, and 22 controls had a width from the library. The second reader found that a failure of the library left old lines on the page, and that lines laid out while the screen was not shown had no room for the scroll bar; the two are corrected, and the pictures were taken again. No one saw it in the window, and no one saw another screen with the new type.

## Alternatives

* **The measurement of the browser and no library.** About fifteen lines gave the indent. The maintainer asked for the library, for the width of the column, the heights and the controls too.
* **The type from a server of types.** Not taken: the window would ask a server each time, and the content rule refuses it.
* **A build step that makes one file of the library.** Not taken: the page has no build step, and the copy stays the files of the package, which a reader can compare.
