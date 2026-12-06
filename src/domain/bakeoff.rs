//! The bake-off of `qm bakeoff` (ADR 0038): four rules for the next order, each tested on the
//! latest orders with only the orders before the tested one (REAS-ARCH-005). It is a
//! measurement, not a rule of `qm due`: nothing here changes what the program recommends.
//!
//! A score of a rule is a chance or a share, a number between 0 and 1, and the sampled rule
//! needs a logarithm. So this module, and no other, computes with floating point. No price and
//! no weight is read here: a purchase counts as "the order holds the product" and a day.
#![expect(
    clippy::float_arithmetic,
    reason = "the scores of the bake-off are chances; the module reads no money and no quantity (ADR 0038)"
)]

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;

use super::ids::{OrderNumber, ProductId};
use super::recommend::{
    HABIT_LONG_ORDERS, HabitRecommendation, Purchase, days_between, habit, median_days,
};

/// One rule of the bake-off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// The habit rule as `qm due` applies it today: the count of a product in the latest
    /// orders, with a stocked product left out. The baseline.
    Habit,
    /// Recency and frequency, as customer analytics does it: the share of the latest orders
    /// that hold the product, times how much of its usual gap has passed, at most 1.
    Traditional,
    /// A chance in closed form: for each product, how often an order held it when this many
    /// days had passed since its last purchase, drawn toward the same count over all products
    /// where the product has few orders. Arithmetic only; nothing is sampled.
    Bayes,
    /// A chance from samples: for each product a curve of the chance against the days since
    /// its last purchase, fitted with a Metropolis sampler (a Markov chain Monte Carlo
    /// method). The chance is the mean over the samples.
    Sampled,
}

impl Rule {
    /// Every rule, the baseline first.
    pub const ALL: [Rule; 4] = [Rule::Habit, Rule::Traditional, Rule::Bayes, Rule::Sampled];
}

/// The lengths of list that each rule is scored at, beside its own essentials.
pub const LIST_LENGTHS: [usize; 3] = [5, 10, 15];

/// A product is an essential of a rule when the rule gives it at least this score: a chance
/// of one in four, as an essential of the habit rule is in a quarter of the latest orders.
pub const ESSENTIAL_SCORE: f64 = 0.25;

/// What a rule listed over the tested orders, and how much of it the orders held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Tally {
    /// How many products the rule listed, summed over the tested orders.
    pub listed: usize,
    /// How many of the listed products were in the order that the list was for.
    pub right: usize,
}

/// The result of one rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleScore {
    /// The rule that the numbers belong to.
    pub rule: Rule,
    /// One tally for each length of [`LIST_LENGTHS`], in that order: the first products of
    /// the ranking of the rule.
    pub at_lengths: Vec<Tally>,
    /// The essentials of the rule: each product that it scores at [`ESSENTIAL_SCORE`] or
    /// more. For the habit rule, the essentials that `qm due` lists. A product that a rule
    /// leaves out because it was bought a short time ago is not in this tally.
    pub essentials: Tally,
}

/// The result of the bake-off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bakeoff {
    /// How many orders the history holds.
    pub orders: usize,
    /// How many of them were tested: the latest ones, each with at least one order before it.
    pub orders_tested: usize,
    /// How many products the tested orders hold, summed over them. A share of it is what a
    /// list caught.
    pub held: usize,
    /// One score for each rule of [`Rule::ALL`], in that order.
    pub scores: Vec<RuleScore>,
}

/// What the rules know of one product on the day of a tested order.
struct Candidate {
    product: ProductId,
    /// The share of the latest orders that hold the product.
    frequency: f64,
    /// The days since the last purchase.
    days_since: i64,
    /// The median of the days between its purchases; `None` when it was bought one time.
    usual_gap: Option<i64>,
    /// For each order after its first purchase: the days since its purchase before that
    /// order, and whether the order held it.
    observations: Vec<(i64, bool)>,
}

/// A count of orders and of the ones among them that held a product.
#[derive(Clone, Copy, Default)]
struct Count {
    orders: usize,
    held: usize,
}

impl Count {
    fn add(&mut self, held: bool) {
        self.orders = self.orders.saturating_add(1);
        if held {
            self.held = self.held.saturating_add(1);
        }
    }

    /// The share, drawn toward `prior` with the weight of [`PRIOR_ORDERS`] orders.
    fn chance(self, prior: f64) -> f64 {
        (real(self.held) + PRIOR_ORDERS * prior) / (real(self.orders) + PRIOR_ORDERS)
    }
}

/// The weight of a prior, in orders: a product with this many orders is half its own history.
const PRIOR_ORDERS: f64 = 4.0;
/// The days that end each bucket of the closed-form rule; more days are the last bucket. An
/// order comes about once a week, so the buckets are one, two and three orders ago.
const BUCKET_ENDS: [i64; 3] = [7, 14, 21];
/// The samples that the sampler throws away first, and the ones that it keeps.
const SAMPLES_DROPPED: u32 = 200;
const SAMPLES_KEPT: u32 = 400;

/// A count as a number to divide with. A count above the range of `u32` cannot occur for
/// orders of receipts; it would read as that bound.
fn real(count: usize) -> f64 {
    u32::try_from(count).map_or(f64::from(u32::MAX), f64::from)
}

/// Days as a number to divide with; a negative number of days reads as 0.
fn real_days(days: i64) -> f64 {
    real(usize::try_from(days).unwrap_or(0))
}

fn bucket(days: i64) -> usize {
    BUCKET_ENDS
        .iter()
        .position(|end| days <= *end)
        .unwrap_or(BUCKET_ENDS.len())
}

/// The days since the last purchase as the sampled rule reads them: the logarithm of the days
/// in weeks, so that one more day counts less the longer ago the purchase is.
fn log_weeks(days: i64) -> f64 {
    ((real_days(days) + 1.0) / 7.0).ln()
}

fn logistic(z: f64) -> f64 {
    1.0 / (1.0 + (-z).exp())
}

/// `ln(1 + e^z)`, computed so that a large `z` does not overflow.
fn softplus(z: f64) -> f64 {
    z.max(0.0) + (-z.abs()).exp().ln_1p()
}

/// SplitMix64: the stream of numbers of the sampler, fixed by its seed. Not for secrets.
struct Stream(u64);

impl Stream {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number above 0 and below 1.
    fn unit(&mut self) -> f64 {
        let top = u32::try_from(self.next() >> 32).unwrap_or(u32::MAX);
        (f64::from(top) + 0.5) / 4_294_967_296.0
    }
}

/// The chance that the next order holds the product, by the sampled rule. The curve is
/// `logistic(a + b * log_weeks(days))`. `a` starts from the chance over all products and `b`
/// from 0, each with a wide prior; a random walk proposes a step of both, and a step is
/// accepted with the ratio of the posteriors (Metropolis).
fn sampled_chance(candidate: &Candidate, pooled: f64, stream: &mut Stream) -> f64 {
    let pooled = pooled.clamp(0.01, 0.99);
    let centre = (pooled / (1.0 - pooled)).ln();
    let points: Vec<(f64, bool)> = candidate
        .observations
        .iter()
        .map(|(days, held)| (log_weeks(*days), *held))
        .collect();
    let log_posterior = |a: f64, b: f64| -> f64 {
        let prior = -((a - centre) / 1.5).powi(2) / 2.0 - (b / 3.0).powi(2) / 2.0;
        points.iter().fold(prior, |total, (x, held)| {
            let z = a + b * x;
            total - softplus(if *held { -z } else { z })
        })
    };
    let now = log_weeks(candidate.days_since);
    let (mut a, mut b) = (centre, 0.0);
    let mut current = log_posterior(a, b);
    let mut sum = 0.0;
    for step in 0..SAMPLES_DROPPED.saturating_add(SAMPLES_KEPT) {
        let next_a = a + (stream.unit() - 0.5) * 1.2;
        let next_b = b + (stream.unit() - 0.5) * 1.2;
        let proposed = log_posterior(next_a, next_b);
        if stream.unit().ln() < proposed - current {
            (a, b, current) = (next_a, next_b, proposed);
        }
        if step >= SAMPLES_DROPPED {
            sum += logistic(a + b * now);
        }
    }
    sum / f64::from(SAMPLES_KEPT)
}

/// The candidates of one tested order: the products of the habit rule, with what the latest
/// [`HABIT_LONG_ORDERS`] orders of `earlier` (in sequence) say of each.
fn candidates(
    history: &[Purchase],
    earlier: &[(Date, &OrderNumber)],
    habits: &[HabitRecommendation],
    day: Date,
) -> Vec<Candidate> {
    let window = earlier
        .get(earlier.len().saturating_sub(HABIT_LONG_ORDERS)..)
        .unwrap_or(earlier);
    let mut orders_of: BTreeMap<ProductId, BTreeSet<&OrderNumber>> = BTreeMap::new();
    for purchase in history {
        orders_of
            .entry(purchase.product)
            .or_default()
            .insert(&purchase.order_number);
    }
    let none = BTreeSet::new();
    habits
        .iter()
        .map(|row| {
            let orders = orders_of.get(&row.product).unwrap_or(&none);
            let mut observations = Vec::new();
            let mut last: Option<Date> = None;
            for (date, number) in window {
                let held = orders.contains(number);
                if let Some(last) = last {
                    observations.push((days_between(last, *date), held));
                }
                if held {
                    last = Some(*date);
                }
            }
            let mut gaps: Vec<i64> = observations
                .iter()
                .filter(|(days, held)| *held && *days > 0)
                .map(|(days, _)| *days)
                .collect();
            Candidate {
                product: row.product,
                frequency: real(row.in_recent) / real(row.recent_orders.max(1)),
                days_since: days_between(row.last_bought, day),
                usual_gap: median_days(&mut gaps),
                observations,
            }
        })
        .collect()
}

/// The score of each candidate by one rule that is not the baseline, in the order of
/// `candidates`.
fn scores(rule: Rule, candidates: &[Candidate], seed: u64) -> Vec<f64> {
    let mut all = Count::default();
    let mut by_bucket = [Count::default(); 4];
    for (days, held) in candidates.iter().flat_map(|c| c.observations.iter()) {
        all.add(*held);
        if let Some(count) = by_bucket.get_mut(bucket(*days)) {
            count.add(*held);
        }
    }
    let pooled = if all.orders == 0 {
        0.0
    } else {
        real(all.held) / real(all.orders)
    };
    candidates
        .iter()
        .map(|candidate| match rule {
            Rule::Habit => candidate.frequency,
            Rule::Traditional => {
                let timing = match candidate.usual_gap {
                    Some(gap) if gap > 0 => {
                        (real_days(candidate.days_since) / real_days(gap)).min(1.0)
                    }
                    Some(_) | None => 1.0,
                };
                candidate.frequency * timing
            }
            Rule::Bayes => {
                let mut own = Count::default();
                let mut own_bucket = Count::default();
                let now = bucket(candidate.days_since);
                for (days, held) in &candidate.observations {
                    own.add(*held);
                    if bucket(*days) == now {
                        own_bucket.add(*held);
                    }
                }
                // How much more often than on average an order holds a product at this
                // distance from its last purchase, over all products.
                let lift = match by_bucket.get(now) {
                    Some(count) if count.orders > 0 && pooled > 0.0 => {
                        real(count.held) / real(count.orders) / pooled
                    }
                    Some(_) | None => 1.0,
                };
                let prior = (own.chance(pooled) * lift).clamp(0.0, 1.0);
                own_bucket.chance(prior)
            }
            Rule::Sampled => {
                let mut stream = Stream(seed ^ candidate.product.get().unsigned_abs());
                sampled_chance(candidate, pooled, &mut stream)
            }
        })
        .collect()
}

/// Runs the bake-off: for each of the latest `test_orders` orders, each rule sees only the
/// orders before it, on the delivery day of the tested order, and its list is compared with
/// what the order holds. `seed` fixes the samples of [`Rule::Sampled`]: one seed and one
/// history give the same result. An order with no order before it is not tested.
pub fn bake_off(purchases: &[Purchase], test_orders: usize, seed: u64) -> Bakeoff {
    let days: BTreeMap<&OrderNumber, Date> = purchases
        .iter()
        .map(|p| (&p.order_number, p.delivery_date))
        .collect();
    let mut sequence: Vec<(Date, &OrderNumber)> =
        days.iter().map(|(number, date)| (*date, *number)).collect();
    sequence.sort();

    let mut scores_of: Vec<RuleScore> = Rule::ALL
        .iter()
        .map(|rule| RuleScore {
            rule: *rule,
            at_lengths: vec![Tally::default(); LIST_LENGTHS.len()],
            essentials: Tally::default(),
        })
        .collect();
    let mut held_total = 0usize;
    let mut orders_tested = 0usize;
    let first = sequence.len().saturating_sub(test_orders).max(1);
    for (index, (day, number)) in sequence.iter().enumerate().skip(first) {
        let earlier = sequence.get(..index).unwrap_or(&[]);
        let earlier_numbers: BTreeSet<&OrderNumber> = earlier.iter().map(|(_, n)| *n).collect();
        let history: Vec<Purchase> = purchases
            .iter()
            .filter(|p| earlier_numbers.contains(&p.order_number))
            .cloned()
            .collect();
        let held: BTreeSet<ProductId> = purchases
            .iter()
            .filter(|p| &p.order_number == *number)
            .map(|p| p.product)
            .collect();
        held_total = held_total.saturating_add(held.len());
        orders_tested = orders_tested.saturating_add(1);

        let habits = habit(&history, *day);
        let candidates = candidates(&history, earlier, &habits, *day);
        let order_seed = seed.wrapping_add(u64::try_from(index).unwrap_or(0) << 32);
        for score in &mut scores_of {
            // The ranking of the rule, and how many of its first products are its essentials.
            let (ranked, essentials): (Vec<ProductId>, usize) = match score.rule {
                Rule::Habit => {
                    let listed: Vec<&HabitRecommendation> = habits
                        .iter()
                        .filter(|row| row.stocked_until.is_none())
                        .collect();
                    (
                        listed.iter().map(|row| row.product).collect(),
                        listed.iter().filter(|row| row.is_essential()).count(),
                    )
                }
                Rule::Traditional | Rule::Bayes | Rule::Sampled => {
                    let mut scored: Vec<(f64, usize, ProductId)> =
                        scores(score.rule, &candidates, order_seed)
                            .into_iter()
                            .zip(&candidates)
                            .enumerate()
                            .map(|(position, (value, candidate))| {
                                (value, position, candidate.product)
                            })
                            .collect();
                    // The higher score first; of two equal scores, the order of the habit rule.
                    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
                    (
                        scored.iter().map(|(_, _, product)| *product).collect(),
                        scored
                            .iter()
                            .filter(|(value, _, _)| *value >= ESSENTIAL_SCORE)
                            .count(),
                    )
                }
            };
            let tally = |length: usize| Tally {
                listed: length.min(ranked.len()),
                right: ranked
                    .iter()
                    .take(length)
                    .filter(|product| held.contains(product))
                    .count(),
            };
            let lengths = LIST_LENGTHS.iter().copied();
            for (total, length) in score.at_lengths.iter_mut().zip(lengths) {
                let one = tally(length);
                total.listed = total.listed.saturating_add(one.listed);
                total.right = total.right.saturating_add(one.right);
            }
            let one = tally(essentials);
            score.essentials.listed = score.essentials.listed.saturating_add(one.listed);
            score.essentials.right = score.essentials.right.saturating_add(one.right);
        }
    }
    Bakeoff {
        orders: sequence.len(),
        orders_tested,
        held: held_total,
        scores: scores_of,
    }
}

#[cfg(test)]
mod tests {
    use rust_decimal::Decimal;

    use super::*;
    use crate::domain::money::{Money, Quantity};

    fn buy(product: i64, week: i64) -> Purchase {
        Purchase {
            product: ProductId::new(product).expect("id"),
            order_number: OrderNumber::parse(&format!("1{week:010}")).expect("order"),
            delivery_date: jiff::civil::date(2025, 1, 1)
                .saturating_add(jiff::Span::new().days(week.saturating_mul(7))),
            quantity: Quantity::parse("1").expect("qty"),
            price: Money::from_cents(579),
            units: Decimal::ONE,
        }
    }

    /// 40 weekly orders. Product 1 is in each order. Products 2, 3 and 4 take turns: each is
    /// in every third order.
    fn turns() -> Vec<Purchase> {
        (0..40)
            .flat_map(|week: i64| {
                [
                    buy(1, week),
                    buy(week.rem_euclid(3).saturating_add(2), week),
                ]
            })
            .collect()
    }

    #[test]
    fn a_rule_that_reads_the_days_lists_the_product_whose_turn_it_is_and_the_habit_rule_all() {
        let result = bake_off(&turns(), 9, 1);
        assert_eq!(
            (result.orders, result.orders_tested, result.held),
            (40, 9, 18)
        );
        let essentials = |rule: Rule| {
            let score = result
                .scores
                .iter()
                .find(|score| score.rule == rule)
                .expect("each rule has a score");
            (score.essentials.listed, score.essentials.right)
        };
        // The habit rule lists the four products for each order, and the order holds two.
        assert_eq!(essentials(Rule::Habit), (36, 18));
        // The two rules that read the days list the two that the order holds.
        assert_eq!(essentials(Rule::Traditional), (18, 18));
        assert_eq!(essentials(Rule::Bayes), (18, 18));
        // The sampled rule lists the two also, and not each of the others each time.
        let (listed, right) = essentials(Rule::Sampled);
        assert_eq!(right, 18);
        assert!(listed < 36, "{listed}");
    }

    #[test]
    fn one_seed_gives_one_result() {
        assert_eq!(bake_off(&turns(), 5, 7), bake_off(&turns(), 5, 7));
    }

    /// 40 weekly orders. Product 1 is in each order and product 2 in each second order, but
    /// for the weeks of `without`.
    fn every_second(without: &[i64]) -> Vec<Purchase> {
        (0..40)
            .flat_map(|week: i64| {
                let second =
                    (week.rem_euclid(2) == 0 && !without.contains(&week)).then(|| buy(2, week));
                std::iter::once(buy(1, week)).chain(second)
            })
            .collect()
    }

    fn essentials_of(result: &Bakeoff, rule: Rule) -> (usize, usize) {
        let score = result
            .scores
            .iter()
            .find(|score| score.rule == rule)
            .expect("each rule has a score");
        (score.essentials.listed, score.essentials.right)
    }

    #[test]
    fn a_product_is_an_essential_of_a_rule_at_a_score_of_a_quarter_and_not_below_it() {
        // Product 2 is in 10 of the latest 20 orders, and its usual gap is 14 days. One week
        // after a purchase half the gap has passed: a half times a half is a quarter, and
        // the product is listed, though the order does not hold it. Two weeks after, the
        // score is a half. So it is listed for each of the four orders, and two hold it.
        let at = bake_off(&every_second(&[]), 4, 1);
        assert_eq!(essentials_of(&at, Rule::Traditional), (8, 6));
        // Without the purchase of week 20 it is in 9 of the latest 20 orders: 0.45 times a
        // half is below a quarter, so it is left out one week after a purchase.
        let below = bake_off(&every_second(&[20]), 4, 1);
        assert_eq!(essentials_of(&below, Rule::Traditional), (6, 6));
        // The habit rule lists it each time in both histories.
        assert_eq!(essentials_of(&at, Rule::Habit), (8, 6));
        assert_eq!(essentials_of(&below, Rule::Habit), (8, 6));
    }

    #[test]
    fn a_history_without_two_orders_tests_nothing_and_a_short_one_tests_what_it_has() {
        let none = bake_off(&[], 60, 1);
        assert_eq!((none.orders, none.orders_tested, none.held), (0, 0, 0));
        assert_eq!(none.scores.len(), Rule::ALL.len());
        let one = bake_off(&[buy(1, 0)], 60, 1);
        assert_eq!((one.orders, one.orders_tested), (1, 0));
        // Three orders and sixty asked for: the first has no order before it.
        let three = bake_off(&[buy(1, 0), buy(1, 1), buy(1, 2)], 60, 1);
        assert_eq!((three.orders, three.orders_tested, three.held), (3, 2, 2));
        // No order asked for.
        assert_eq!(bake_off(&turns(), 0, 1).orders_tested, 0);
        for score in &three.scores {
            assert_eq!(score.at_lengths.len(), LIST_LENGTHS.len());
            // One product is all that a rule can list, whatever the length.
            assert!(score.at_lengths.iter().all(|tally| tally.listed == 2));
        }
    }

    #[test]
    fn the_buckets_of_the_days_end_on_the_seventh_day_of_each_week() {
        let buckets: Vec<usize> = [0, 7, 8, 14, 15, 21, 22, 400]
            .into_iter()
            .map(bucket)
            .collect();
        assert_eq!(buckets, [0, 0, 1, 1, 2, 2, 3, 3]);
        // A day before the last purchase, which a history in sequence does not have.
        assert_eq!(bucket(-1), 0);
    }

    #[test]
    fn a_count_is_drawn_toward_its_prior_with_the_weight_of_four_orders() {
        let count = |orders, held| Count { orders, held };
        // No order: the prior. Four orders that all held it and a prior of 0: a half.
        assert!((count(0, 0).chance(0.3) - 0.3).abs() < 1e-12);
        assert!((count(4, 4).chance(0.0) - 0.5).abs() < 1e-12);
        // Twelve orders, six held, prior 1: ten of sixteen.
        assert!((count(12, 6).chance(1.0) - 0.625).abs() < 1e-12);
    }

    #[test]
    fn the_sampled_chance_is_higher_when_the_usual_days_have_passed() {
        // The product was in an order each time 21 days had passed, and in none before.
        let candidate = |days_since| Candidate {
            product: ProductId::new(1).expect("id"),
            frequency: 0.3,
            days_since,
            usual_gap: Some(21),
            observations: (0..12)
                .flat_map(|_| [(7, false), (14, false), (21, true)])
                .collect(),
        };
        let chance = |days_since| sampled_chance(&candidate(days_since), 0.3, &mut Stream(5));
        let (early, due) = (chance(7), chance(21));
        assert!(early < ESSENTIAL_SCORE, "{early}");
        assert!(due > early + 0.2, "{early} {due}");
        assert!((0.0..=1.0).contains(&early) && (0.0..=1.0).contains(&due));
        // A product with no order after its first purchase has the chance of all products,
        // within what 400 samples of a wide prior give.
        let unknown = Candidate {
            observations: Vec::new(),
            ..candidate(7)
        };
        let alone = sampled_chance(&unknown, 0.3, &mut Stream(5));
        assert!((0.15..=0.55).contains(&alone), "{alone}");
    }

    #[test]
    fn the_numbers_of_the_sampler_stay_inside_their_range() {
        let mut stream = Stream(0);
        assert_eq!(stream.next(), 0xe220_a839_7b1d_cdaf);
        for _ in 0..1000 {
            let unit = stream.unit();
            assert!(unit > 0.0 && unit < 1.0, "{unit}");
        }
        // A large number does not overflow, and a small one is the plain formula.
        assert!((softplus(1000.0) - 1000.0).abs() < 1e-9);
        assert!(softplus(-1000.0) >= 0.0 && softplus(-1000.0) < 1e-9);
        assert!((softplus(0.5) - (1.0 + 0.5f64.exp()).ln()).abs() < 1e-12);
        assert!((logistic(0.0) - 0.5).abs() < 1e-12);
        assert!(logistic(-1000.0) >= 0.0 && logistic(1000.0) <= 1.0);
    }
}
