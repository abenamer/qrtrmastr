---
type: Technical Reference
title: Database schema
description: The tables and the view of the store in SQLite, how each kind of value is stored, and the rules for a change of the schema.
tags: [database, schema, sqlite]
generated: { by: "process:claude-code", at: "2026-11-30T23:30:00Z" }
updated: 2026-12-14
sources:
  - id: schema
    resource: ../../migrations-sqlite/0001_schema.sql
    title: The schema of the store in SQLite
  - id: leave-out
    resource: ../../migrations-sqlite/0003_leave_out_events.sql
    title: The events of the question "Why?" and the days away
  - id: order-lists
    resource: ../../migrations-sqlite/0004_order_lists.sql
    title: The order lists, their comparison with a receipt, and the use of the window
  - id: order-list-set-aside
    resource: ../../migrations-sqlite/0005_order_list_set_aside.sql
    title: Why an order list no longer holds the screen
  - id: order-list-still-coming
    resource: ../../migrations-sqlite/0006_order_list_still_coming.sql
    title: When the person said that an order is still coming
  - id: grocers
    resource: ../../migrations-sqlite/0007_grocers.sql
    title: The grocer of each order, product, alias, addition and order list
  - id: weee-platform
    resource: ../../migrations-sqlite/0008_weee_platform.sql
    title: The platform Weee, and an alias of one grocer
  - id: order-discount
    resource: ../../migrations-sqlite/0009_order_discount.sql
    title: The discount of an order
  - id: close-answers
    resource: ../../migrations-sqlite/0010_close_answers.sql
    title: The answers about pairs of products, and the purchase that a line was bought by
  - id: values
    resource: ../../src/adapters/sqlite/values.rs
    title: How a value of the domain is a value of a column
  - id: adr-0032
    resource: ../decisions/0032-the-store-is-one-sqlite-file.md
    title: ADR 0032, the store is one SQLite file
---

# Database schema

The store is one SQLite file ([ADR 0032](/decisions/0032-the-store-is-one-sqlite-file.md)). Its migrations live in `migrations-sqlite/` and only add. A command applies the pending ones when it opens the file; SQLx records each in `_sqlx_migrations`. A check constraint that lists values is named `<table>_<column>_check` and matches a `text_enum!` in `src/domain/states.rs`; a test inserts each value of each list. The first migration holds what the eleven migrations of the PostgreSQL store of before made, which the decision records of that time describe.

| Table or view | Purpose | Key |
| --- | --- | --- |
| `raw_messages` | One imported mail: its key, platform, kind, date, DKIM result and source hash, with its parse state and version. The platform is one of the eight of `Platform`; `weee` is there from the migration `0008_weee_platform.sql`. No column holds a subject or a body ([ADR 0021](/decisions/0021-store-the-extracted-items-and-not-the-mail.md)). | `message_key` unique; `source_sha256` unique |
| `parse_attempts` | One row per parser run over a message: parser, version, outcome, error, anomaly count. | identity |
| `grocery_orders` | One order as the receipt states it, with its totals and whether it reconciled. `discount_cents` is what the receipt takes off the order, such as a coupon of Weee, from the migration `0009_order_discount.sql`; null when the receipt prints none. The number has the form of its grocer: 11 or 13 digits of FreshDirect, 8 to 10 digits of Weee, so one number is of one grocer. | `order_number` |
| `products` | One product identity: display name, size, sold by each or weight, department. | identity |
| `product_aliases` | One normalized name and size pointing at a product. `home_product_id` is the product that the import made for the alias; `product_id` differs from it while the alias is merged into another item (ADR 0023). | identity; `(grocer, name_norm, size_norm)` unique, from the migration `0008_weee_platform.sql`: the same name and size at the other grocer is another alias with a product of its own |
| `grocery_order_lines` | One line of one order, with the quantity cell verbatim, weight, prices, flags, and the alias it matched. | identity; `(order_number, line_no)` unique |
| `order_line_anomalies` | A receipt row no rule classified: its place and the reason, and no cell of the row. | identity |
| `restaurant_orders` | One restaurant order as the receipt states it: the platform, the restaurant, the day, the subtotal of the dishes, the total, and whether the dishes sum to the subtotal (ADR 0024). | identity; `receipt_raw_message_id` unique; `(platform, order_ref)` unique where the number is there |
| `restaurant_order_lines` | One dish of one restaurant order: its place, name, options, count and price. | identity; `(order_id, line_no)` unique |
| `shop_choices` | One shop of a platform whose shops are of many kinds, and whether it sells food (ADR 0026). The name is there while the shop waits for the choice or sells food; for a shop without food only the hash of the name is there. | `(platform, name_sha256)` |
| `home_swaps` | One home swap: what a recipe says, what the household uses at home, and whether it is for a reason of diet (ADR 0029). | identity; `recipe_says` unique |
| `kept_recipes` | One recipe that the person kept for a dish, read from a page that they chose (ADR 0036): the dish, the title, the address of the page, what it makes, the day it was read. A dish has one. | identity; `dish_name` unique |
| `kept_recipe_lines` | The ingredient lines of a kept recipe, in the order of the page: the line, its item, the version of the rule that took the item, and whether a person gave the item. They go when their recipe goes. | `(recipe_id, line_no)` |
| `product_preferences` | Per product: muted, note. | `product_id` |
| `list_additions` | What the user added to the next order by hand: text, reason (`AddReason`), day, and the product when the text names one. | `id` |
| `leave_out_events` | One event of the question "Why?" for a suggested product that a person leaves out of the next order ([ADR 0038](/decisions/0038-the-program-asks-why-a-suggested-product-is-left-out.md)): the product, the kind (`LeaveOutEventKind`), the reason for the kind `reason` (`LeaveOutReason`), the day and the time. No row is deleted: a tick that is put back sets `taken_back_at` on the earlier rows of the product for the next order. The screen "Next order" writes the rows. | `id` |
| `days_away` | The days on which the household is not at home, as the person gave them (ADR 0038): the first day, and the last day, which is empty until the person says that they are back. No command writes a log line with them. The screen "Next order" writes the rows. | `id` |
| `order_lists` | One order list ([ADR 0039](/decisions/0039-the-program-compares-the-order-list-with-the-receipt.md)): the day and the time when the person said "I'm ready to order", and its state (`OrderListState`): it waits, it got its receipt, it was not ordered, or a later list has its place. `set_aside` (`SetAside`) says why a list that waits no longer holds the screen "Next order": the person changes it, or started another order. `still_coming_at` is the time of the answer "Yes, it's still coming" for a list with no receipt. No row is deleted. "I'm ready to order" writes a row. | `id` |
| `order_list_lines` | The lines of an order list, in the order of the screen: the text, the quantity, the product when the program knows it, the list of the screen that the row was in (`ListOrigin`), and how the receipt has the line (`BoughtBy`), which is empty before the comparison and for a line that was not bought. `bought_product_id`, from the migration `0010_close_answers.sql`, is the purchase that the person said the line was bought by ([ADR 0042](/decisions/0042-the-program-asks-if-a-close-product-was-bought-in-place-of-a-line.md)); a line with it is not a line that was not bought. | `(list_id, line_no)` |
| `order_list_answers` | What the person answered for a line that the receipt does not have (`NotBoughtAnswer`), with the time. Each answer is a row, and the latest one of a line counts. The screen "Next order" writes the rows. | `id` |
| `receipt_pairings` | Which order list a grocery order was compared with; no list for an order that was placed without one. `done_at` is the time when the person answered or put away the lines that were not bought. An import or a fetch of the window writes a row for each order that has none. | `order_number`; `list_id` unique |
| `unlisted_purchases` | A product of a compared receipt that was on no line of its order list. Nothing asks about it. | `(order_number, product_id)` |
| `product_pair_answers` | What the person answered to "Did you buy A instead?" (ADR 0042): the grocer, the product that was on the order list, the purchase of the receipt, the answer (`PairAnswer`), the score of the two names in thousandths, where the answer came from (`PairSource`), and the time. Each answer is a row; the latest one of a pair counts, whichever of the two products was on the list. The screen "Next order" writes the rows. | `id` |
| `window_openings` | Each time the window was opened (ADR 0039); the shell says so when the window opens. No log has the times. | `id` |
| `syncs` | Each time an import of a Takeout export or a fetch from Gmail of the window ended (`SyncKind`), with the time. The screen "Next order" counts the days from the latest one. An import or a fetch of the command line writes no row. | `id` |
| `purchases` (view) | Lines joined through alias and product to their order's delivery date. What the recommendation reads. | — |

Each row of `grocery_orders`, `products`, `product_aliases`, `list_additions` and `order_lists` has a column `grocer` (`Grocer`: `freshdirect` or `weee`), from the migration `0007_grocers.sql` ([ADR 0041](/decisions/0041-receipts-of-weee-and-a-next-order-for-each-grocer.md)). A row of before that migration is of `freshdirect`. A next order reads the rows of one grocer: the view `purchases` is read with the grocer of its order, and an event of `leave_out_events` is of the grocer of its product. The days of `days_away` are of the household and of each grocer.

SQLite cannot change a check or a unique rule of a table. The migration `0008_weee_platform.sql` makes `raw_messages` and `product_aliases` again: a new table, each row copied with its identifier, the old table dropped, the new one renamed, and the indexes and the view `purchases` made again. Other tables refer to the two tables, and SQLite refuses to drop such a table while it enforces the references. So the program switches the enforcement off on the connection that runs the migrations, checks each reference after them with `pragma foreign_key_check`, and switches the enforcement on again. It counts the references that point at no row before and after the migrations: when the migrations made one, the run fails. One that was there before does not stop the program. Because the enforcement is off while a migration runs, no migration can count on a delete that follows a reference. The tests of `tests/sqlite.rs` run the migration over rows that refer to the two tables, and show that it fails without the switch.

## How a value is stored

SQLite has no exact decimal, no date and no time type. The adapter converts at the row, with a check in each direction and no rounding (`src/adapters/sqlite/values.rs`).

| Value | In the file |
| --- | --- |
| An amount of money | A whole number of cents, in a column whose name ends in `_cents`. No floating point. No table has a column for the currency: each stored amount is from a receipt in US dollars, and the adapter gives each amount that it reads back the currency `USD`. A second currency needs a column first. |
| A quantity or a weight | A whole number of thousandths, in a column whose name ends in `_thousandths`. |
| A date | The text `2026-03-03`. |
| A time | The text `2026-03-03T11:15:00.000000Z`: UTC, six decimal places of the second, always. The texts sort in the order of the times. The adapter writes the time of now into a new row. |
| A truth value | 0 or 1, with a check constraint. |
| The flags of a line | A JSON list of texts. |
| A hash | A blob. |

## Column notes

* Each table is `STRICT`: SQLite refuses a value of another type. Each connection checks foreign keys.
* `raw_messages.parse_state` with `version`: a transition is a conditional update on both, and succeeds only when exactly one row changes (REAS-STATE-003).
* `grocery_order_lines.qty_first_thousandths` and `qty_second_thousandths`: the two numbers of the receipt's quantity cell, stored verbatim. `billed_qty_thousandths` is the weight when present, else the second number.
* A column of text has no length limit in the schema; the program has one before it writes: 998 bytes for a `Message-ID` key (`domain::ids::MESSAGE_ID_MAX_BYTES`), and the limits of `domain::identity` for a name. A range of an amount or of a quantity is checked by `Money` and `Quantity` at the row, not by the column.
* The key of a shop is the SHA-256 of its name in small letters, made by the adapter: SQLite makes small letters of the letters of ASCII only.
* The journal is a rollback journal that SQLite deletes after each transaction, so the database is one file between two commands, and a copy of it is a backup.
