//! `qm outline`: the layouts of the mail of one platform, as masked outlines. It reads the
//! mail and stores nothing. It is the way to see what a receipt of a platform looks like
//! before its parser exists: the store keeps no text of a mail (ADR 0021).

use std::collections::{BTreeMap, BTreeSet};

use jiff::Timestamp;

use super::ports::{MailError, MailReader, MailSource, Prepared};
use crate::domain::outline::layout_of;
use crate::domain::states::{MessageKind, Platform};

/// One line of the outline of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageLine {
    /// The masked text of the line.
    pub text: String,
    /// The pattern of the line: equal for two lines of one kind.
    pub pattern: String,
}

/// The messages whose pages have the same line patterns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// How many messages have this layout.
    pub messages: u64,
    /// The moment of the `Date` header of the earliest of them.
    pub first: Timestamp,
    /// The moment of the latest.
    pub last: Timestamp,
    /// The masked lines of the first such message that the run read.
    pub example: Vec<String>,
}

/// What an outline run found.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OutlineReport {
    /// The messages that the source gave.
    pub read: u64,
    /// The messages of the platform and the kind that were asked for.
    pub matched: u64,
    /// Those of them with no HTML body and no text body.
    pub without_page: u64,
    /// The messages that could not be read as mail.
    pub malformed: u64,
    /// The layouts, the one with the most messages first.
    pub layouts: Vec<Layout>,
    /// Each line pattern with the number of messages that have a line of it, the pattern of
    /// the most messages first. Two receipts of one design differ in the lines that are
    /// there for some orders only, such as a discount, so they are two layouts; the patterns
    /// show what the design has in each receipt and what in some.
    pub patterns: Vec<(String, u64)>,
}

/// Reads mail and groups the pages of one platform by layout. It writes nothing.
pub struct OutlineMail<M: MailSource, R: MailReader, F: Fn(&str) -> Vec<PageLine>> {
    source: M,
    reader: R,
    outline: F,
}

impl<M: MailSource, R: MailReader, F: Fn(&str) -> Vec<PageLine>> OutlineMail<M, R, F> {
    /// Builds the use case from the source of the mail, the reader that classifies a
    /// message, and the function that gives the masked lines of a page.
    pub fn new(source: M, reader: R, outline: F) -> Self {
        Self {
            source,
            reader,
            outline,
        }
    }

    /// The layouts of the messages of `platform` and `kind`.
    ///
    /// # Errors
    ///
    /// [`MailError::Read`] when the source cannot be read; it is the last item of the stream.
    pub async fn run(
        &self,
        platform: Platform,
        kind: MessageKind,
    ) -> Result<OutlineReport, MailError> {
        let mut report = OutlineReport::default();
        let mut layouts: BTreeMap<BTreeSet<String>, Layout> = BTreeMap::new();
        let mut patterns: BTreeMap<String, u64> = BTreeMap::new();
        let mut stream = self.source.messages();
        while let Some(raw) = stream.recv().await {
            let raw = raw?;
            report.read = report.read.saturating_add(1);
            let message = match self.reader.prepare(&raw) {
                Ok(Prepared::Message(message)) => message,
                Ok(Prepared::OtherSender { .. }) => continue,
                Err(_) => {
                    report.malformed = report.malformed.saturating_add(1);
                    continue;
                }
            };
            if message.record.platform != platform || message.record.kind != kind {
                continue;
            }
            report.matched = report.matched.saturating_add(1);
            let Some(html) = message.html else {
                report.without_page = report.without_page.saturating_add(1);
                continue;
            };
            let lines = (self.outline)(&html);
            let at = message.record.received_at;
            let key = layout_of(lines.iter().map(|line| line.pattern.clone()));
            for pattern in &key {
                let messages = patterns.entry(pattern.clone()).or_default();
                *messages = messages.saturating_add(1);
            }
            layouts
                .entry(key)
                .and_modify(|layout| {
                    layout.messages = layout.messages.saturating_add(1);
                    layout.first = layout.first.min(at);
                    layout.last = layout.last.max(at);
                })
                .or_insert_with(|| Layout {
                    messages: 1,
                    first: at,
                    last: at,
                    example: lines.into_iter().map(|line| line.text).collect(),
                });
        }
        report.layouts = layouts.into_values().collect();
        report.patterns = patterns.into_iter().collect();
        report
            .patterns
            .sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        // The most messages first; for the same number, the layout that was seen last.
        report
            .layouts
            .sort_by(|a, b| b.messages.cmp(&a.messages).then(b.last.cmp(&a.last)));
        Ok(report)
    }
}
