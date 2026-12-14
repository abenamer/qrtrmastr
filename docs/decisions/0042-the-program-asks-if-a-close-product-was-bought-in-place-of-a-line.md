---
type: Architecture Decision
title: The program asks if a close product was bought in place of a line
description: When an order list has a line that its receipt does not have, and the receipt has a purchase on no line whose name has the same kind word, the screen asks "Did you buy … instead?"; the answer of a pair of products is stored and is not asked again; a third reason, "I bought something else", lets the person name the purchase; after a "yes" the next order suggests both products. The rule without a language model, its trial, the open questions and the five steps.
tags: [decision, recommendation, desktop, app]
generated: { by: "process:claude-code", at: "2026-12-14T18:30:00Z" }
updated: 2026-12-14
sources:
  - id: rule
    resource: ../../src/domain/close.rs
    title: The rule of the close products
  - id: comparison
    resource: ../../src/domain/order_list.rs
    title: The comparison of an order list with its receipt
  - id: kind
    resource: ../../src/domain/basket.rs
    title: The kind words of a name, and the match of a thing and a product
  - id: screen
    resource: ../../app/ui/app.js
    title: The screens of the window, with the lines that were not bought
  - id: order-lists
    resource: ../../migrations-sqlite/0004_order_lists.sql
    title: The tables of the order lists, their lines, their answers and the purchases on no line
  - id: adr-0039
    resource: 0039-the-program-compares-the-order-list-with-the-receipt.md
    title: ADR 0039, the program compares the order list with the receipt
  - id: adr-0038
    resource: 0038-the-program-asks-why-a-suggested-product-is-left-out.md
    title: ADR 0038, the program asks why a suggested product is left out
  - id: adr-0030
    resource: 0030-the-basket-of-a-dish.md
    title: ADR 0030, the basket of a dish, with the loose match of a thing and a product
  - id: adr-0023
    resource: 0023-merge-receipt-names-on-a-page.md
    title: ADR 0023, merge receipt names on a page
---

# ADR 0042: The program asks if a close product was bought in place of a line

## Status

Accepted by the maintainer on 2026-12-14, with the word "approved". Step 2 of 5 is done: the rule is a function of the domain, and no screen and no command uses it yet.

The maintainer decided the points of the Decision in a conversation with a session on 2026-12-14; his words are with each point. He answered the mock-up of step 1 on the same day: "the mockup looks right". Before he accepted the record he asked if the rule is word matching with no vectors and no model, and the session said what the rule does in three steps: the kind word of each name, a question only for two names with the same kind word, and the score of the shared words to choose among more than one. He said: "that's fine -- approved". The record changes R22 and R24 of [ADR 0039](/decisions/0039-the-program-compares-the-order-list-with-the-receipt.md) and one point of what that record leaves out; the section "What changes in ADR 0039" names them.

## Context

On 2026-12-14 the maintainer said of his first order with an order list: "freshdirect full order/receipt cycle works!". He copied his database file for a session, which read the order list and its receipt in it:

* The receipt got the right order list. Six order lists of trials were set aside before, and none of them got it.
* The order list had eight lines. Four were bought as the same product. Two were bought in another size (R20 of ADR 0039): one differed in the pack, one in the weight of a piece.
* Two lines were not on the receipt, and the receipt had two purchases on no line. They were the same two things: for each line he bought a product of the same maker and the same kind, with one or two other words in its name. The screen asked the two reasons for each line, and he gave one each. One of the answers was "I forgot", for a thing that he bought two times in its other form.

The maintainer: "bought something close should be another reason but i think what needs to happen is that the app should suggest the mapping", with a question of the form "Did you buy A instead of B?".

What the program does today:

* A line is bought by its product, by a product with the same name and another size, or, for a line that the person typed, by its words (R19 to R21 of ADR 0039). No rule finds a product with another name.
* The store has how a line was bought, and not by which purchase. It has the purchases of a receipt that were on no line (R22 of ADR 0039), and nothing reads them.
* `domain::basket` has the kind words of a name: the words before the first comma, bracket, ` with ` or ` in `, without a form word at the end. The basket of a dish uses them ([ADR 0030](/decisions/0030-the-basket-of-a-dish.md)).

He asked: "are there non-LLM ways to resolve the issue of semantic similarity between the orderes?" The session named the ways: the departments of the shop, shared words, shared words with more weight for a rare word, the kind word, the size and the price, the letters of the names, his own answers, and a table of word vectors. He took the proposal of the session ("let's go with your recommendation") and then made it wider: "couldn't we set it to very low scores and have the user 'train' the app into what's the same and what isnt?"

## Decision

A line that was not bought is a line of an order list that its receipt does not have by R19 to R21 of ADR 0039. A purchase on no line is a product of that receipt that no line was bought by. The kind word of a name is the last of its kind words, with the ending of a plural taken off: `sausage` for `Pork Sausage, Sage & Thyme`. Two products are close when their names have the same kind word.

**The question**

* **R1.** When a comparison finds a line that was not bought, and its product is close to a purchase on no line of the same receipt, the system shall show the question "Did you buy A instead?" on that line, where A is the name of the purchase with its size, and the two answers "Yes" and "No". The system shall show the question in place of the reasons of that line.
* **R2.** When more than one purchase on no line is close to the product of a line, the system shall ask about the one with the highest score. The score of two names is the weight of the words that both have, divided by the weight of the words that one or both have; a word that few names of the stored products of the grocer have weighs more than a word that many have.
* **R3.** The system shall ask about a purchase for one line only. When a purchase is the best one for two lines, the line with the higher score gets it, and the other line gets its next one.
* **R4.** The system shall ask at each score above zero. The system shall use no model of a language and no table of word vectors, and shall send no name to a service.
* **R5.** When the answer is "Yes", the system shall store that the line was bought by that purchase, shall no longer count that product as a purchase on no line, and shall ask no reason for the line.
* **R6.** When the answer is "No", the system shall ask about the next close purchase of that receipt that has no answer for this line, and shall show the reasons of the line when there is none.

**What the person teaches**

* **R7.** The system shall store each answer of R5 and R6 for the pair of the two products, with the score of the pair and the time.
* **R8.** When a later comparison finds a line that was not bought and a purchase on no line whose pair has the answer "Yes", the system shall count the line as bought by that purchase and shall ask nothing.
* **R9.** The system shall not ask about a pair that has the answer "No".
* **R10.** The system shall offer the control "change" on a line with an answer of R5 or R8. When the person uses it, the system shall ask the question of that line again, and the new answer is the answer of the pair.
* **R11.** The system shall delete no answer of a pair: an answer that is changed stays in the store, and the latest one counts.

**The third reason**

* **R12.** The system shall offer three reasons for a line that was not bought and has no question: "I forgot", "The shop didn't have it" and "I bought something else".
* **R13.** When the person uses "I bought something else", the system shall list the purchases on no line of that receipt, and "None of these". When the person names a purchase, the system shall do for the line and the pair what R5 and R7 say for a "Yes".

**The next order**

* **R14.** While the habit rule suggests one product of a pair with the answer "Yes", the system shall show the other product of the pair in the same list, below it, with a tick. The maintainer: "next order should suggest both -- user can knock one of them out with an untick".
* **R15.** When the person takes the tick off one product of such a pair and the other one has its tick, the system shall not ask the question "Why?" of [ADR 0038](/decisions/0038-the-program-asks-why-a-suggested-product-is-left-out.md).
* **R16.** The system shall keep the two products of a pair as two products: each has its own purchases, its own price and its own count. A "Yes" merges nothing.

**The grocers and the command line**

* **R17.** The system shall ask for the order lists of each grocer by the same rule, with the names and the answers of that grocer only.
* **R18.** The system shall offer nothing of this record in the command line.

## What changes in ADR 0039

* **R22** said that the system asks nothing about a purchase on no line and shows nothing of it. Such a purchase can now be in a question of R1 and in the list of R13. The system still stores each of them.
* **R24** said that a line that was not bought has two answers and no other. It has three (R12), and a question before them when a purchase is close (R1).
* **What that record leaves out** names "a question about a purchase that was on no line". This record asks one, and only for a line that was not bought.
* Its open question on the match of R19 to R21 has the run of 2026-12-13 as its first answer; the text there says what the run showed.

## What the record leaves out

* **A model of a language, and a table of word vectors.** He asked for ways without them. A table of vectors would find two names with no shared word; R13 is the way for those, by hand.
* **The departments of the shop as a condition.** The shop gave one kind of thing more than one department name over the years, so two close products can have two departments.
* **A lowest score.** He chose to ask at each score and to let the answers say what is the same. The answers and their scores are stored (R7), so a later record can set a lowest score from them.
* **A rule that learns from the answers of other pairs.** An answer is for its pair. Nothing is asked less for a kind of thing after some "No" for it.
* **Pairs that come with the program.** The maintainer, on 2026-12-14, after the rule was written down: "couldn't we ship the app with preset matches -- run the LLM on my data and then eventually users can contribute their receipts and we can add that to the list of preset matches". Not in this record, and not refused: a list of pairs in the installer, made one time outside the program, would let the program ask about two names with no shared word and not ask about two kinds with one kind word. It needs decisions of its own: that the names of the products of a household go into a file of a repository that can become public, what a pair of the list does against an answer of the person, and how another person gives pairs with no receipt and no mail leaving their computer. The answers of R7 have the form that such a list needs. Of the first of these decisions he said later on the same day: "honestly it's not a big deal if people know i buy milk a lot". That is his answer for the names of his own purchases; the list is still not in this record, and the rule that no real receipt enters the repository is as it was.
* **A merge after a "Yes".** One merge action is for the items that he can use one for the other ([ADR 0023](/decisions/0023-merge-receipt-names-on-a-page.md)); a "Yes" says that he bought one in place of the other one time.
* **A question for a line that the person typed.** Such a line has no product, so it has no pair; R21 of ADR 0039 is its rule, and R13 lets the person name its purchase.
* **A question for a purchase with no line that was not bought.** It stays a purchase on no line.

## What could go wrong

1. The question names a thing of another kind: two juices of two fruits have one kind word. The person says "No", and R9 does not ask for that pair again. The trial counts how often the program asks.
2. The kind word is wrong for a name, when the name ends in a word that is no kind: a pack, a count, a flavour that the list of form words does not have. Two close products then get no question. R13 is the way out, and the step of the rule looks at the names of the trial for such words.
3. A "Yes" was a mistake. R10 asks again, and R11 keeps the first answer.
4. A "Yes" of one time counts for each later receipt (R8), also on a day on which the person forgot the line and bought the other product for another reason. The line then reads as bought. "change" is on the line.
5. The next order has two rows where the household buys one. R14 shows both with a tick, so a person who copies the list with no look at it orders both. The maintainer chose this; R15 makes the tick that is taken off cost nothing.
6. A person with many receipts and no answers gets many questions on the first comparisons. Each question is for one line that was not bought, in the place where the two reasons are today, so the screen gets no more rows.
7. A name on a receipt can hold a character that a page obeys. The question puts the name into the page as text, as each row does today.

## How each requirement is tested

The seam of a test in the table is a method of `App` with a database in a temporary file and the receipts of `tests/fixtures/synthetic/`, unless the row names another one.

| Requirement | Seam | The observation that passes or fails |
| --- | --- | --- |
| R1, R6, R12 | `App` | For a list with one line that was not bought and one close purchase on no line, the view has the question with the name and the size, and no reasons. After "No" it has the three reasons. A line with no close purchase has the three reasons at once. |
| R2, R3, R4 | The domain function of the rule | Of two close purchases the one with more shared rare words is asked. One purchase is asked for one of two lines. Two names with no shared kind word give no question; two with the kind word and no other shared word give one. |
| R5, R13 | `App` | After "Yes", and after a purchase that was named, the store has the line with its purchase, the product is no purchase on no line, and the view asks no reason. |
| R7, R11 | The store | After "No" and then "Yes" for one pair, the store has two rows with their scores and times, and the answer of the pair is "Yes". |
| R8, R9 | `App` | A second receipt with the same pair gives a line that is bought and no question after a "Yes", and the reasons and no question after a "No". |
| R10 | `App` | After "change" the view has the question again. |
| R14, R15, R16 | The Due use case, and `App` | With a pair that has "Yes" and one product that the habit rule suggests, the list has both, the second below the first. A tick that is taken off one of them gets no question; taken off both, the second gets it. The counts and the prices of the two are their own. |
| R17 | `App` | An answer for a pair of one grocer changes nothing in the view of the other. |
| R18 | `tests/cli.rs` | The list of the commands is the one of before this record. |

## Runs

The rule of R1 to R4 is a rule about suggestions. The first row is a trial with a script outside the repository, and not with the function of the program: step 2 writes the function and fills the next row with it.

The trial of 2026-12-14 read the copy of the store of the maintainer. He has one order list with a receipt, so the script made a list for each of the last 200 orders of the first grocer: a product is on the list when 2 or more of the 4 orders before have it, and a purchase is on no line when none of those 4 orders has it. This is not the habit rule, and the numbers are a first measure only.

| Day | Rule | Orders | Lines that were not bought | Questions | Orders with a question |
| --- | --- | --- | --- | --- | --- |
| 2026-12-14, script | the same kind word, each score above zero | 200 | 1,172 | 107 | 82 |
| 2026-12-14, script | the same kind word, a score of 0.2 or more | 200 | 1,172 | 53 | 44 |
| 2026-12-14, script | the same kind word, a score of 0.4 or more | 200 | 1,172 | 34 | 30 |
| 2026-12-14, `domain::close::questions` | the same kind word, each score; the list is the essentials of the habit rule that are not in stock | 200 | 1,720 | 155 | 105 |
| 2026-12-14, `domain::close::questions` | the same kind word, each score; the list is each product of the habit rule | 200 | 27,693 | 495 | 175 |

What a session read in a sample of 60 of the 107 pairs, by its own judgment and not by an answer of the maintainer: from a score of 0.3 up the pairs were one thing of another maker, another form or another size; between 0.15 and 0.3 most were, and some were not; below 0.15 many were things of two kinds with one kind word. The two pairs of his order of 2026-12-13 are found: the one with the lower score has 0.36. A pair of one name in two sizes has the score 1; R20 of ADR 0039 takes those before this rule.

The two rows of `domain::close::questions` are the run of step 2: the test `the_close_rule_over_a_local_store` of `tests/sqlite_store.rs`, which is not run with the other tests, read a copy of the same file through the store adapter. The list of an order is what the habit rule of the program gives on the day of the delivery from the orders before it, and a product of the same name in another size counts as bought. The first of the two rows is the nearer one to a real order list: the essentials are the rows that the screen ticks. It is still more than a person ticks, so the count of the lines that were not bought is high. Of its 155 questions, 19 have a score below 0.1, 54 from 0.1, 32 from 0.2, 18 from 0.3 to 0.5, and 32 of 0.5 or more. The score of the function is not the score of the script: the function counts with whole numbers, because the program has no arithmetic with floating point, so the two sets of scores are not to be compared.

## Consequences

* For the person: a line that was not bought can have one question with two answers where it has two reasons today, and one more reason. An answer is given one time for a pair.
* For the store: the answers of the pairs, and by which purchase a line was bought, are new data. They come from the person and from receipts that are read already. The step of the store says which tables and columns; a migration only adds.
* For the lists: the habit rule is as before. R14 adds a row to a list, and takes none away.
* For a later analysis: each answer has its score, so the answers say where a lowest score would be.
* For the documents: [the recommendation concept](/concepts/recommendation.md), the schema reference and the terminology change with the step that builds each part.

## The steps

One step is one pull request. A step that changes a screen gives an installer, and the maintainer tries it before the step is merged.

1. **The mock-up and the maintainer's answer to it.** Done on 2026-12-14: https://claude.ai/artifact/5TL4gUNntMHCfsKsPYrswc, in `.scratch/mockup/bought-instead-mockup.html`. It has the question with "Yes" and "No", the three reasons, the list of "I bought something else", and "change". He answered the two questions that the page left open, in R4 and R14. He then asked what happens when the suggestion is wrong: "That should force the app to make another attempt". That is R6, which the first page did not show; the second version asks about the next close purchase after a "No", and he said of it: "the mockup looks right". The page does not show the two rows of R14: step 5 has a mock-up of its own before it is built.
2. **The rule and its run.** Done on 2026-12-14. R2, R3, R4, and the parts of R1, R6 and R9 that choose the purchase. `domain::close` has the kind word of a name, the weights of the words of the names of a grocer, the score of two names, and `questions`: for the lines of one receipt that were not bought, the purchase on no line that each line is asked about, without the pairs that have a "No". The weight of a word is a whole number: 1 for a word that more than a half of the names have, 2 for a word of a half of them, and one more each time the share is half as large again. The score is the weight of the shared words times 1,000 by the weight of all the words, in whole thousandths. A word and its plural are one word, also a plural in `es` after an `o`. No screen and nothing in the store: no use case calls the function yet, and the answers of a pair come with step 3. The Runs table has the run.
3. **The store.** Done on 2026-12-14. R7, R11, and the store part of R5 and R10. A line with a purchase was at first no longer one of the lines of the comparison; step 4 changed that, so that "change" has a place. The migration `0010_close_answers.sql` adds the table `product_pair_answers` and the column `order_list_lines.bought_product_id`; it makes no table again, and `bought_by` keeps its three values: a line that the person matched has the column and no `bought_by`. `Comparisons::answer_pair` stores one answer in one transaction, the row of the pair and, for a "Yes", the purchase of the line; a "No" takes that purchase off the line. It refuses a line that the program matched, a line with no product, a line that was put away, a product that is not a purchase on no line of the receipt, and a purchase that another line of the list was bought by (R3). `Comparisons::pair_answers` gives the latest answer of each pair of a grocer, with no direction. A line with a purchase is no longer one of the lines that were not bought. No screen and no use case calls the two yet. Tests at the seam, with SQLite: `a_yes_is_stored_for_the_pair_and_the_line_and_a_no_after_it_is_the_answer_of_the_pair` and `an_answer_about_a_pair_is_refused_for_each_line_and_purchase_that_takes_none`, which also fails the second write and finds the first one not stored; `the_lists_of_an_order_list_are_the_values_of_the_domain` inserts each value of the three lists and is refused for a value of none. Not in this step: the value "review" of the source, for a tool that is not decided; a store for "I bought something else" with "None of these"; and R8, which writes the purchase of a line at the comparison.
4. **The question on the screen.** Done on 2026-12-14, and merged on that day (pull request 117) after the maintainer tried it on a copy of his database with his one compared order shown again: "hey it works". R1, R5, R6, R8, R9, R10, R12, R13, R17, R18. A line that the receipt does not have, with a product, with no reason and no purchase, gets the question of `domain::close::questions` over the purchases on no line that no line was bought by; `App::answer_bought_instead` takes "yes" or "no", and `App::pick_bought_instead` takes a purchase of the list of "I bought something else". The view of a line has its question, the purchase that it was bought by, and whether it takes a purchase; the view of a compared list has the purchases of R13. A line with a purchase stays with the lines of its list until "Done with this order", as "Bought as A" with "change", and the modal "See the list" marks it no more. "None of these" stores nothing and shows the reasons again. `PairReceipts` gives a line the purchase of a pair with a "Yes" at the comparison (R8): `NewPairing` has the lines and their purchases, and `Comparisons::unlisted_of` reads the purchases on no line of a list. The command line has nothing of it (R18), and each read takes the grocer of the open tab (R17). Tests: `a_close_purchase_is_asked_about_and_the_answers_are_of_the_pair` in `tests/app.rs`, and `a_later_receipt_counts_a_line_as_bought_by_the_purchase_of_a_pair_with_a_yes` in `tests/sqlite_store.rs`. The session ran the page in Chromium without a window, with made-up lines: the question, the list of R13, "None of these", "change" and the commands that each control sends were as the mock-up has them. Three limits of this step: a line that the person typed has no product, so it takes no purchase of the list of R13, where "What the record leaves out" said that it would; a line that has a reason already gets no question until the person changes nothing else, because the question is in place of the reasons; and no one saw the question in the window or on a real receipt before the installer.
5. **Both products in the next order.** Done on 2026-12-14, and merged on that day (pull request 118) with step 4, at the same words. R14, R15, R16. The mock-up: https://claude.ai/artifact/SbT6MbVa5VAnLhaKg4RHMi, in `.scratch/mockup/pair-rows-mockup.html`. It asked three things, and he answered: "Both ticked, #2 is fine, habit rule on top": the two rows have what their list gives each row, the second row has the quantity that the habit rule counted for that product alone, and the product that the habit rule suggests is on top. `App` puts the second product of each pair with a "Yes" directly below the first one, in the list that has the first one, and takes it out of the reminders; `Due::habit_rows_of` gives its row. The row of the screen names the row above it (`pair_of`), and the page shows it with "or" and no line above it. A row whose tick is off while another product of its pair has its tick says "The other one of the pair is in your order." and asks no "Why?" (`pair_ordered`); the tick that was taken off is stored as before, with no reason. The two products stay two products. The command line and `Due::run_habit` are as they were (R18). Tests: `the_second_product_of_a_pair_is_a_row_below_the_first_and_asks_no_why_alone` in `src/adapters/app/mod.rs`, and the rows of `habit_rows_of` in `a_later_receipt_counts_a_line_as_bought_by_the_purchase_of_a_pair_with_a_yes`. The session ran the page in Chromium without a window with two made-up pairs. A second reader found that the mark of R15 was wrong for the extras, that a third product of a pair had no "or", that another size of a listed product got a row of its own, and that a reason of a row was hidden; each is corrected, and `two_rows_of_a_pair_with_a_yes_are_marked_and_one_tick_off_asks_no_why` in `tests/app.rs` drives the screen with a stored pair. No test drives the screen with a second product that no list has: the function that places it and the one that reads its row have their tests, and the lines of `App::habit_report` between them have none. Five limits of this step: R15 holds for "Essentials" only, because the page keeps the ticks of "Extras" and the program does not know them, so a tick that is taken off there asks "Why?" as before; a row of "Extras" has no tick until the person gives it one, so the second product of a pair there has none either, where R14 says "with a tick"; a second product with no purchase in the orders that the habit rule reads, a muted one and one whose last purchase is a stock have no row; a pair is found by the numbers of its two products, so a pair whose product has another size in the list of the habit rule gets no row; two products of a pair in two lists, one in "Essentials" and one in "Extras", are marked in neither; and no one saw it in the window or with a real pair.

## Open questions

* **How long R14 shows both.** The first form: while the habit rule suggests one of the two. When the household changes to the other product for good, the first one leaves the habit after some orders, and the second one is then a habit of its own. Not asked yet: if a tick that is taken off one product of a pair on some orders in a row ends the row.
* **A "Yes" by R8 with no question.** The first form asks one time for a pair. If the maintainer wants the line to say each time what it was bought by, the mock-up of step 4 shows it.
* **The form words.** The list of `domain::basket` was written for the names of recipes. The run of step 2 showed kind words that name things of two kinds: a roast of coffee and a roast of meat, chips of a pickle and chips of corn, a mix, a snack, a bar, a sauce, a milk of a nut. Each is a question with a low score and one "No". Step 2 changed no form word: a change there changes the basket of a dish too. If the answers of the maintainer show the same words again and again, a later change gives the rule a list of its own.

## Alternatives

* **A lowest score of 0.2.** Proposed by the session after the trial: about half of the questions, and most of the pairs of two kinds gone. Not taken: the maintainer chose each score and his answers, and a "No" costs one answer one time.
* **The one product that was bought, or the one of the list, in the next order after a "Yes".** The session proposed the one that was bought. He chose both.
* **The two products as one item after a "Yes".** Not taken: R16. It fits a thing of the same maker in another form, and does not fit each close pair.
* **Only the third reason, with no question.** His first words name it. He then chose that the program suggests the pair; the reason stays for a pair that the rule does not find.
* **A list of pairs from the whole catalogue of the shop.** The maintainer asked: "what if we scraped all the items in freshdirect". Such a list would say nothing of a household and would know each product. Not taken; he said: "let's drop it". What was read on 2026-12-14, from the two texts that he copied out of his browser, because the site refuses a request of a program: the file for crawlers lets a crawler read the pages of the products and of the categories and names the sitemaps of both, and forbids the interface of the site, its search and its data files. The terms of use have no rule on crawlers; they let a person "view and download a single copy of the Contents solely for your own lawful, personal, non-commercial use", and say that the content is not to be copied, distributed or republished without a written permission and not to be used "in a networked computer environment". A list in a repository and in an installer is a copy that is given to others. This is the reading of a session and no advice of a lawyer.
* **Three questions for a line at most.** Proposed by the session as a guard for a receipt with many purchases of one kind. Not taken; he said: "no limits". In the trial, of 1,172 lines that were not bought, 1,061 had no close purchase, 105 had one, 6 had two and none had more.
* **A table of word vectors in the installer.** Not taken: some tens of megabytes for pairs with no shared word, and no pair of the trial needed it.
