//! `qm import`, for a restaurant platform: run the parser of the platform over each receipt
//! that waits, and write the order with its dishes (ADR 0024). It follows the parse step of
//! the grocery receipts (`parse.rs`): one attempt row and one guarded transition for each
//! message, in one transaction with the order.

use super::count;
use super::ports::{
    AttemptRecord, MealAttempt, MealFinish, MealParsing, MealStore, MealWrite, ParserTag,
    PendingMessage, RawMessageStore, ReceivedPages, StoreError,
};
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
pub struct ParseMeals<S: RawMessageStore + MealStore, P: MealParsing> {
    store: S,
    parsers: P,
}

impl<S: RawMessageStore + MealStore, P: MealParsing> ParseMeals<S, P> {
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
                MessageKind::Placed | MessageKind::Updated | MessageKind::Unknown => {
                    count(&mut report.left_for_later);
                    continue;
                }
                MessageKind::Receipt => {}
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
        let Some(html) = page else {
            count(&mut report.failed);
            let error = Some("no HTML part".to_owned());
            return self
                .finish(message, REFUSED, ParseOutcome::Failed, error, 0, None)
                .await;
        };
        match self.parsers.parse(platform, html) {
            MealAttempt::Unsupported => {
                count(&mut report.unsupported);
                let error = Some("no parser reads this page".to_owned());
                self.finish(message, REFUSED, ParseOutcome::Unsupported, error, 0, None)
                    .await
            }
            MealAttempt::Failed { parser, error } => {
                count(&mut report.failed);
                self.finish(message, parser, ParseOutcome::Failed, Some(error), 0, None)
                    .await
            }
            MealAttempt::Parsed { parser, receipt } => {
                let Ok(sums) = receipt.dishes_sum_to_subtotal() else {
                    count(&mut report.failed);
                    let error = Some("the prices of the dishes cannot be added".to_owned());
                    return self
                        .finish(message, parser, ParseOutcome::Failed, error, 0, None)
                        .await;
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
                self.finish(message, parser, outcome, None, anomalies, Some(order))
                    .await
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
    ) -> Result<(), StoreError> {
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
