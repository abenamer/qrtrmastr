//! `qm import`, for a restaurant platform: run the parser of the platform over each receipt
//! that waits, and write the order with its dishes (ADR 0024). It follows the parse step of
//! the grocery receipts (`parse.rs`): one attempt row and one guarded transition for each
//! message, in one transaction with the order.

use super::count;
use super::ports::{
    AttemptRecord, MealAttempt, MealFinish, MealParsing, MealStore, MealWrite, MealWritten,
    ParserTag, PendingMessage, RawMessageStore, ReceivedPages, ShopChoice, ShopChoices, StoreError,
};
use crate::domain::meal::asks_which_shops_sell_food;
use crate::domain::states::{MessageKind, ParseOutcome, ParseState, Platform};

/// The parser tag of an attempt that no parser took.
const REFUSED: ParserTag = ParserTag {
    name: "refused",
    version: 1,
};

/// What one run over the receipts of a restaurant platform did, as counts of messages.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MealReport {
    /// How many messages of the platform waited when the run started.
    pub pending: usize,
    /// How many of them are no receipt. No parser reads these kinds.
    pub left_for_later: usize,
    /// How many receipts gave an order whose dishes sum to its subtotal, with no row that
    /// was not read: outcome `ok`.
    pub parsed: usize,
    /// How many receipts gave an order whose dishes do not sum to its subtotal, or with a
    /// dish row that was not read: outcome `partial`.
    pub partial: usize,
    /// How many receipts have no page, or a page that the parser knew and could not read, or
    /// amounts that cannot be added: outcome `failed`.
    pub failed: usize,
    /// How many receipts have a page that no parser of the platform reads.
    pub unsupported: usize,
    /// How many attempts wrote nothing because the message changed after it was read.
    pub conflicts: usize,
    /// How many waiting receipts have no page in this run: the run did not read their mail.
    pub not_in_this_run: usize,
    /// How many of them no parser has read yet: the state is `fetched`.
    pub never_read: usize,
    /// How many rows in the form of a dish were not read, over all receipts of the run.
    pub unread_rows: usize,
    /// How many receipts are of a shop that waits for the choice of the user: nothing is
    /// written for them, and they are read again when their mail is read again.
    pub waiting_for_a_choice: usize,
    /// How many receipts are of a shop that sells no food. No order is stored for them;
    /// they are among `unsupported`.
    pub no_food: usize,
    /// How many of the receipts that were read are a second mail of an order that another
    /// message has: the platform confirms an order and then sends its receipt. No second
    /// order is stored for them.
    pub second_mails: usize,
}

impl MealReport {
    /// How many receipts the run made an attempt over.
    pub fn attempts(&self) -> usize {
        self.parsed
            .saturating_add(self.partial)
            .saturating_add(self.failed)
            .saturating_add(self.unsupported)
    }
}

/// Parses the receipts of a restaurant platform that wait, from the pages of one import run.
pub struct ParseMeals<S: RawMessageStore + MealStore + ShopChoices, P: MealParsing> {
    store: S,
    parsers: P,
}

impl<S: RawMessageStore + MealStore + ShopChoices, P: MealParsing> ParseMeals<S, P> {
    /// Builds the use case from the store and the parsers of the restaurant platforms.
    pub fn new(store: S, parsers: P) -> Self {
        Self { store, parsers }
    }

    /// Parses each waiting receipt of `platform` whose page is in `pages`.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or a statement fails. The attempts
    ///   before it stay written.
    /// - [`StoreError::InvalidRow`] when a stored message is not a value that the domain
    ///   accepts, or its state permits no parse.
    pub async fn run(
        &self,
        platform: Platform,
        pages: &ReceivedPages,
    ) -> Result<MealReport, StoreError> {
        let mut report = MealReport::default();
        let pending = self.store.pending(platform).await?;
        report.pending = pending.len();
        for message in &pending {
            match message.kind {
                MessageKind::Placed | MessageKind::Updated => {
                    count(&mut report.left_for_later);
                    continue;
                }
                // The subject of an unsorted mail matched no rule. With its page, the
                // parser says whether it is an order; without it, the mail is left.
                MessageKind::Unknown if pages.get(&message.key).is_none() => {
                    count(&mut report.left_for_later);
                    continue;
                }
                MessageKind::Unknown | MessageKind::Receipt => {}
            }
            // The page of the mail, from this run; or the stored page of a row of before
            // 2026-11-24 that was never parsed.
            let page = match pages.get(&message.key) {
                Some(page) => page,
                None if message.parse_state == ParseState::Fetched
                    && message.body_html.is_some() =>
                {
                    message.body_html.as_deref()
                }
                None => {
                    count(&mut report.not_in_this_run);
                    if message.parse_state == ParseState::Fetched {
                        count(&mut report.never_read);
                    }
                    continue;
                }
            };
            match self.handle(platform, message, page, &mut report).await {
                Ok(()) => {}
                Err(StoreError::Conflict { .. }) => count(&mut report.conflicts),
                Err(other) => return Err(other),
            }
        }
        Ok(report)
    }

    async fn handle(
        &self,
        platform: Platform,
        message: &PendingMessage,
        page: Option<&str>,
        report: &mut MealReport,
    ) -> Result<(), StoreError> {
        let unsorted = message.kind == MessageKind::Unknown;
        let Some(html) = page else {
            if unsorted {
                count(&mut report.left_for_later);
                return Ok(());
            }
            count(&mut report.failed);
            let error = Some("no HTML part".to_owned());
            return self
                .finish(message, REFUSED, ParseOutcome::Failed, error, 0, None)
                .await
                .map(|_| ());
        };
        match self.parsers.parse(platform, html) {
            // An unsorted mail that is no order is what most of them are: an offer, a note
            // about a delivery. Nothing is written for it, and it stays as it is.
            MealAttempt::Unsupported if unsorted => {
                count(&mut report.left_for_later);
                Ok(())
            }
            MealAttempt::Unsupported => {
                count(&mut report.unsupported);
                let error = Some("no parser reads this page".to_owned());
                self.finish(message, REFUSED, ParseOutcome::Unsupported, error, 0, None)
                    .await
                    .map(|_| ())
            }
            MealAttempt::Failed { parser, error } => {
                count(&mut report.failed);
                self.finish(message, parser, ParseOutcome::Failed, Some(error), 0, None)
                    .await
                    .map(|_| ())
            }
            MealAttempt::Parsed { parser, receipt } => {
                // A platform whose shops are of many kinds: the user says which sell food.
                if asks_which_shops_sell_food(platform) {
                    match self.store.choice_of(platform, &receipt.restaurant).await? {
                        ShopChoice::Food => {}
                        ShopChoice::Waiting => {
                            count(&mut report.waiting_for_a_choice);
                            return Ok(());
                        }
                        ShopChoice::NoFood => {
                            count(&mut report.no_food);
                            count(&mut report.unsupported);
                            let error = Some("the shop sells no food".to_owned());
                            return self
                                .finish(message, parser, ParseOutcome::Unsupported, error, 0, None)
                                .await
                                .map(|_| ());
                        }
                    }
                }
                let Ok(sums) = receipt.dishes_sum_to_subtotal() else {
                    count(&mut report.failed);
                    let error = Some("the prices of the dishes cannot be added".to_owned());
                    return self
                        .finish(message, parser, ParseOutcome::Failed, error, 0, None)
                        .await
                        .map(|_| ());
                };
                report.unread_rows = report.unread_rows.saturating_add(receipt.unread_rows);
                let outcome = if sums && receipt.unread_rows == 0 {
                    count(&mut report.parsed);
                    ParseOutcome::Ok
                } else {
                    count(&mut report.partial);
                    ParseOutcome::Partial
                };
                // A receipt that prints no day has the day of its mail, in UTC.
                let ordered_on = receipt.ordered_on.unwrap_or_else(|| {
                    message
                        .received_at
                        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                        .date()
                });
                let anomalies = i32::try_from(receipt.unread_rows).unwrap_or(i32::MAX);
                let order = MealWrite {
                    receipt: &receipt,
                    platform,
                    ordered_on,
                    reconciled: sums,
                };
                let written = self
                    .finish(message, parser, outcome, None, anomalies, Some(order))
                    .await?;
                if written == MealWritten::SecondMail {
                    count(&mut report.second_mails);
                }
                Ok(())
            }
        }
    }

    async fn finish(
        &self,
        message: &PendingMessage,
        parser: ParserTag,
        outcome: ParseOutcome,
        error: Option<String>,
        anomaly_count: i32,
        order: Option<MealWrite<'_>>,
    ) -> Result<MealWritten, StoreError> {
        let next_state = message
            .parse_state
            .first_parse(outcome)
            .or_else(|_| message.parse_state.reparse(outcome))
            .map_err(|transition| StoreError::InvalidRow {
                table: "raw_messages",
                id: message.id.get(),
                reason: transition.to_string(),
            })?;
        self.store
            .finish_meal_parse(&MealFinish {
                message: message.id,
                expected_state: message.parse_state,
                expected_version: message.version,
                next_state,
                attempt: AttemptRecord {
                    parser,
                    outcome,
                    error,
                    anomaly_count,
                },
                order,
            })
            .await
    }
}
