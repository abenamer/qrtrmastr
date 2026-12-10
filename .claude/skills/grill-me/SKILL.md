---
name: grill-me
description: Interview the maintainer about an idea, one question at a time, until the two of you understand it the same way. Then write the requirements as a proposed decision record in docs/decisions, in the form that REAS asks for. Only the maintainer starts it, with /grill-me.
argument-hint: "[the idea, in a few words]"
disable-model-invocation: true
---

# Grill me

The maintainer has an idea: $ARGUMENTS

Interview him about it until no decision is open. Then write the requirements as a proposed decision record. Write no code, no migration and no screen in this skill.

## Attribution

The interview follows the skill `grill-me` of Matt Pocock (`mattpocock` on GitHub). Its repository is https://github.com/mattpocock/skills, with the skill at `skills/productivity/grill-me/SKILL.md` and the interview in the skill `grilling` that it calls. The page https://www.aihero.dev/skills-grill-me describes it. That repository has the MIT License, "Copyright (c) 2026 Matt Pocock". The text of this file is written for this project from the description of the page; it is not a copy of his files. Part 2 and Part 3 are of this project.

## Why the record is a decision record

REAS has no document type for product requirements, and REAS-DOC-004 puts a requirement in a decision document. So the record is an Architecture Decision Record with the status "Proposed".

## Part 1: the interview

1. When the idea is empty or one word, ask him to say it in his own words. Keep those words; the record quotes them.
2. Read before you ask. Read [docs/index.md](../../../docs/index.md), [docs/terminology.md](../../../docs/terminology.md), the decision records that the idea touches, and the code of the part that it changes. Read the memory of the project for what he decided before.
3. Make the tree of the decisions for yourself: each decision, and the decisions that it must wait for. Do not print the tree.
4. Ask one question at a time. Ask only a question whose earlier decisions are made. Number the questions through the whole interview.
5. Give each question this form:
   - the question, in one or two sentences, in the words of the terminology;
   - what the code or a record says about it, with the file, when that helps him;
   - `→ I recommend:` your answer and its reason in one sentence.
6. Wait for his answer. An answer of "yes" or of the number takes the recommendation.
7. Sort each question before you ask it:
   - A fact that the repository can settle is not a question for him. Find it, and tell him what you found in one line. Never open a mail export, a file below the Takeout directory or a path that `.claude/settings.json` denies; inspect the orders in the database instead.
   - A decision is his. Never answer a decision yourself, and never go on as if he took the recommendation.
8. When he says "I don't know", do not push. Offer the smallest thing that would give the answer: a mock-up, a run on the synthetic fixtures, or a backtest. Record the question as open and go to the next one.
9. When an answer contradicts a decision record or an earlier answer, say so, name the record, and ask which one holds.
10. Hold the scope. When an answer makes the idea larger, ask if the larger part is in this record or out of it. He owns the scope; the default is out.
11. These questions are always in the tree. Ask each one, or say in one line why it does not apply:
    - What does the person see or get, and by what does he know that it works?
    - What is out of the record?
    - Does it store new data, and does it read or show something of a mail? (CLAUDE.md, Privacy; ADR 0021)
    - Does it change a state or its transitions, a port or an adapter?
    - Does it add a recommendation rule or a parser version? Then a backtest or a fixture test and its numbers come before the default.
    - Does it add or change a screen? Then a mock-up comes first, and he answers it before a screen is built.
    - What could go wrong, and what does the program do then?
    - In which steps is it built? One step is one pull request (ADR 0015).
12. There is no limit on the number of questions. When he says "wrap up", stop asking and record each decision that is left as open.
13. When no question is left, print the summary: each decision in one line, then the open questions, then what is out. Ask: "Is this what you mean?" Change the summary until he says yes. The interview ends with his yes, not with your last question.

## Part 2: the record

Write the record only after his yes. Write only what the interview decided. A thing that he did not decide is an open question in the record, never a requirement.

1. Take the next free number in `docs/decisions/`. Name the file `NNNN-<the title in lower case with hyphens>.md`. The number can move when `main` gets a record with that number first.
2. Read one record of the last three as the model for the form, and [.claude/rules/docs.md](../../rules/docs.md) for the rules of the bundle.
3. Write the front matter: `type: Architecture Decision`, `title`, `description`, `tags` (with `decision`), `generated: { by: "process:claude-code", at: <now, in UTC> }`, `updated: <today>`, and `sources` that point at the code and the records that the text names.
4. Write these sections, in this order:

   | Section | What it holds |
   | --- | --- |
   | `# ADR NNNN: <title>` | The title says what the program does, not how. |
   | `## Status` | "Proposed on <date>. Nothing is built." Then what he decided in the interview and on which day. |
   | `## Context` | The problem in his words, as quotations with the day. What the program does today, with links to the records and the code. |
   | `## Decision` | The requirements, as a list. Each one has an identifier `R1`, `R2`, and so on. |
   | `## What the record leaves out` | Each thing that he put out of the scope, with his reason when he gave one. |
   | `## What could go wrong` | A numbered list: the failure, then the requirement that answers it. |
   | `## How each requirement is tested` | A table: the identifier, the seam (a domain function, a method of `App`, a command, a test target), and the observation that passes or fails. |
   | `## Consequences` | What changes for the person, for the store and for the documents. |
   | `## The steps` | A numbered list, one pull request for each step. Each step names its requirements. |
   | `## Open questions` | Each question without an answer, and the mock-up or the run that would answer it. Write "None." when there is none. |
   | `## Alternatives` | What was considered and not taken, with the reason. |

5. Write each requirement in one of the four shapes of REAS-DOC-004:
   - "The system shall <response>."
   - "When <trigger>, the system shall <response>."
   - "While <state>, the system shall <response>."
   - "If <condition>, then the system shall <response>."
6. Test each requirement against these five points before you keep it. Write it again when one fails.
   - An observation passes or fails it, and the table of the tests names that observation.
   - It names what the person or the store gets, not a library, a table or a function.
   - It has one reading.
   - It contradicts no other requirement and no accepted record. When it replaces a record, the Status says which one.
   - It has a number with a unit where an amount matters: a count, a size, a time.
7. Use the words of [docs/terminology.md](../../../docs/terminology.md). Add a row for each new term, in the order of the table. Write short sentences, one instruction in each, with the condition first (REAS-DOC-001).
8. Put no personal data in the record: no address, no phone number, no text of a mail. Use an example from `tests/fixtures/synthetic/`.
9. When the record has a screen, the first step is the mock-up and his answer to it. When it has a rule or a parser version, the record has an empty `## Runs` table, and a step that fills it before the rule is the default.
10. Add the line of the record to `docs/index.md` under Decisions. Add an entry to `docs/log.md` under today's date: `* **New**:`, the files, and that the record is a proposal and changes nothing of the program. Add no line to `CHANGELOG.md`: a person who uses the program sees nothing yet.
11. Run `python3 scripts/check_docs.py` and `python3 -m unittest discover -s tests/docs -t .`. Correct what they report.

## Part 3: the report

Tell him:

- the path of the record, and its requirements in one line each;
- the open questions;
- the two commands that ran, with their result;
- that the checker proves the structure: the front matter, the links, the index and the retired terms. It does not prove that a requirement is right or that the text conforms to ASD-STE100. Never write that the record complies with REAS; write which rules it follows.

Do not commit. A commit follows the commit protocol of CLAUDE.md when he asks for it. Do not start the first step; he accepts the record first.
