---
type: Architecture Decision
title: The program says when a product leaves the lists, and asks after three answers "Not this time"
description: A proposal that closes the three open questions of ADR 0038. A product with the reason "It's the wrong product" leaves the lists and stays out until the person puts it back. Each move of a product out of the lists and back is said on the screen. After three orders in a row with "Not this time" for one product, its row asks one time if the person still wants it suggested. What changes in ADR 0038, what the record leaves out, and the five steps.
tags: [decision, desktop, app, recommendation]
generated: { by: "process:claude-code", at: "2026-12-15T02:00:00Z" }
updated: 2026-12-14
sources:
  - id: why
    resource: ./0038-the-program-asks-why-a-suggested-product-is-left-out.md
    title: The record of the question "Why?", whose open questions this record closes
  - id: pairs
    resource: ./0042-the-program-asks-if-a-close-product-was-bought-in-place-of-a-line.md
    title: The record of the pairs of products
  - id: reasons
    resource: ../../src/domain/states.rs
    title: The reasons and the kinds of event of the question "Why?"
  - id: events
    resource: ../../migrations-sqlite/0003_leave_out_events.sql
    title: The store of the events of the question "Why?"
  - id: asking
    resource: ../../src/application/leave_out.rs
    title: The use case of the question "Why?"
---

# ADR 0045: The program says when a product leaves the lists, and asks after three answers "Not this time"

## Status

Proposed on 2026-12-14. Nothing is built.

The maintainer decided each point on 2026-12-14, in an interview with the skill `/grill-me`: 13 questions, one at a time, and his "yes" to the summary. He started it with the words "clean up open questions in ADR 0038". When this record is accepted, it changes R16, R18 and R19 of [ADR 0038](/decisions/0038-the-program-asks-why-a-suggested-product-is-left-out.md) as the section "What changes in ADR 0038" says, and it closes the three open questions of that record.

## Context

ADR 0038 is accepted, and its steps 1 to 3 are built: the screen "Next order" asks "Why?" when the person takes the tick off a suggested product, and the store keeps each answer. Its steps 4 and 5 are not built: no reason changes a list yet, and no lifetime is worked out.

That record has three open questions: what a run of the answer "Not this time" means, if a seasonal product is offered again in its next season, and if a product with the reason "It's the wrong product" leaves the lists. Of the last one he said then: "maybe we'll make sure not to suggest this product later". R16 of that record changes no list for such a product, and R18 puts it into the list "No longer suggested": the two do not agree.

In the interview he saw a second problem, which the record did not name. He asked: "how visible will this leaving out be to the user? the user doesn't have visibility into this process". In ADR 0038 the one visible part is the list of R18. The record does not say when a product moves there, the row says nothing when the person chooses the reason, and a product that a new receipt brings back comes back with no word. He asked for a page that steps through the states, saw it (https://claude.ai/artifact/V1qEAuLM8L1fDJ9KGosdFb, in `.scratch/mockup/leaves-the-lists-mockup.html`), and said: "ok yes to all three".

Since ADR 0038, the program has pairs of products ([ADR 0042](/decisions/0042-the-program-asks-if-a-close-product-was-bought-in-place-of-a-line.md)): after a "Yes" to "Did you buy A instead?", the second product of a pair is a row below the first one. ADR 0038 does not say what a pair does when one of its products leaves the lists.

## Decision

**The wrong product**

* **R1.** When the reason is "It's the wrong product", the system shall leave the product out of the essentials, the extras and the reminders, as R14 of ADR 0038 does for "We stopped buying it". He said "Yes" to this.
* **R2.** The system shall put a product with the reason "It's the wrong product" back into the lists only when the person uses "Suggest again". A new receipt that holds the product shall not put it back, and a merge of its names shall not put it back. The maintainer: "no it doesn't come back by itself -- i think it's meant to stay out of the list unless the user explicitly reintroduces it".

**Each move is said on the screen**

* **R3.** When the person chooses a reason that takes a product out of the lists ("Out of season", "We stopped buying it", "We make it ourselves", "It's the wrong product"), the system shall show on the row of that product the sentence "After this order, the program stops suggesting it.", with the control that asks the question again (R27 of ADR 0038).
* **R4.** The system shall keep the row of such a product at its place in its list until the next receipt of that grocer is read. When that receipt is read, the product is out of the lists. The maintainer: "when the next receipt of that grocer is read is fine".
* **R5.** While a product is out of the lists, the system shall show it in the list "No longer suggested" with its reason, the day from which it is out, and the control "Suggest again". For a product of R1 the line shall also say that it stays out until the person puts it back.
* **R6.** When a product comes back into the lists, the system shall show on its row why, until the next receipt of that grocer is read: "Suggested again: you asked for it." after "Suggest again", and "Suggested again: it was on your receipt of" with the day after a receipt that holds it.

**The season**

* **R7.** The system shall not put a product with the reason "Out of season" back into the lists because of a date. A new receipt that holds it, or "Suggest again", puts it back (R13 and R19 of ADR 0038).

**Three answers "Not this time"**

* **R8.** When the answer for a product was "Not this time" in 3 next orders in a row, the system shall show on the row of that product, in the next order after them, the question "You left this out three orders in a row. Still want it suggested?" with the two answers "Yes" and "Stop suggesting it". A next order counts for the run when the program suggested the product in it and the latest answer of the product in it was "Not this time".
* **R9.** The system shall end a run when a receipt holds the product, when the tick of the product stays on for a next order, or when the product gets another reason.
* **R10.** When the person answers "Stop suggesting it", the system shall store and show the reason "We stopped buying it" for the product, and R3 to R6 hold for it. He took the recommendation: one way out and one way back, and no tenth reason.
* **R11.** When the person answers "Yes", the system shall store the answer and shall start the count of R8 over: it asks again after 3 more next orders in a row with "Not this time". The maintainer: "start the count over".
* **R12.** The system shall take no product out of the lists because of a count of answers alone. Only an answer of the person takes a product out.

**The pairs**

* **R13.** When a product that is out of the lists has a pair with the answer "Yes" (ADR 0042), the system shall show no row for it, also not below the other product of the pair. The other product is in the lists as the habit rule gives it by its own purchases. The system shall keep the answer of the pair. The maintainer: "A leaves alone".

## What changes in ADR 0038

* **R16** said that the mark of a wrong product changes no list. The product leaves the lists (R1), and what R16 says of its purchases and its answers for a lifetime holds as before.
* **R18** named the list "No longer suggested" with the reason and "Suggest again". The list also has the day, and the sentence of a wrong product (R5).
* **R19** said that "Suggest again" puts the product back. It still does, and the row says so (R6).
* **R13 and R14** said "until a new receipt holds it". That holds for "Out of season", "We stopped buying it" and "We make it ourselves", and not for "It's the wrong product" (R2).
* **R17** said that "Not this time" changes no list. It still changes none; after three in a row the program asks (R8), and only the answer "Stop suggesting it" changes a list.
* **Its three open questions are closed:** the run of "Not this time" by R8 to R12, the seasonal product by R7, and the wrong product by R1 and R2.
* **Its steps 4 and 5** are the steps 3 and 5 of this record.

## What the record leaves out

* **The season of a product.** The program could see from the days of the purchases in which months a product was bought. The maintainer: "no for now -- i don't want to have to track seasons of items in this phase but it does make a lot of sense -- maybe for a future feature".
* **The other product of a pair in the place of the product that left.** A "Yes" says that one was bought for the other one time (R16 of ADR 0042). ADR 0038 leaves "the product that the person changed to" out too.
* **A product that leaves the lists by itself.** He ruled it out for the wrong product, and R12 says it for each product.
* **A testbed database.** He said at the question of the steps: "i think we should create a testbed database for future ADRs". He tried the question of ADR 0042 on this day on a copy of his database, which he put in the place of his file by hand, because the window opens only the file of its data folder. A testbed has decisions of its own, and he chose "a record of its own", next after this one.
* **Each thing that ADR 0038 leaves out**, such as the correction of a wrong product in the window and a field for free text.

## What could go wrong

1. The person chooses a reason by mistake, and the product would leave. The row stays with its sentence and "change" until the next receipt (R3, R4), and "Suggest again" is the way back after it (R5).
2. A product is out and the person does not know why it is gone. "No longer suggested" has it with its reason and the day (R5).
3. A product comes back and the person does not know why. Its row says why for one order (R6).
4. A wrong product is bought again and stays out. That is R2; its line says that it stays out until the person puts it back (R5).
5. The question of R8 comes too often. It comes one time for a run, and after a "Yes" only after three more (R11).
6. Three is the wrong count. The store of the maintainer has almost no answer "Not this time" on the day of this record, so no run of his data shows what three means. The count is one number of the domain; a later record can change it from the answers that the store keeps.
7. The person orders without "I'm ready to order". The moment of R4 is the receipt, not the control, so the product leaves at the same moment.
8. A name on a receipt can hold a character that a page obeys. Each new sentence puts the name and the day into the page as text, as each row does today.

## How each requirement is tested

The seam of a test in the table is the method of `App` that the screen calls, with a database in a temporary file, unless the row names another one. The products of the tests are the ones of `tests/fixtures/synthetic/`.

| Requirement | Seam | The observation that passes or fails |
| --- | --- | --- |
| R1 | `App`, the view of the next order, after the reason and a new receipt | The product is in none of the three lists and is in "No longer suggested". |
| R2 | `App`, after a second receipt that holds the product; the store, after a merge | The product is still out. After "Suggest again" it is in the lists. |
| R3 | `App`, the view of the row after each of the four reasons | The row has the sentence; a row with another reason does not. |
| R4 | `App`, before and after a new receipt of the grocer, and after a receipt of the other grocer | The row is in its list before; the product is out after; a receipt of the other grocer changes nothing. |
| R5 | `App`, the view of "No longer suggested" | Each line has the reason, the day and the control; the line of a wrong product has its sentence. |
| R6 | `App`, after "Suggest again", after a receipt that holds the product, and after the receipt that follows | The row has the sentence of its cause; after the next receipt it has none. |
| R7 | `App`, with a day one year after the reason | The product is still out. |
| R8 | A domain function over the answers of the next orders, and `App` | With 2 in a row the row has no question; with 3 it has it; it is on no other row. |
| R9 | The same domain function | A purchase, a tick that stayed on and another reason each end the run: the count is 0 after each. |
| R10 | `App`, after "Stop suggesting it" | The stored reason is "We stopped buying it", and the row has the sentence of R3. |
| R11 | `App`, after "Yes", then after 2 and after 3 more answers | No question after 2 more; the question after 3 more. The store has the answer "Yes". |
| R12 | `App`, with 10 answers in a row and no answer to the question | The product is in its list. |
| R13 | `App`, with a pair with a "Yes" and its first product out | No row of the product in any list; the other product has no "or". |

## Runs

No run yet. The count of R8 has no run on the data of the maintainer, because the store has almost no answer "Not this time"; step 4 fills the table with the runs that his store has on that day, and says so when it has none.

| Day | Data | Runs of 3 or more | Products asked about | Answers "Stop suggesting it" |
| --- | --- | --- | --- | --- |

## Consequences

* The person sees each product that the program stops suggesting, why, since when, and how to get it back. Nothing leaves the screen at the moment of a click.
* A wrong product is no suggestion any more, and comes back only by the hand of the person.
* The store keeps one new thing: the answer "Yes" to the question of R8. A migration adds it and makes no table again. Nothing of a mail is stored or shown.
* `qm due` lists the products that the screen lists (R24 of ADR 0038); the questions are in the window only.
* ADR 0038 gets a pointer to this record at each requirement that changes, when this record is accepted.

## The steps

One step is one pull request.

1. **The mock-up and the maintainer's answer to it.** The page of the states that he saw, with the question of R8 on a row, which he did not see yet.
2. **The store.** What a product needs to be out and to come back, with its day and its cause, and the answer to the question of R8. No screen. The store part of R2, R4, R6, R11.
3. **The products leave and come back.** R1 to R7 and R13, with step 4 of ADR 0038: "No longer suggested", "Suggest again", the sentence on the row, and the sentence of a product that is back. `qm due` lists the same products.
4. **The question after three answers.** R8 to R12, and the Runs table.
5. **The lifetime and the reminder.** Step 5 of ADR 0038, as that record has it.

## Open questions

None.

## Alternatives

* **A wrong product that a new receipt brings back.** Not taken: the mark says that the program has the product wrong, and a new purchase does not correct that.
* **A reminder when the season of a product comes back.** Not taken for now; see "What the record leaves out".
* **Nothing after a run of "Not this time".** The session recommended it, because the reason is hardly used yet. He chose the question: "gentle question".
* **A reason of its own for "Stop suggesting it".** Not taken: the result is the one of "We stopped buying it", and the three answers before it stay in the store.
* **One question for a product and never again.** Not taken: three more orders with the same answer are new information.
* **The product leaves at "I'm ready to order".** Not taken: the screen is locked from then until the receipt, and an order without the control would have no such moment.
* **A change of the text of ADR 0038.** Not taken: its steps 1 to 3 were built from its text, and the last change of an accepted record here, ADR 0042 for ADR 0039, was a new record.
