---
type: Architecture Decision
title: The user merges receipt names on a page
description: Why a merge means "interchangeable to the user", why two sizes are never merged, why the choice is made on a page that a command writes and applied from a file, and how a merge is taken apart.
tags: [decision, identity, cli]
generated: { by: "process:claude-code", at: "2026-11-29T04:00:00Z" }
updated: 2026-11-29
sources:
  - id: rules
    resource: ../../src/domain/merge.rs
    title: The merge rules and the suggestions
  - id: use-case
    resource: ../../src/application/merge.rs
    title: The use case of `qm merge`
  - id: page
    resource: ../../src/adapters/cli/merge.rs
    title: The page writer and the reader of the file of choices
  - id: migration
    resource: ../../migrations/0007_alias_home_product.sql
    title: The home of an alias
---

# ADR 0023: The user merges receipt names on a page

## Status

Accepted. The maintainer decided each point on 2026-11-28, on a trial page with the products of the database.

## Context

Each name and size that a receipt prints is an alias, and the import makes one product for each new alias ([Product identity](/concepts/identity.md)). The purpose of the program is to say what to order next. For that, the dates of one item must be together: the store renames a product, and the user changes from one product to another that they use the same way.

Counts of 2026-11-28 on the database of the maintainer: 1,776 products, 839 of them on two or more orders. No receipt mail has a link to a product, so nothing but the name says that two aliases are one product. Among the names of one size, 5 groups hold the same words in another order, and 88 groups hold names that share most of their words. A group of the second kind can hold two products: whole milk and fat-free milk have alike names.

The plan of 2026-11-13 was three commands, `qm alias suggest`, `merge` and `split`. The maintainer said that a choice of this kind is hard on a command line and asked for a page that shows the names beside each other.

The maintainer also saw in the data that a maker sells less under the same name: of 89 products where one size took the place of another, 30 became smaller and 15 larger.

## Decision

* A merge says that the names are interchangeable to the user. It does not say that the names are one product of the maker. There is one kind of merge and no second level of groups.
* The system shall not merge two aliases whose normalized sizes differ, or of which one is sold by the piece and one by weight. If a file of choices holds such an item, then the system shall refuse the file and change nothing.
* The system shall make no merge by itself. A suggestion is a group of aliases of one size whose names hold the same words, or names of three or more words that share three of each four words of the two together.
* When the user runs `qm merge page`, the system shall print one HTML document with each alias, its orders and dates, the items of today and the suggestions. The page loads nothing from the network and changes nothing.
* When the user saves the choices on the page, the page shall write a file with each item of two or more aliases and each alias that is taken out of an item.
* When the user runs `qm merge apply` with that file, the system shall point each alias of an item at one product, and each alias that is taken out at its home, in one transaction.
* If the file names an alias that is not in the store, names an alias two times, holds an item of fewer than two aliases, or would leave an alias at a product whose own alias went elsewhere, then the system shall refuse the file and change nothing.
* Each alias has a home: the product that the import made for it, in the new column `product_aliases.home_product_id`. To take an alias apart is to point it at its home.

## Consequences

* An order line stores its alias, so no order line changes. The view `purchases` reads a line through its alias to a product, so `qm due` counts the merged names as one product without a change.
* The name that `qm due` shows for a product is the name on the receipt of the latest delivery date. A merged item therefore shows the name that was bought last, which is the name to order. The page marks that name.
* A merge of two products with different prices mixes their prices in one item. The maintainer accepts this: the order comes first, and a price analysis is a second effect. The price to use is the latest price paid.
* A product whose alias was merged into another item stays in `products` and has no purchase. A preference of `product_preferences` for it, such as a mute, and an addition of `list_additions` that names it have no effect on the merged item while its alias is elsewhere, and count again when the alias is taken apart.
* The file of choices comes from a browser, so the program reads it as outside data: at most 4 megabytes, a closed schema, and each number becomes an identifier before it is used. An error names a number or a place in the file and no text of it.
* The page holds the names of the receipts with their order counts and dates, and no order number, no price and no text of a mail. The file that the user writes it to is a file of the user, like the page of `qm due --html`.
* No fuzz target reads the file of choices: the user's own browser writes it, as the user writes `config.toml`, and no other party supplies it (REAS-TEST-003 is for bytes of another party).
* The names of the receipts go into the page as JSON inside a script element. No `<`, `>` or `&` of a name stays as it is there, and the script of the page writes each name as text.
* The page keeps choices that are not saved in the storage of the browser, for the state of the store that it was written from. A page that is written again after an apply starts from the new state. Another file that the browser opens from the disk can write to that storage in some browsers, so the page checks what it reads back: a number that is no name of the page is dropped, and so is a group of two sizes. The page shows each item before the user saves, and `qm merge apply` applies the rules again.
* The plan is computed from one read of the store and written in one transaction. Two runs of `qm merge apply` at the same moment are not guarded against each other: one user runs the command.

## Alternatives

* **Three commands on the command line.** Refused by the maintainer: the choice needs the names, the counts and the dates beside each other.
* **A web server in `qm`.** Refused: a server is a new part with a port and a new dependency, for work that is done a few times. A file that the user opens needs neither, as with `qm due --html` ([ADR 0012](/decisions/0012-the-next-order-as-a-page-that-is-a-file.md)).
* **Two levels: one product, and a group of products for one need.** Proposed in the session and not taken: the maintainer wants one action.
* **Merge the sizes of one name.** Refused by the maintainer: two sizes are two items.
* **Merge names by a rule, without the user.** Refused: a wrong merge makes the date of the last purchase wrong, and no rule tells whole milk from fat-free milk.

## Runs

* 2026-11-29, the tests of the rules on made-up names (`src/domain/merge.rs`, 9 tests), of the page and the file (`src/adapters/cli/merge.rs`, 5 tests), and against PostgreSQL (`tests/database.rs`: a merge, a refused merge of two sizes, a name taken apart, and a failed second write that leaves the first undone).
* 2026-11-29, the two commands on the development database with made-up receipts: the page was written with 6 names; a file with two sizes was refused; a file that is no JSON was refused. The buttons of the page were not exercised by a program: the maintainer tried the trial page by hand.
