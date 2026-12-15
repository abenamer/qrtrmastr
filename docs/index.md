---
okf_version: "0.2"
---
# Quartermaster — knowledge bundle

This bundle describes the application, its rules, and its operation. The text targets ASD-STE100 Simplified Technical English. Each concept is one file with YAML front matter. Links between concepts are bundle-relative.

# Standard

This project follows the [REAS engineering standard](https://github.com/abenamer/reas), vendored at `standards/reas/`.

* [Self-audit](self-audit.md) - Evidence and limits of REAS compliance.
* [Project terminology](terminology.md) - Project-specific technical terms.
* [STE review](ste-review.md) - Status and procedure of the Simplified Technical English review.

# Concepts

* [Application overview](concepts/application.md) - What the application does, its layers, and the code path of a command.
* [Privacy](concepts/privacy.md) - What personal data the mail carries, what is stored, and the two canaries that guard it.
* [Import](concepts/import.md) - How a mail export becomes stored messages and parsed orders, and what each message state means.
* [Product identity](concepts/identity.md) - How a printed name becomes a product, why aliases sit between lines and products, and how a mistake is corrected.
* [Recommendation](concepts/recommendation.md) - The two rules behind qm due, their thresholds, and what they cannot know.

# Reference

* [Database schema](reference/schema.md) - Every table, its purpose, and the migration that made it.
* [Command line](reference/cli.md) - The `qm` commands and their exit status.
* [Configuration](reference/configuration.md) - Every variable the application reads.
* [Files and their authority class](reference/files.md) - Each committed file with its class: authored, derived, evidence or companion.
* [Unsafe and native code in the dependencies](reference/native-code.md) - The count of unsafe items for each package, the dependencies that outside data reaches, and what Miri cannot run.
* [Build scripts and procedural macros of the dependencies](reference/build-scripts.md) - What each dependency runs on the build machine, as read on 2026-11-21.
* [Design review of the redactor and the Gmail adapter](reference/design-review.md) - The two components that handle personal data and credentials, against four principles, with the findings that are open.

# Runbooks

* [Develop and run](runbooks/develop.md) - Running qm through Docker Compose, the toolchain, the database options, the checks, and the pull-request flow.
* [Export your FreshDirect mail and import it](runbooks/takeout-export.md) - The Takeout export and the import.
* [Fetch new receipts from Gmail](runbooks/gmail-fetch.md) - The Google Cloud project, the sign-in, and qm fetch.
* [Back up the database and restore it](runbooks/backup-and-restore.md) - The backup, the restore drill, where to keep a backup, and the restore after a loss.

# Decisions

* [ADR 0001](decisions/0001-ports-and-adapters-for-a-private-tool.md) - Ports and adapters for a private tool with replaceable external systems.
* [ADR 0002](decisions/0002-pull-requests-and-the-security-review-on-every-commit.md) - Pull requests into main and the security review on every commit.
* [ADR 0003](decisions/0003-one-time-takeout-import-with-the-gmail-api-deferred.md) - One-time Takeout import, with the Gmail API deferred.
* [ADR 0004](decisions/0004-redaction-before-storage.md) - Redaction before storage.
* [ADR 0005](decisions/0005-product-identity-through-aliases.md) - Product identity through aliases.
* [ADR 0006](decisions/0006-recommendation-by-usual-gap-with-a-simple-rule-beside-it.md) - Recommendation by usual gap, with a simple rule beside it.
* [ADR 0007](decisions/0007-restaurant-mail-is-stored-at-import-and-parsed-later.md) - Restaurant mail is stored at import and parsed later.
* [ADR 0008](decisions/0008-receipts-without-a-dkim-pass-are-parsed-and-tagged.md) - Receipts without a DKIM pass are parsed and tagged.
* [ADR 0009](decisions/0009-qm-due-ranks-by-recent-habit.md) - qm due ranks by recent habit.
* [ADR 0010](decisions/0010-sizes-of-one-product-count-as-one-and-a-bulk-purchase-is-a-stock.md) - Sizes of one product count as one, and a bulk purchase is a stock.
* [ADR 0011](decisions/0011-essentials-extras-reminders-and-additions-with-a-reason.md) - Essentials, extras, reminders, and additions with a reason.
* [ADR 0012](decisions/0012-the-next-order-as-a-page-that-is-a-file.md) - The next order as a page that is a file.
* [ADR 0013](decisions/0013-new-receipts-are-fetched-from-the-gmail-api.md) - New receipts are fetched from the Gmail API.
* [ADR 0014](decisions/0014-dates-and-times-with-jiff-not-chrono.md) - Dates and times with jiff, not chrono.
* [ADR 0015](decisions/0015-reas-1-7-0-draft-and-the-order-of-its-gaps.md) - REAS 1.7.0-draft, and the order in which its gaps close.
* [ADR 0016](decisions/0016-the-documentation-checker-follows-the-checker-of-reas.md) - The documentation checker follows the checker of REAS and reads Markdown with a parser.
* [ADR 0017](decisions/0017-fuzz-targets-with-cargo-fuzz-and-a-budget-for-each-stage.md) - A fuzz target for each reader of outside bytes, with a pinned nightly toolchain and a budget for each stage.
* [ADR 0018](decisions/0018-records-for-the-dependencies-the-two-sensitive-components-and-the-backup.md) - A baseline for the unsafe code of the dependencies, the records of the build scripts and of the design review, and a backup with a restore drill.
* [ADR 0019](decisions/0019-the-gaps-that-remain-after-the-ten-steps.md) - The plan for the rules that are still partly met: the work in its order, and the maintainer's answer of 2026-11-22 to each proposed limit.
* [ADR 0020](decisions/0020-reas-1-9-0-draft-and-what-it-changes-in-the-open-gaps.md) - REAS 1.9.0-draft, what it moves in the plan of ADR 0019, and which components the maintainer recorded as consequential.
* [ADR 0021](decisions/0021-store-the-extracted-items-and-not-the-mail.md) - The store keeps the items of a receipt and not the mail; it replaces ADR 0004, and the plan of ADR 0019 is paused.
* [ADR 0022](decisions/0022-three-more-rows-of-a-freshdirect-receipt.md) - Version 3 of the FreshDirect parser reads a quantity with a unit, a substitution and a free item.
* [ADR 0023](decisions/0023-merge-receipt-names-on-a-page.md) - The user says on a page which receipt names are one item; two sizes are never merged.
* [ADR 0024](decisions/0024-the-dishes-of-a-seamless-receipt.md) - A Seamless or Grubhub receipt gives a restaurant order: the restaurant, the day and each dish with its price.
* [ADR 0025](decisions/0025-toast-receipts-and-what-square-and-clover-hold.md) - A Toast receipt gives a restaurant order; a Clover receipt names no dish; a Square receipt waits for the choice of the shops that sell food.
* [ADR 0026](decisions/0026-the-user-says-which-shops-of-square-sell-food.md) - A Square receipt is stored only for a shop that the user named as a food shop; `qm shops` asks.
* [ADR 0027](decisions/0027-what-the-household-eats-most.md) - The report of the most ordered dishes gives each dish with the options that it usually has.
* [ADR 0028](decisions/0028-recipes-for-the-dishes-that-are-ordered-most.md) - The recipes are a file of the program, written from published pages; `qm recipe` prints one.
* [ADR 0029](decisions/0029-home-swaps-in-plain-words.md) - The household says in plain words what it uses at home in place of an ingredient; a swap applies to each recipe.
* [ADR 0030](decisions/0030-the-basket-of-a-dish.md) - What the list to buy for a dish holds, how a thing of a recipe finds a product of the orders, and which things are of the pantry.
* [ADR 0043](decisions/0043-the-person-sees-the-order-before-the-list-is-stored.md) - "Your order" on the screen "Next order": each ticked row as a line of text above "I'm ready to order", which changes with each tick and can be copied; the second text box goes.
* [ADR 0044](decisions/0044-the-window-has-the-type-geist-and-measures-its-text-with-pretext.md) - The window comes with the type Geist and a copy of the library Pretext, which gives the lines of "Your order" their indent, height and width and each button and chip its width.
* [ADR 0045](decisions/0045-the-program-says-when-a-product-leaves-the-lists-and-asks-after-three-answers-not-this-time.md) - A proposal: a product with the reason "It's the wrong product" leaves the lists and stays out until the person puts it back; each move of a product out of the lists and back is said on the screen; after three orders in a row with "Not this time" the row asks one time. It closes the open questions of ADR 0038.
* [ADR 0046](decisions/0046-the-fetch-from-gmail-is-a-workaround-and-its-open-findings-stay-as-limits.md) - The fetch from Gmail with an OAuth client of the person is a workaround; the five open parts of line 6 of ADR 0019 stay as limits, nothing is built for them, and step 2 of ADR 0034 is not planned.
* [ADR 0042](decisions/0042-the-program-asks-if-a-close-product-was-bought-in-place-of-a-line.md) - When a line of an order list is not on the receipt and a purchase on no line has the same kind word, the screen asks "Did you buy … instead?"; the answer of a pair is stored, a third reason names a purchase by hand, and the next order suggests both products.
* [ADR 0041](decisions/0041-receipts-of-weee-and-a-next-order-for-each-grocer.md) - The order mail of Weee is the receipt of a second grocer; each order, product and order list belongs to one grocer, and the screens "Next order" and "What we eat at home" get a tab for each one.
* [ADR 0040](decisions/0040-the-person-opens-an-order-list-and-can-say-that-it-never-happened.md) - "See the list" opens a modal with the lines of an order list in their stored order; a list that waits can be marked as an order that never happened, at once; a list that has its receipt shows which lines the receipt does not have.
* [ADR 0039](decisions/0039-the-program-compares-the-order-list-with-the-receipt.md) - "I'm ready to order" stores the ticked rows as an order list, the window asks the person to read new receipts, and the next receipt is compared with the list; the screen asks about each line that the receipt does not have.
* [ADR 0038](decisions/0038-the-program-asks-why-a-suggested-product-is-left-out.md) - The window asks why when the person takes the tick off an essential or an extra, with nine reasons; what each reason tells the program about a habit, and the reminder at 80% of the expected lifetime of a product.
* [ADR 0037](decisions/0037-the-program-comes-with-no-recipe.md) - The ten recipes that a session wrote are removed: the recipes of the commands and of the window are the ones that the person kept, and a new installation has none.
* [ADR 0036](decisions/0036-a-recipe-from-a-page-that-the-person-chooses.md) - The window reads the ingredients of a recipe from a page whose address the person pastes for a dish, with no language model and no search by the program.
* [ADR 0035](decisions/0035-reas-1-9-1-draft-and-its-execution-protocol.md) - The copy of REAS 1.9.1-draft, the three rules whose text it changes, and the execution protocol that the project takes into its agent instructions.
* [ADR 0034](decisions/0034-the-window-fetches-from-gmail-for-a-person-with-an-oauth-client.md) - The window offers the fetch from Gmail to a person with an OAuth client of their own, with a warning; what could go wrong, and the heavier review of each change of it.
* [ADR 0033](decisions/0033-the-desktop-window-is-a-thin-tauri-shell.md) - The program gets a window for Windows and macOS, built with Tauri as a thin shell around the library; how it is built and tested, and its seven steps.
* [ADR 0032](decisions/0032-the-store-is-one-sqlite-file.md) - The store moves from a PostgreSQL server to one SQLite file, so that a person installs the program with no database; the steps of the move and the two alternatives that were tried.
* [ADR 0031](decisions/0031-the-price-of-a-dish-at-home-and-ordered.md) - The basket prints what the things of a dish cost at the prices last paid and what the dish costs ordered, and does not say which is less.

# Log

* [Update log](log.md) - Dated record of every change to this bundle and the application.
