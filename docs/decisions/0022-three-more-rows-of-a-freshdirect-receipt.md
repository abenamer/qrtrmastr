---
type: Architecture Decision
title: Three more rows of a FreshDirect receipt
description: Why version 3 of the FreshDirect parser reads a quantity with a unit, a substitution and a free item, why a row with a quantity of zero stays a row that is not read, and the counts on the stored orders.
tags: [decision, parsing, import]
generated: { by: "process:claude-code", at: "2026-11-28T23:30:00Z" }
updated: 2026-11-28
sources:
  - id: parser
    resource: ../../src/adapters/receipts/freshdirect_2026.rs
    title: The FreshDirect parser, version 3
  - id: adr-0021
    resource: 0021-store-the-extracted-items-and-not-the-mail.md
    title: ADR 0021, which says that the store keeps no cell of a row that is not read
---

# ADR 0022: Three more rows of a FreshDirect receipt

## Status

Accepted. The maintainer asked on 2026-11-28 to look at the orders whose lines sum to less than the subtotal, and said that a free item can be stored.

## Context

The purpose of the program is the text of each product and the date of each order. On 2026-11-28 the database held 512 orders. In 478 the lines summed to the subtotal. In 34 the lines summed to less, so items of these orders were not stored.

The store keeps no cell of a row that the parser did not read ([ADR 0021](/decisions/0021-store-the-extracted-items-and-not-the-mail.md)). The option `--show-unread-rows` showed the 117 such rows as shapes, with `a` for a letter and `9` for a digit. The shapes were of five kinds:

| Shape of the row | Rows | What it is |
|---|---|---|
| The quantity cell has a unit, such as `9.9/9.99 aa` | 28 | An item that is sold by weight |
| The quantity cell has one number, and a label of twelve letters with a colon is before the name | 11 | A product that the store sent in place of the one ordered |
| The price cell is `$ AAAA` | 3 | An item that the store gave away |
| The quantity cell is a pair that the parser refuses | 33 | An item that was ordered and did not arrive |
| No quantity cell; text with an amount | 42 | Not an item |

The first two kinds were in each of the 34 orders, and in no other order.

## Decision

* When the quantity cell of a row holds a pair of numbers and then a unit of weight (`lb`, `lbs`, `oz`, `kg`, `g`), the parser shall read the row as an item, with the same rules as a row without the unit.
* When the first cell of a row holds one number and the name cell starts with `Substitution:`, the parser shall read the row as an item. The name of the line is the text after the label. The number before the unit price in the price cell is the amount that was charged for: a weight for a price by the pound, a count for a price by the piece.
* When the final price cell of an item row holds the word `FREE`, with or without a dollar sign, the parser shall read the row as an item with a price of zero.
* If a number of the quantity pair is zero, then the parser shall not read the row as an item. The row stays a row that is not read.
* The version of the parser is 3.

## Consequences

* A substitution is a purchase of the product that arrived. Its name has no label, so it is the same name as on a receipt where the product was ordered.
* A free item is a line like each other line. A recommendation needs a product that was bought more than one time, so one free item gives none.
* An item that did not arrive is not stored: the program does not know that it was ordered. A receipt with such a row keeps the state `partial`.
* The label `Substitution:` was not seen as text: the shape shows twelve letters and a colon. The counts below are the evidence that the label is this word: each row of this shape was read after the change.
* A receipt is parsed again when its mail is read again, so one more import brings the lines of the 34 orders into the store.

## Alternatives

* **Store a row with a quantity of zero as a line.** Refused: nothing arrived, and a date of such a line would say that the product was bought.
* **Keep the label in the name of a substitution.** Refused: the product would get a second name, and the purpose of the name is to match the same product across orders.
* **Read the receipts with a language model.** Refused for this layout: the receipt is a table with fixed cells, a rule reads it the same way each time, and the sum of the lines against the subtotal is a check that either reader needs.

## Runs

* 2026-11-28, version 2, the database of the maintainer: 512 orders, 478 whose lines sum to the subtotal, 34 whose lines sum to less. 117 rows not read.
* 2026-11-28, version 3, one import of the same mail: 512 orders, 512 whose lines sum to the subtotal, none above and none below. 8,057 lines, 6 of them with a price of zero. 75 rows not read: 42 that are not items and 33 with a quantity of zero. No row of the three new kinds is left. 16 receipts changed from `partial` to `parsed` in two imports (15, then one more after the rule read the amount of the price cell of a substitution); 286 stay `partial`.
* The tests of the parser use made-up rows: `a_quantity_with_a_unit_is_a_line`, `a_substitution_is_a_line_of_the_product_that_arrived`, `a_free_item_is_a_line_with_a_price_of_zero`, `a_row_with_a_quantity_of_zero_is_not_read`.
