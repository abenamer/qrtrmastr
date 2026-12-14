---
type: Technical Reference
title: Project terminology
description: Project-specific technical terms used in this bundle and in the code.
tags: [terminology, ste]
generated: { by: "process:claude-code", at: "2026-11-13T18:00:00Z" }
updated: 2026-12-14
sources:
  - id: reas-terms
    resource: https://github.com/abenamer/reas/blob/main/standard/terminology.md
    title: REAS terminology
---

# Project terminology

These are project-specific technical terms. They are not a reproduction of the ASD-STE100 dictionary. The [REAS terminology](https://github.com/abenamer/reas/blob/main/standard/terminology.md) defines the general Rust and architecture terms (port, adapter, newtype, typestate).

| Term | Meaning |
| --- | --- |
| Addition | An item the user put on the next order by hand with `qm add`, stored with its reason: `out-of-stock` (none is left at home), `running-low` (almost used up), `recipe`, `new-food` or `repeat-favorite`. Open until an order is delivered after the day it was added. |
| Alias | One normalized name and size text as a receipt prints a product, pointing at one product. Stored in `product_aliases`; a line stores its alias, so a merge of two products is one update on the alias. |
| Anomaly | A row of a receipt's item table that no parser rule classified, kept with its raw cells in `order_line_anomalies`; also a check of the receipt's amounts that did not hold, kept there with no cells. The order is still stored. Nothing is dropped. |
| Billed quantity | The quantity the receipt charged for: the weight when the receipt gives the line one, else the second number of the quantity cell. Stored as `billed_qty`. |
| Close products | Two products of one grocer whose names have the same kind word. When a line of an order list is not on its receipt and a close product is among the purchases on no line, the program asks if it was bought in its place ([ADR 0042](/decisions/0042-the-program-asks-if-a-close-product-was-bought-in-place-of-a-line.md)). The rule is `domain::close`. |
| Composition root | `src/main.rs`. The one place that creates the concrete adapters and wires them to the use cases. |
| Consequential component | A part of the program in which one defect can expose sensitive data, misuse a credential that can change or spend, lose money, or cause physical, legal or safety harm, through a failure path that the maintainer can name (REAS-FOUND-004). The maintainer records which parts are consequential; [ADR 0020](/decisions/0020-reas-1-9-0-draft-and-what-it-changes-in-the-open-gaps.md) holds a proposal. |
| Days away | Stored in `days_away`; the screen "Next order" asks for them; of [ADR 0038](/decisions/0038-the-program-asks-why-a-suggested-product-is-left-out.md): the first and the last day on which the household is not at home, as the person gave them. No day of them counts for an expected lifetime. |
| DKIM pass | The mail's `Authentication-Results` header says the sender's signature verified. Stored as `dkim_pass`. An order from a receipt without it is tagged `non-verified`. |
| Dish | One line of a restaurant order: a count, a name, its options and the price of the line. Stored in `restaurant_order_lines` ([ADR 0024](/decisions/0024-the-dishes-of-a-seamless-receipt.md)). |
| Essential | A product in at least a quarter of the latest 20 orders. The other products of the habit rule are extras. |
| Expected lifetime | Not built yet; of [ADR 0038](/decisions/0038-the-program-asks-why-a-suggested-product-is-left-out.md): the days that one purchase of a product usually lasts in the household, an estimate from its purchases and from the leave-out reasons. It is not the usual gap, which reads the purchase dates only. |
| Failure path | One sentence for a consequential component: the defect, what it travels through, and the party that it reaches. |
| Fuzz target | A small program in `fuzz/fuzz_targets/` that calls one reader of outside bytes with bytes that a fuzzer makes, and that fails on a stop and on a property that does not hold. [ADR 0017](/decisions/0017-fuzz-targets-with-cargo-fuzz-and-a-budget-for-each-stage.md). |
| Gap rule | `qm due --gap`: an item is overdue when more days than its usual gap have passed since its last purchase, and due soon when the next order would pass the gap. |
| Grocer | `Grocer`, stored in the column `grocer`; of [ADR 0041](/decisions/0041-receipts-of-weee-and-a-next-order-for-each-grocer.md): a shop whose receipts give grocery orders: FreshDirect, and Weee. Each grocery order, product and order list belongs to one grocer. A restaurant platform is no grocer. |
| Habit rule | The default rule of `qm due`: products ranked by how many of the latest 20 orders hold them, then of the latest 50. |
| Home (of an alias) | The product that the import made for an alias, in `product_aliases.home_product_id`. An alias that is not merged points at its home. |
| Basket | The list of what to buy to cook a dish at home: the things of its recipe after the home swaps, each with the product of that kind that the household bought last, and the things of the pantry apart. It has no amounts ([ADR 0030](/decisions/0030-the-basket-of-a-dish.md)). |
| Home swap | What the household uses at home in place of an ingredient of a recipe, said in plain words: `rice` to `brown rice`. It applies to each recipe and changes none. Stored in `home_swaps` ([ADR 0029](/decisions/0029-home-swaps-in-plain-words.md)). |
| Kind (message) | Which of a platform's mails a message is: `placed`, `updated`, `receipt`, or `unknown`. Classified from the subject; `unknown` is stored, never skipped. |
| Kind word | The last word of a name of a product before its first comma, parenthesis, ` with ` or ` in `, without a form word at its end, and in one form for a singular and a plural: `sausage` for `Pork Sausage, Sage & Thyme`. Two products with the same kind word are close products. |
| Leave-out reason | `LeaveOutReason`, stored in `leave_out_events`; of [ADR 0038](/decisions/0038-the-program-asks-why-a-suggested-product-is-left-out.md): what the person answers when they take the tick off an essential or an extra of the next order. One of nine, such as "We still have it". It is not the reason of an addition. |
| Local fixture | Until 2026-11-27: a real receipt, redacted and written to `tests/fixtures/local/`, which git ignores. No command writes one now. |
| Merge | To say that two or more aliases are one item to the user: each then points at one product. Done on the page of `qm merge page` and applied by `qm merge apply`. Two sizes are never merged ([ADR 0023](/decisions/0023-merge-receipt-names-on-a-page.md)). |
| Message key | What a raw message is stored under and deduplicated on: the `Message-ID` header, or the SHA-256 of the raw bytes when the header is missing, is empty or carries a configured name, mail address, address line or phone number. A key has a kind, `message_id` or `sha256`, and a text; the store keeps them in two columns, and the text is unique whatever its kind. Written with its kind, a key is `message_id:<text>` or `sha256:<text>`. `domain::ids::MessageKey`. |
| No longer suggested | Not built yet; of [ADR 0038](/decisions/0038-the-program-asks-why-a-suggested-product-is-left-out.md) and the proposal [ADR 0045](/decisions/0045-the-program-says-when-a-product-leaves-the-lists-and-asks-after-three-answers-not-this-time.md). The list of the screen "Next order" with each product that a reason took out of the essentials, the extras and the reminders, with its reason, the day and "Suggest again". |
| Order list | Stored in `order_lists`; of [ADR 0039](/decisions/0039-the-program-compares-the-order-list-with-the-receipt.md): the ticked rows of the screen "Next order" that a person stored with "I'm ready to order", with the day. It waits for its receipt, and then it is compared with it. It is not a grocery order, which a receipt gives. |
| Order number | FreshDirect's identifier of an order: 11 digits until August 2026, 13 after. Text, never a number. The primary key of `grocery_orders`. |
| Order cadence | The median gap, in days, between all distinct delivery dates: how often you order at all. The horizon of "due soon". |
| Parse state | The lifecycle of a raw message: `fetched`, then one of `parsed`, `partial`, `failed`, `unsupported` after an attempt. `domain::states::ParseState`, with a transition function per legal change. |
| Platform | Where a message came from: `freshdirect`, or a restaurant platform (`seamless`, `grubhub`, `toast`, `square`, `clover`, `doordash`). Found from the exact sender address. Another source adds a value, not a table. |
| Purchase | One line of one order, read through its alias to a product: product, delivery date, billed quantity and price. The `purchases` view. |
| Raw message | The record of one imported mail: its key, platform, kind, date and parse state, and no text of the mail. Stored in `raw_messages`. A row of before 2026-11-24 also holds the redacted subject and bodies. |
| Recipe | The ingredients of one published recipe for a dish that is ordered often, with the amounts of its page and the address of the page. A person keeps it from a page that they choose; the program comes with none ([ADR 0028](/decisions/0028-recipes-for-the-dishes-that-are-ordered-most.md), [ADR 0036](/decisions/0036-a-recipe-from-a-page-that-the-person-chooses.md), [ADR 0037](/decisions/0037-the-program-comes-with-no-recipe.md)). |
| Reconciled | The receipt of an order agrees with itself within one cent in three checks: the line prices sum to the subtotal; the subtotal, tax, bottle deposit, delivery fee, service fee and tip sum to the total; each line with a unit price is that price times its billed quantity, except a line with an options price or the special-price flag, which is not checked. Stored as `reconciled` on the order. |
| Redaction term | Until 2026-11-24: a text that the redactor removed before storage. The program has no redactor now ([ADR 0021](/decisions/0021-store-the-extracted-items-and-not-the-mail.md)). The local privacy canary still reads your terms from `canary-terms.txt`. |
| Reminder | A product in at least 3 orders of the history and in none of the latest 20, shown under "remember this?". Picked by a shuffle with a seed. |
| Restaurant order | What a parser read from the receipt of a restaurant platform: the restaurant, the day and the dishes. Stored in `restaurant_orders`. |
| Backup | A copy of the database file `qm.sqlite`, made while no command runs. To restore is to put the copy in the place of the file ([ADR 0032](/decisions/0032-the-store-is-one-sqlite-file.md)). |
| Seed | A committed input of a fuzz target, in `fuzz/seeds/`, written by `scripts/fuzz_seeds.py` from the synthetic fixtures. A fuzz run starts from the seeds. |
| Shop choice | What the user said about a shop of Square: it sells food, it sells none, or no answer yet. Stored in `shop_choices`; asked by `qm shops` ([ADR 0026](/decisions/0026-the-user-says-which-shops-of-square-sell-food.md)). |
| Simple rule | `qm due --simple`: products present in at least half of all orders and absent from the most recent one. No dates. |
| Stock | A last purchase of at least 3 usual amounts. The product is left out of the lists until the stock is expected to run out. |
| Sync | Its end is stored in `syncs`; of [ADR 0039](/decisions/0039-the-program-compares-the-order-list-with-the-receipt.md): an import of a Takeout export or a fetch from Gmail that ended. After it the program has the receipts up to that time. |
| Synthetic fixture | A receipt built from the real layout with invented products, prices that reconcile, and fake personal data chosen to trip the privacy canary. Committed under `tests/fixtures/synthetic/`. |
| Takeout export | What Google Takeout delivers for Gmail: one or more `.zip` archives, each with the mail in mbox form under `Takeout/Mail/`. The MVP's mail source, read in place. It carries personal data and lives outside the repository. |
| Typical quantity | The median billed quantity of a product over its purchases; what `qm due` suggests. |
| Unsafe baseline | `unsafe-baseline.tsv`: the count of unsafe items for each package that the counter names, written by `scripts/check.sh unsafe write`. The `unsafe` group fails when a count is not the one of the file. |
| Usual gap | The median gap, in days, between a product's distinct purchase dates. |

## Retired terms

A retired term is a word that this bundle used for a concept and does not use now. Use the replacement. The checker fails when a document uses a retired term in its text outside code; this table, the log, the changelog and the language review can name one. Write a retired term in the table as plain text.

| Retired term | Replacement | Reason |
| --- | --- | --- |
| staple | essential, or extra | [ADR 0011](/decisions/0011-essentials-extras-reminders-and-additions-with-a-reason.md) gave the products of the habit rule two names. The older word did not say which of the two it meant. |
| unverified | non-verified | The tag of an order from a receipt without a DKIM pass is `non-verified` ([ADR 0008](/decisions/0008-receipts-without-a-dkim-pass-are-parsed-and-tagged.md)). One word for the tag in the text and in the database. |

