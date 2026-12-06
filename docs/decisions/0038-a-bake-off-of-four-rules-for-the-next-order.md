---
type: Architecture Decision
title: A bake-off of four rules for the next order
description: The command qm bakeoff, which tests the habit rule against recency and frequency, a chance in closed form and a chance from samples on the latest orders, what each rule computes, and the first run on the maintainer's history.
tags: [decision, recommendation]
generated: { by: "process:claude-code", at: "2026-12-05T18:00:00Z" }
updated: 2026-12-05
sources:
  - id: bakeoff
    resource: ../../src/domain/bakeoff.rs
    title: The four rules and the test
  - id: usecase
    resource: ../../src/application/recommend.rs
    title: The Due use case
  - id: adr-0009
    resource: 0009-qm-due-ranks-by-recent-habit.md
    title: ADR 0009, qm due ranks by recent habit
---

# ADR 0038: A bake-off of four rules for the next order

## Status

Accepted for the command. The maintainer asked for it on 2026-12-05. No rule of `qm due` changes by this record.

## Context

The maintainer said on 2026-12-05 that the program does not predict his next order well: it lists milk each time, and the household has not finished the last milk. The habit rule ([ADR 0009](/decisions/0009-qm-due-ranks-by-recent-habit.md)) reads no date: a product in a quarter of the latest 20 orders is an essential each time.

He asked for different approaches to the problem: "one is straight up traditional customer analytics, another is bayesian and another is MCMC". A session said that a Markov chain Monte Carlo method is a way to fit a Bayesian model and not a third kind of model, and proposed the three rules below. He asked: "can we do a bake off in cli -- it doesn't need to be part of the installer", and then: "i need the bakeoff to use the live data".

ADR 0009 has one comparison already, from a script that is not in the repository. It measured how much of the next order a list names. It did not measure a rule that leaves a product out because it was bought a short time ago.

## Decision

* The command `qm bakeoff` tests four rules on the stored orders. It is a command of `qm` only; the desktop window has no screen for it. It writes nothing.
* When `qm bakeoff` runs, the system shall test each rule on each of the latest `--orders` orders, 60 when omitted, with only the orders before the tested order, on the delivery day of the tested order.
* The candidates of each rule are the products of the habit rule: in at least one of the latest 20 orders. Each rule reads the latest 50 orders. The sizes of one product count as one ([ADR 0010](/decisions/0010-sizes-of-one-product-count-as-one-and-a-bulk-purchase-is-a-stock.md)). A muted product is not left out.
* The four rules:
  * **habit**: the habit rule as `qm due` applies it, with a stocked product left out. The baseline.
  * **recency and frequency**: the share of the latest 20 orders that hold the product, times the days since its last purchase divided by its usual gap, at most 1.
  * **chance in closed form (Bayes)**: how often an order held the product when the days since its last purchase were in the same bucket as now (to 7 days, to 14, to 21, more). The count of the product is drawn toward a prior with the weight of 4 orders. The prior is the share of the product over all buckets, itself drawn toward the share over all products, times how much more often all products are bought in that bucket.
  * **chance from samples (MCMC)**: for each product a curve, the logistic function of `a + b * ln((days + 1) / 7)`. `a` has a normal prior around the share over all products with a deviation of 1.5, and `b` one around 0 with a deviation of 3. A Metropolis sampler takes 600 steps and keeps the last 400. The chance is the mean of the curve over them at the days of now. `--seed` fixes the samples.
* The report has, for each rule, two numbers at a list of 5, 10 and 15 products and for the essentials of the rule: `right`, the share of the listed products that the order held, and `caught`, the share of the order that the list held. An essential of a rule is a product that it scores at 0.25 or more; for the habit rule it is an essential of `qm due`.
* The module `src/domain/bakeoff.rs` computes with floating point, and it is the one module that does: a score is a chance, and the sampler needs a logarithm. It reads no price and no quantity. `clippy::float_arithmetic` stays `deny` for the package, and the module has one `#[expect]` with this reason.
* The sampled rule is not the model with a hidden stock at home that the session first named. Its curve reads the days since the last purchase only. A model of the stock is in the alternatives.

## Consequences

* A rule can be compared with the habit rule on the stored history before it is a default, by a command of the repository with tests, and not by a script outside it.
* The bake-off measures what the orders held. It cannot measure what was at home: an order without milk does not say that milk was left.
* The buckets, the weight of the prior, the deviations and the number of samples are values of the source. A change of one changes the numbers of a run; a run names its commit.
* The four rules run on the thread of the command. On the maintainer's history a run takes some seconds.
* The package has floating point in one module. The self-audit says so for REAS-RUST-008.

## Alternatives

* **A script outside the repository**, as for ADR 0009: no test, and the next comparison starts again from nothing.
* **A model with the stock at home as a hidden quantity, fitted by a sampler**: not built. It needs the amount of each purchase in one unit, and a library for the sampler or much more code. The run below gives no sign that the days since a purchase say more than the count of orders does.
* **Three new rules behind options of `qm due`**: refused for now. A rule is the default, or an option, after its run says that it is better.

## Runs

2026-12-05, on the maintainer's database: 512 orders, `qm bakeoff` with the default options, the working tree of the commit that adds the command. The tested orders are the latest 60.

| Rule | Top 5: right, caught | Top 10: right, caught | Top 15: right, caught | Essentials: listed for one order, right, caught |
| --- | --- | --- | --- | --- |
| habit | 0.44, 0.18 | 0.31, 0.26 | 0.25, 0.32 | 8.4, 0.32, 0.23 |
| recency and frequency | 0.42, 0.18 | 0.29, 0.25 | 0.24, 0.30 | 5.6, 0.38, 0.18 |
| chance in closed form (Bayes) | 0.42, 0.18 | 0.29, 0.25 | 0.23, 0.30 | 10.1, 0.30, 0.25 |
| chance from samples (MCMC) | 0.39, 0.17 | 0.27, 0.23 | 0.21, 0.27 | 14.0, 0.23, 0.27 |

What the run says: no rule names more of the next order than the habit rule at a list of 5, 10 or 15. The rule of recency and frequency lists fewer essentials, and more of them are right, and it catches less of the order. A difference of some hundredths over 60 orders is not a result. The numbers of the habit rule are those of ADR 0009 within one hundredth. No rule of `qm due` changes. The maintainer has not said what follows from the run.
