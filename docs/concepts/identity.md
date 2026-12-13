---
type: Concept
title: Product identity
description: How a printed product name becomes a product, why aliases sit between lines and products, and how a mistake is corrected.
tags: [identity, aliases, normalization]
generated: { by: "process:claude-code", at: "2026-11-13T21:00:00Z" }
updated: 2026-12-13
sources:
  - id: identity
    resource: ../../src/domain/identity.rs
    title: Normalization
  - id: catalog
    resource: ../../src/adapters/sqlite/store.rs
    title: Catalog on SqliteStore
---

# Product identity

A receipt names a product with text and a size in parentheses, and nothing else. The same product can be printed in more than one way over the years. Identity therefore has two layers: an alias, which is one normalized spelling, and a product, which is what you buy.

## Normalization

The printed name is split into a name and a size. The size is the trailing parenthetical, with or without a dash before it: `Lactaid 100% Lactose-Free Whole Milk, Carton - (1/2 gallon)` has the size `1/2 gallon`.

A receipt of Weee prints the size at the end of the name with no sign before it: `Jasmine Rice 15lb`, `Chrysanthemum Tea 6pk 1each`, `Cheesecake 230-240g`. For a name of Weee the size is the longest run of words at the end that holds only numbers and words of a size, and that starts with a number that has a unit; a number without a unit is a part of the name, as the `12` of `Vitamin B 12 60ct` ([ADR 0041](/decisions/0041-receipts-of-weee-and-a-next-order-for-each-grocer.md)). A name with no such end has no size. Weee prints the word "Deal" before the name of a product that is on offer; the word is no part of the name, so `Deal Chicken Karaage, Frozen 350 g` is the product `Chicken Karaage, Frozen` of the size `350 g`. A name that an import read before 2026-12-13 kept the word and has a product of its own: `qm merge --grocer weee` makes the two one item.

The name becomes `name_norm`: Unicode NFKC, lowercase, one space between words, trailing punctuation removed, every dash variant unified, `approx.` removed. The size becomes `size_norm`: units in one spelling (`8 oz`, `0.5 gal`, `12 ct`, `6 pk, 12 fl oz`), `approx.` removed. Both are pure functions of the printed text; the same text always gives the same pair.

## Aliases and products

`product_aliases` is unique on `(grocer, name_norm, size_norm)` and points at a product of that grocer. When a line's pair is unseen, the import creates a product with the printed name and size as its display name, and an alias with source `auto`. The import never blocks on identity.

An order line stores its alias, not its product. The `purchases` view joins through the alias to the product at query time. Merging two products is therefore one update on the alias rows, and it is reversible; order data never changes.

Each alias has a home, `home_product_id`: the product that the import made for it. A merge points the alias at the home of another alias. To take it apart is to point it at its own home again.

If the receipt links each product, the link path is stored on the alias as `product_url_path`. The receipt mails of the maintainer hold no such link (a count of 2026-11-28: no alias of 1,776 has one), so the name is all that says what a product is.

## Correcting a mistake

Two names of one item each got a product: the store renamed the product, or you changed to a product that you use the same way. `qm merge page` writes a web page with each name, its orders and its dates, and with suggestions: names of one size that hold the same words or share most of them. On the page you say which names are one item to you, and you save the choices to a file. The page lists the names of one grocer, FreshDirect unless the command names Weee (`qm merge --grocer weee page`), and no name moves to a product of another grocer. `qm merge apply` applies the file, all of it or nothing ([ADR 0023](/decisions/0023-merge-receipt-names-on-a-page.md)). On the same page you take a name out of an item again.

Two sizes are never one item: a maker that sells less under the same name sells another thing. A merge of two products with different prices mixes their prices; the price to use is the latest price paid.

## What is not done

No guessing. Two products with different normalized names stay two products until you merge them; a suggestion of the page is a proposal and nothing more. A language model could propose merges; it would do so as a client of the tool, with you confirming, and that is outside the MVP.
