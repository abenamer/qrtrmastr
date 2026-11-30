---
type: Technical Reference
title: Command line
description: The qm commands, their arguments, and their exit status.
tags: [cli, reference]
generated: { by: "process:claude-code", at: "2026-11-13T18:00:00Z" }
updated: 2026-11-29
sources:
  - id: cli
    resource: ../../src/adapters/cli/mod.rs
    title: Command definitions
  - id: main
    resource: ../../src/main.rs
    title: Dispatch
---

# Command line

`qm` reads its settings from the environment and an optional `.env` file ([Configuration](/reference/configuration.md)). Every command exits with status 0 on success and 1 on failure, with the error on standard error (REAS-RUST-005). Logs go to standard error at the level `RUST_LOG` sets.

The command runs as a container: `docker compose run --rm qm <command>` ([Develop and run](/runbooks/develop.md)). Inside it, your exports directory is `/data`, and your configuration directory is `/config`.

| Command | What it does | Output |
| --- | --- | --- |
| `qm migrate` | Applies the pending migrations. A second run applies nothing. | One line per applied migration, then `N applied now, M already applied`. |
| `qm import --takeout <path>` | Reads Takeout exports: a folder of `.zip` archives and `.mbox` files, one archive, or one mailbox file. Archives are read in place and nothing is extracted; one message is in memory at a time. `--mbox` is an alias. One archive is open at a time. Stores a record of each new message of FreshDirect and of the restaurant platforms, with no subject and no body, then parses each FreshDirect receipt of the run that waits and stores its order ([Import](/concepts/import.md)). Idempotent. With `--show-unread-rows`, which `qm fetch` has too, the command also prints one line for each row of a receipt that the parser could not read: the order number, the position of the row, the reason, and the shape of each cell, with `a` or `A` for each letter and `9` for each digit. No text of the row is printed and none is stored; the shape is what a new rule of the parser needs. A path that cannot be opened, a folder or archive without mail, or a broken archive is an error with status 1 whose text says what the file is and how to request it. | The report says what this run did. One line of counts: messages read, new, already known, from other senders. A line of the new messages by platform, when there are new ones. For FreshDirect, for Seamless, for Grubhub, for Toast and for Square, each only when the run read a receipt of it: receipts parsed, partial, failed, unsupported, and the anomalies or the dish rows not read; for a restaurant platform also the second mails of a stored order, when there are some. A line for the receipts of a platform that no parser has read yet and whose mail was not in the run, with what to do. `nothing new: no new mail and no receipt to read` when the run stored no message and read no receipt. |
| `qm gmail login` | Signs in to Gmail with read-only access for `qm fetch` ([Fetch new receipts from Gmail](/runbooks/gmail-fetch.md)). Prints an address to open in a browser and reads the address the browser ends on. Needs a terminal, `QM_GMAIL_CLIENT_ID` and `QM_GMAIL_CLIENT_SECRET`. | `signed in; qm fetch reads your new receipts`. |
| `qm fetch` | Reads the mail of the configured senders from Gmail, received since a week before the newest stored message, then stores and parses it as `qm import` does ([ADR 0013](/decisions/0013-new-receipts-are-fetched-from-the-gmail-api.md)). `--since YYYY-MM-DD` reads from another day; `--max N` is the most messages of one run, 500 when omitted. Idempotent. | The lines of `qm import`. |
| `qm add ITEM` | Adds an item to your next order by hand, with the reason ([ADR 0011](/decisions/0011-essentials-extras-reminders-and-additions-with-a-reason.md)). `--reason` is `out-of-stock` (none is left at home), `running-low` (almost used up), `recipe`, `new-food` or `repeat-favorite`; without it the command asks, and when it cannot ask (no terminal) it stores nothing and exits with status 1. Through Compose the question needs a terminal: `docker compose run --rm qm add miso paste`. | One line: the number of the addition, the item, the reason, and the product of your history that the text names when it names exactly one. |
| `qm drop NUMBER` | Removes one addition. Status 1 when no addition has the number. | `dropped NUMBER`. |
| `qm due` | What your next order most likely holds ([Recommendation](/concepts/recommendation.md)): the essentials and the extras of the habit rule, a shuffled "remember this?" list, and your additions with their reasons. One row per product of the habit rule: how many of the latest 20 and of the latest 50 orders hold it, the last purchase, the typical quantity. Sizes of one product count as one, and a product bought in bulk is left out and named below the list until the stock is expected to run out. With `--gap`: what you are about to run out of, by the gap rule. | The day and the order count, then the essentials, the extras, the reminders, your additions and a line for each stocked product. With `--html`: the same as one web page ([ADR 0012](/decisions/0012-the-next-order-as-a-page-that-is-a-file.md)); `scripts/due_page.sh` writes it to `next-order.html` in the exports directory and prints the path. With `--gap`: a header with the day, the order count and the order cadence, then one row per item: product, times bought, usual gap, last bought, days since, typical quantity, status. |
| `qm outline --takeout PATH --platform PLATFORM [--kind KIND] [--top N]` | For the person who writes the parser of a platform. Reads the mail of the export, stores nothing, and prints the layouts of the mail of one platform and one kind (`receipt` when omitted): how many messages have each layout, their first and last day, and the lines of one message with `a` for each small letter, `A` for each capital and `9` for each digit. A word stays readable only when it is in the list of `src/domain/outline.rs`, words that a receipt of any shop prints, such as `Subtotal` and `Tip`, and its cell holds no other word. The lengths of the words and the signs stay, so do not put an outline where others read it. `--top` is the number of layouts that are printed in full, 3 when omitted. | The counts, then each layout. |
| `qm merge page` | Prints one web page with each receipt name, its orders and dates, the items that are merged, and the suggestions ([ADR 0023](/decisions/0023-merge-receipt-names-on-a-page.md)): `qm merge page > ~/merge.html`, then open the file in a browser. The page changes nothing and loads nothing from the network. On the page you merge names into one item, take a name out, and save your choices to the file `qm-merges.json`. | The HTML document. |
| `qm merge apply [FILE]` | Applies the file of choices that the page saved; without `FILE` it reads standard input. All of the file is applied or nothing. Status 1, and no change, when the file is not of the page, is larger than 4 megabytes, names two sizes as one item, or does not fit the products of today. | `N merged item(s) in the file, N receipt name(s) set apart; N receipt name(s) changed their item`. |
| `qm eaten [--top N] [--drinks] [--html]` | The dishes that you order most from restaurants ([ADR 0027](/decisions/0027-what-the-household-eats-most.md)): for each, on how many orders and at how many restaurants, the median price of one, the day of the last order, and the options that it usually and sometimes has. A dish is counted without the number of the menu. `--top` is the number of dishes, 25 when omitted. Drinks are left out unless `--drinks` is given. `--html` prints one web page in place of the table: `qm eaten --html > ~/what-we-eat.html`. | The table, or the page. |
| `qm shops [--food NAME] [--not-food NAME] [--list]` | Square is the payment system of shops of every kind, and `qm` stores the receipts of the shops that you name as food shops and of no other ([ADR 0026](/decisions/0026-the-user-says-which-shops-of-square-sell-food.md)). Without an option it asks about each shop that waits: `y`, `n`, `s` to skip, `q` to stop. `--food` and `--not-food` store an answer for a name and can be given more than one time. `--list` prints the shops and changes nothing. For a shop without food the name and each order of it are removed; the command says how many orders went, and says when the store has seen no shop of that name, because another spelling is another shop. A name that you type as an option stays in the history of your shell; the question leaves none. After your answers, import the mail again. | The question for each shop; or the list; then how many answers were stored. |
| `qm erase-stored-mail [--yes]` | For a database that a version of before 2026-11-24 filled. Without `--yes` it counts the messages that hold a stored subject or body and the anomaly rows that hold stored cells, and changes nothing. With `--yes` it sets them to nothing in one transaction; the record of each message, each order and each line stay. A second run changes nothing. The subject and the body cannot be read back afterwards ([Privacy](/concepts/privacy.md#what-the-store-keeps)). Run an import one time before it: a receipt that no parser has read yet is parsed from its stored page, and after the command it waits for a new import of its mail. | One line with the two counts, and one more line when receipts were never parsed. |

### `qm due` options

| Option | Effect |
| --- | --- |
| `--top N` | How many extras follow the essentials; 10 when omitted. |
| `--remember N` | How many "remember this?" products; 5 when omitted. |
| `--html` | Print a web page instead of a table. Not with `--json`, `--gap` or `--simple`. |
| `--seed NUMBER` | The seed of the "remember this?" shuffle; the day when omitted. |
| `--as-of YYYY-MM-DD` | The day to judge from; today when omitted. For the habit rule it is the day a stock is judged from. |
| `--gap` | The gap rule instead. The three options below apply to it. |
| `--include-tentative` | Also items bought on more than one day and on fewer days than `min_purchases`, three by default: their usual gap is a guess. |
| `--include-lapsed` | Also items not bought for more than three usual gaps. |
| `--include-not-due` | Also items that are not due yet. |
| `--simple` | The simple rule instead: in at least half your orders and missing from the last. |
| `--json` | The same report as JSON: the product label, `product_id`, `times_bought`, `usual_gap_days`, `last_bought`, `days_since`, `typical_quantity`, `last_price`, and `status` with its `status` tag and its number. The names, their order and the text form of a date, an amount and a quantity are an interface: `src/adapters/cli/wire.rs` declares them, and the files under `tests/fixtures/synthetic/json/` are examples of each report. |

A name on a receipt can hold a character that a terminal obeys: an escape sequence, a line break, a direction mark. The tables, the report of `qm import`, the question of `qm add` and the error line show such a character as text, `\u{1b}` for the escape character. `--json` writes it as a JSON escape, `\u001b`, and the value that a program reads is the same. `--html` has the encoding of HTML; see [where a text leaves the application](/concepts/application.md#where-a-text-leaves-the-application).

## The first run

`qm --help` and `qm import --help` say what the tool needs: a Google Takeout export of your FreshDirect label ([Export your FreshDirect mail and import it](/runbooks/takeout-export.md)). The error that a first run meets names the fix: an export that cannot be opened prints the path it tried, the file to look for inside the unzipped archive and the runbook.

Commands of later milestones: `qm review`, `qm reparse --stale`, `qm alias suggest|merge|split`, `qm product rename|mute`, `qm cart`. Each is documented here when it exists.
