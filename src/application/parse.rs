//! `qm import`, second half: run the parsers over every stored message that waits in state
//! `fetched`, and write what they found.

use super::count;
use super::ports::{
    AliasRequest, AttemptRecord, Catalog, GroceryStore, OrderWrite, ParseAttempt, ParseFinish,
    ParserTag, PendingMessage, RawMessageStore, ReceiptParsing, ReceivedPages, StoreError,
};
use crate::domain::identity::{ALIAS_KEY_MAX_BYTES, normalize_for};
use crate::domain::receipt::{Anomaly, Receipt, reconcile};
use crate::domain::states::{Grocer, MessageKind, ParseOutcome, ParseState, Platform, SenderCheck};

/// The parser tag of an attempt that no parser took: the message has no stored HTML body, or
/// no parser recognized the layout.
const REFUSED: ParserTag = ParserTag {
    name: "refused",
    version: 1,
};

/// A row of the item table of a receipt that no parser rule read: where it is, why, and the
/// shape of its cells ([`Anomaly::shape`]). The shape holds no letter and no digit of the row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadRow {
    /// The order number of the receipt.
    pub order_number: String,
    /// The position of the row among the rows of the item table, from 0.
    pub row_index: usize,
    /// The reason of the anomaly, without a cell that it quotes.
    pub reason: String,
    /// Each cell of the row as its shape.
    pub shape: Vec<String>,
}

/// What one parse run did, as counts of messages. After a run that ends without an error,
/// `pending` is the sum of `not_in_this_run`, `left_for_later`, `parsed`, `partial`, `failed`
/// and `unsupported`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParseReport {
    /// How many messages of the platform waited when the run started: in state `fetched`,
    /// or with a last attempt that gave no order that reconciles.
    pub pending: usize,
    /// How many pending messages are of kind `placed`, `updated` or `unknown`. No parser
    /// reads these kinds yet; the messages stay in `fetched`.
    pub left_for_later: usize,
    /// How many receipts gave an order that reconciles: outcome `ok`.
    pub parsed: usize,
    /// How many receipts gave an order that does not reconcile: outcome `partial`.
    pub partial: usize,
    /// How many receipts have no stored HTML body, have a layout that a parser recognized and
    /// could not read, have amounts that cannot be added, or have a line whose name is too
    /// long for the key of an alias: outcome `failed`.
    pub failed: usize,
    /// How many receipts have a layout that no parser recognizes: outcome `unsupported`.
    pub unsupported: usize,
    /// How many attempts stored no order and no attempt record because the state or the
    /// version of the message changed after it was read. A product or an alias that such an
    /// attempt made before that write stays. The outcome of such an attempt is counted before the
    /// write, so the message is also in one of the four counts above.
    pub conflicts: usize,
    /// How many waiting messages have no page in this run: the import of this run did not
    /// read their mail, and the store holds no page. Nothing is written for them. An import
    /// that reads the mail again gives them a new attempt.
    pub not_in_this_run: usize,
    /// How many of them no parser has read yet: the state is `fetched`. To import their mail
    /// gives them their first attempt. The others had an attempt, and a new one changes
    /// their order only when the parser has changed.
    pub never_read: usize,
    /// Each row of the receipts of this run that no parser rule read, as its shape. No text
    /// of a row is in it.
    pub unread_rows: Vec<UnreadRow>,
    /// The anomalies of all the receipts counted in `parsed` and `partial`: the rows that no
    /// parser rule classified and the mismatches of the reconciliation.
    pub anomalies: usize,
}

impl ParseReport {
    /// How many receipts the run made an attempt over.
    pub fn attempts(&self) -> usize {
        self.parsed
            .saturating_add(self.partial)
            .saturating_add(self.failed)
            .saturating_add(self.unsupported)
    }
}

/// The second half of an import: for each stored receipt that waits, it runs the parsers,
/// reconciles the receipt, resolves each line to an alias, and writes the attempt with its
/// order in one transaction.
pub struct ParsePending<S, P>
where
    S: RawMessageStore + GroceryStore + Catalog,
    P: ReceiptParsing,
{
    store: S,
    parsers: P,
}

impl<S, P> ParsePending<S, P>
where
    S: RawMessageStore + GroceryStore + Catalog,
    P: ReceiptParsing,
{
    /// Builds the use case over the store and the receipt parsers.
    pub fn new(store: S, parsers: P) -> Self {
        Self { store, parsers }
    }

    /// Parses every waiting message of `platform` whose page this run has, oldest first: the
    /// page comes from `pages`, which the import of the same run read, and is not stored. A
    /// conflict on one message is counted and the run goes on.
    ///
    /// # Errors
    ///
    /// The run stops at the first error. The attempts written before it stay written.
    ///
    /// - [`StoreError::Database`] when the connection fails, or the statement that lists the
    ///   pending messages, one that resolves an alias, or one that writes an attempt fails.
    /// - [`StoreError::InvalidRow`] when a pending message or the identity of an alias is not
    ///   a value that the domain accepts.
    ///
    /// A [`StoreError::Conflict`] is not returned; it is counted in the report.
    pub async fn run(
        &self,
        platform: Platform,
        pages: &ReceivedPages,
    ) -> Result<ParseReport, StoreError> {
        let mut report = ParseReport::default();
        // Only a grocer has receipts that this run reads; the meals of a restaurant
        // platform have a run of their own.
        let Some(grocer) = platform.grocer() else {
            return Ok(report);
        };
        let pending = self.store.pending(platform).await?;
        report.pending = pending.len();
        for message in &pending {
            // No parser reads a kind other than a receipt, with or without its page.
            if message.kind != MessageKind::Receipt {
                count(&mut report.left_for_later);
                continue;
            }
            // The page of the mail, from this run. A row of before 2026-11-24 has a stored
            // page, which is read once, while the message was never parsed. A message that
            // has neither waits for an import that reads its mail again.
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
            match self.handle(message, grocer, page, &mut report).await {
                Ok(()) => {}
                Err(StoreError::Conflict { .. }) => count(&mut report.conflicts),
                Err(other) => return Err(other),
            }
        }
        Ok(report)
    }

    async fn handle(
        &self,
        message: &PendingMessage,
        grocer: Grocer,
        page: Option<&str>,
        report: &mut ParseReport,
    ) -> Result<(), StoreError> {
        match message.kind {
            MessageKind::Placed | MessageKind::Updated | MessageKind::Unknown => {
                // No parser for these kinds yet; they stay fetched for a later milestone.
                count(&mut report.left_for_later);
                return Ok(());
            }
            MessageKind::Receipt => {}
        }

        // A receipt without a DKIM pass is parsed all the same: the mailbox is the maintainer's
        // own, and the order is tagged non-verified instead (ADR 0008).
        let Some(html) = page else {
            count(&mut report.failed);
            return self
                .finish(
                    message,
                    REFUSED,
                    ParseOutcome::Failed,
                    Some("no HTML part".to_owned()),
                    None,
                )
                .await;
        };

        match self.parsers.parse(html) {
            ParseAttempt::Unsupported => {
                count(&mut report.unsupported);
                self.finish(
                    message,
                    REFUSED,
                    ParseOutcome::Unsupported,
                    Some("no parser recognizes this layout".to_owned()),
                    None,
                )
                .await
            }
            ParseAttempt::Failed { parser, error } => {
                count(&mut report.failed);
                self.finish(message, parser, ParseOutcome::Failed, Some(error), None)
                    .await
            }
            ParseAttempt::Parsed { parser, receipt } => {
                let mut receipt = *receipt;
                // A receipt whose amounts cannot be added was not read: it is a failed
                // attempt, like a receipt without a total, and no order is stored.
                let reconciliation = match reconcile(&receipt) {
                    Ok(reconciliation) => reconciliation,
                    Err(error) => {
                        count(&mut report.failed);
                        return self
                            .finish(
                                message,
                                parser,
                                ParseOutcome::Failed,
                                Some(format!(
                                    "the amounts of the receipt cannot be checked: {error}"
                                )),
                                None,
                            )
                            .await;
                    }
                };
                for issue in &reconciliation.line_issues {
                    receipt.anomalies.push(Anomaly {
                        row_index: 0,
                        cells: Vec::new(),
                        reason: format!(
                            "line {} prints {} but unit price times billed quantity is {}",
                            issue.line_no, issue.printed, issue.expected
                        ),
                    });
                }
                if !reconciliation.subtotal_matches {
                    receipt.anomalies.push(Anomaly {
                        row_index: 0,
                        cells: Vec::new(),
                        reason: format!(
                            "lines sum to {} but the subtotal is {}",
                            reconciliation.line_sum, receipt.totals.subtotal
                        ),
                    });
                }
                if !reconciliation.total_matches {
                    receipt.anomalies.push(Anomaly {
                        row_index: 0,
                        cells: Vec::new(),
                        reason: "the subtotal and its additions do not sum to the total".to_owned(),
                    });
                }
                // A parser leaves out a line whose name is too long to be the key of an
                // alias. This is the same limit for a parser that did not: the store would
                // refuse the alias, and each later run would stop at this message.
                if receipt
                    .lines
                    .iter()
                    .any(|line| !normalize_for(grocer, &line.raw_name).fits_an_alias())
                {
                    count(&mut report.failed);
                    return self
                        .finish(
                            message,
                            parser,
                            ParseOutcome::Failed,
                            Some(format!(
                                "a product name is longer than {ALIAS_KEY_MAX_BYTES} bytes"
                            )),
                            None,
                        )
                        .await;
                }
                let reconciled = reconciliation.reconciled();
                let outcome = if reconciled {
                    count(&mut report.parsed);
                    ParseOutcome::Ok
                } else {
                    count(&mut report.partial);
                    ParseOutcome::Partial
                };
                report.anomalies = report.anomalies.saturating_add(receipt.anomalies.len());
                // A row that no rule read, as its shape: the command can show it, and the
                // store keeps no cell of it. A mismatch of the amounts has no cells.
                for anomaly in receipt.anomalies.iter().filter(|a| !a.cells.is_empty()) {
                    report.unread_rows.push(UnreadRow {
                        order_number: receipt.order_number.to_string(),
                        row_index: anomaly.row_index,
                        reason: anomaly.reason_kind().to_owned(),
                        shape: anomaly.shape(),
                    });
                }

                let alias_ids = self.resolve_aliases(&receipt, grocer).await?;
                let order = OrderWrite {
                    grocer,
                    receipt: &receipt,
                    reconciled,
                    sender_check: SenderCheck::from_dkim_pass(message.dkim_pass),
                    alias_ids,
                };
                self.finish(message, parser, outcome, None, Some(order))
                    .await
            }
        }
    }

    async fn resolve_aliases(
        &self,
        receipt: &Receipt,
        grocer: Grocer,
    ) -> Result<Vec<super::ports::AliasId>, StoreError> {
        let mut ids = Vec::with_capacity(receipt.lines.len());
        for line in &receipt.lines {
            let normalized = normalize_for(grocer, &line.raw_name);
            let request = AliasRequest {
                grocer,
                normalized: &normalized,
                raw_name: &line.raw_name,
                sold_by: line.sold_by(),
                department: line.department.as_deref(),
                product_url_path: line.product_url_path.as_deref(),
            };
            ids.push(self.store.resolve_alias(&request).await?);
        }
        Ok(ids)
    }

    async fn finish(
        &self,
        message: &PendingMessage,
        parser: ParserTag,
        outcome: ParseOutcome,
        error: Option<String>,
        order: Option<OrderWrite<'_>>,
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
        let anomaly_count = order.as_ref().map_or(0, |o| {
            i32::try_from(o.receipt.anomalies.len()).unwrap_or(i32::MAX)
        });
        let finish = ParseFinish {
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
        };
        debug_assert!(matches!(
            finish.next_state,
            ParseState::Parsed | ParseState::Partial | ParseState::Failed | ParseState::Unsupported
        ));
        self.store.finish_parse(&finish).await
    }
}
