//! The store ports of `SqliteStore` (ADR 0032). Each port operation is one specific
//! statement, or one transaction that this adapter owns (REAS-DATA-001, REAS-DATA-002).
//!
//! A transaction that writes begins with `BEGIN IMMEDIATE`: it takes the write lock at its
//! start and waits for another writer there, and does not fail in its middle.

use std::collections::HashSet;
use std::str::FromStr;

use jiff::Timestamp;
use jiff::civil::Date;
use sqlx::{Sqlite, Transaction};

use super::values::{
    cents, date, date_text, decimal_of_thousandths, invalid_row, money, now_text, quantity,
    shop_key, thousandths, time, time_text,
};
use super::{SqliteStore, database_error};
use crate::application::ports::{
    AliasOverview, AliasRequest, AttemptRecord, Catalog, Comparisons, GroceryStore, HomeSwaps,
    InsertOutcome, KeptRecipes, KnownShops, LeaveOuts, MealFinish, MealStore, MealWritten,
    NewAddition, NewLeaveOutEvent, NewPairAnswer, NewPairing, NewRawMessage, OrderLists,
    PairVerdict, ParseFinish, PendingMessage, ProductLabel, RawMessageStore, ShopChanged,
    ShopChoice, ShopChoices, ShoppingList, StoreError, UnpairedOrder, Usage,
};
use crate::domain::eaten::DishLine;
use crate::domain::ids::{
    AdditionId, AliasId, DaysAwayId, LeaveOutEventId, MessageKey, OrderListId, OrderNumber,
    ProductId, RawMessageId,
};
use crate::domain::leave_out::{DaysAway, Happened, LeaveOutEvent, Standing, StoredDaysAway};
use crate::domain::list::{Addition, ItemText};
use crate::domain::meal::MealName;
use crate::domain::merge::{AliasFacts, Move};
use crate::domain::money::Money;
use crate::domain::order_list::{
    NamedProduct, NewOrderList, NotBoughtLine, OpenDifferences, OrderLine, StoredOrderList,
};
use crate::domain::recipe_page::{DishName, ITEM_RULE_VERSION, ItemName, KeptRecipe, PageAddress};
use crate::domain::recommend::Purchase;
use crate::domain::states::{
    AddReason, BoughtBy, Grocer, KeyKind, LeaveOutEventKind, LeaveOutReason, ListOrigin,
    MessageKind, NotBoughtAnswer, OrderListState, PairAnswer, ParseState, Platform, SetAside,
    SoldBy, SyncKind,
};
use crate::domain::swap::Swap;

/// A line that the receipt does not have: number, text, product, latest answer, the purchase
/// that the person said it was bought by.
type NotBoughtRow = (i64, String, Option<i64>, Option<String>, Option<i64>);
/// A message that waits: id, key, kind of key, kind, DKIM, time, parse state, version.
type PendingRow = (i64, String, String, String, bool, String, String, i32);
/// A dish line: order, restaurant, day, dish, options, thousandths, cents.
type DishRow = (i64, String, String, String, Option<String>, i64, i64);
/// A product: id, name, size, way of selling, department, latest printed name.
type LabelRow = (
    i64,
    String,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
);

/// The time that a shop without food has as its first time: the store keeps no time of it.
const NO_TIME: &str = "1970-01-01T00:00:00.000000Z";

/// The key of a stored message from its two columns. A row read back is outside data
/// (REAS-SEC-002): a kind that the domain does not know, or a text that does not fit its
/// kind, makes the row invalid. The reason names the rule and never the text.
fn stored_key(id: i64, kind: &str, text: &str) -> Result<MessageKey, StoreError> {
    let kind = KeyKind::from_str(kind).map_err(|e| invalid_row("raw_messages", id, &e))?;
    MessageKey::from_parts(kind, text).map_err(|e| invalid_row("raw_messages", id, &e))
}

impl SqliteStore {
    /// Begins a transaction that writes.
    async fn begin(&self) -> Result<Transaction<'_, Sqlite>, StoreError> {
        self.pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|e| database_error("begin", e))
    }
}

/// The amount of an optional amount, as cents.
fn optional_cents(amount: Option<Money>) -> Result<Option<i64>, StoreError> {
    amount.map(cents).transpose()
}

impl RawMessageStore for SqliteStore {
    async fn newest_received_at(&self) -> Result<Option<jiff::Timestamp>, StoreError> {
        let (newest,): (Option<String>,) =
            sqlx::query_as("select max(received_at) from raw_messages")
                .fetch_one(&self.pool)
                .await
                .map_err(|e| database_error("find the newest message", e))?;
        newest
            .map(|text| time("raw_messages", 0, &text))
            .transpose()
    }

    async fn known_keys(&self) -> Result<HashSet<MessageKey>, StoreError> {
        let rows: Vec<(i64, String, String)> =
            sqlx::query_as("select id, key_kind, message_key from raw_messages")
                .fetch_all(&self.pool)
                .await
                .map_err(|e| database_error("list message keys", e))?;
        rows.into_iter()
            .map(|(id, kind, text)| stored_key(id, &kind, &text))
            .collect()
    }

    async fn insert(&self, message: &NewRawMessage) -> Result<InsertOutcome, StoreError> {
        let row: Option<(i64,)> = sqlx::query_as(
            "insert into raw_messages \
               (platform, message_key, key_kind, received_at, kind, dkim_pass, source_sha256, \
                imported_at) \
             values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
             on conflict do nothing \
             returning id",
        )
        .bind(message.platform.as_str())
        .bind(message.key.as_str())
        .bind(message.key.kind().as_str())
        .bind(time_text(message.received_at))
        .bind(message.kind.as_str())
        .bind(message.dkim_pass)
        .bind(&message.source_sha256[..])
        .bind(now_text())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| database_error("insert raw message", e))?;
        match row {
            Some((id,)) => Ok(InsertOutcome::Inserted(
                RawMessageId::new(id).map_err(|e| invalid_row("raw_messages", id, &e))?,
            )),
            None => Ok(InsertOutcome::AlreadyKnown),
        }
    }

    async fn pending(&self, platform: Platform) -> Result<Vec<PendingMessage>, StoreError> {
        let rows: Vec<PendingRow> = sqlx::query_as(
            "select id, message_key, key_kind, kind, dkim_pass, received_at, parse_state, version \
             from raw_messages \
             where platform = ?1 and parse_state in ('fetched', 'partial', 'failed', 'unsupported') \
             order by received_at, id",
        )
        .bind(platform.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("list pending messages", e))?;
        rows.into_iter()
            .map(
                |(
                    id,
                    message_key,
                    key_kind,
                    kind,
                    dkim_pass,
                    received_at,
                    parse_state,
                    version,
                )| {
                    let invalid = |e: &dyn std::fmt::Display| invalid_row("raw_messages", id, e);
                    Ok(PendingMessage {
                        id: RawMessageId::new(id).map_err(|e| invalid(&e))?,
                        key: stored_key(id, &key_kind, &message_key)?,
                        kind: MessageKind::from_str(&kind).map_err(|e| invalid(&e))?,
                        dkim_pass,
                        received_at: time("raw_messages", id, &received_at)?,
                        // This store has no page of a mail (ADR 0021): the import hands the
                        // page of a message to the parse step.
                        body_html: None,
                        parse_state: ParseState::from_str(&parse_state).map_err(|e| invalid(&e))?,
                        version,
                    })
                },
            )
            .collect()
    }
}

/// Writes the attempt of a parse inside the transaction of the parse.
async fn insert_attempt(
    tx: &mut Transaction<'_, Sqlite>,
    message_id: i64,
    attempt: &AttemptRecord,
) -> Result<(), StoreError> {
    sqlx::query(
        "insert into parse_attempts \
           (raw_message_id, parser_name, parser_version, outcome, error, anomaly_count, attempted_at) \
         values (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )
    .bind(message_id)
    .bind(attempt.parser.name)
    .bind(attempt.parser.version)
    .bind(attempt.outcome.as_str())
    .bind(&attempt.error)
    .bind(attempt.anomaly_count)
    .bind(now_text())
    .execute(&mut **tx)
    .await
    .map_err(|e| database_error("insert parse attempt", e))?;
    Ok(())
}

impl GroceryStore for SqliteStore {
    async fn finish_parse(&self, finish: &ParseFinish<'_>) -> Result<(), StoreError> {
        let mut tx = self.begin().await?;
        let message_id = finish.message.get();
        insert_attempt(&mut tx, message_id, &finish.attempt).await?;

        let mut order_number: Option<&str> = None;
        if let Some(order) = &finish.order {
            let receipt = order.receipt;
            let number = receipt.order_number.as_str();
            order_number = Some(number);
            sqlx::query(
                "delete from order_line_anomalies where order_number = ?1 or raw_message_id = ?2",
            )
            .bind(number)
            .bind(message_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| database_error("delete anomalies", e))?;
            // The order of an earlier attempt is written again in its place, and its lines
            // are made again. The row is not deleted: a pairing with an order list refers
            // to it, and the store refuses to delete a row that another row refers to.
            sqlx::query("delete from grocery_order_lines where order_number = ?1")
                .bind(number)
                .execute(&mut *tx)
                .await
                .map_err(|e| database_error("delete the lines of the order", e))?;
            sqlx::query(
                "insert into grocery_orders \
                   (order_number, delivery_date, delivery_window, receipt_raw_message_id, \
                    parser_name, parser_version, subtotal_cents, tax_cents, bottle_deposit_cents, \
                    delivery_fee_cents, service_fee_cents, tip_cents, total_cents, reconciled, \
                    sender_check, parsed_at, grocer, discount_cents) \
                 values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, \
                         ?17, ?18) \
                 on conflict (order_number) do update set \
                    delivery_date = excluded.delivery_date, \
                    delivery_window = excluded.delivery_window, \
                    receipt_raw_message_id = excluded.receipt_raw_message_id, \
                    parser_name = excluded.parser_name, \
                    parser_version = excluded.parser_version, \
                    subtotal_cents = excluded.subtotal_cents, tax_cents = excluded.tax_cents, \
                    bottle_deposit_cents = excluded.bottle_deposit_cents, \
                    delivery_fee_cents = excluded.delivery_fee_cents, \
                    service_fee_cents = excluded.service_fee_cents, \
                    tip_cents = excluded.tip_cents, total_cents = excluded.total_cents, \
                    reconciled = excluded.reconciled, sender_check = excluded.sender_check, \
                    parsed_at = excluded.parsed_at, grocer = excluded.grocer, \
                    discount_cents = excluded.discount_cents",
            )
            .bind(number)
            .bind(date_text(receipt.delivery_date))
            .bind(&receipt.delivery_window)
            .bind(message_id)
            .bind(finish.attempt.parser.name)
            .bind(finish.attempt.parser.version)
            .bind(cents(receipt.totals.subtotal)?)
            .bind(optional_cents(receipt.totals.tax)?)
            .bind(optional_cents(receipt.totals.bottle_deposit)?)
            .bind(optional_cents(receipt.totals.delivery_fee)?)
            .bind(optional_cents(receipt.totals.service_fee)?)
            .bind(optional_cents(receipt.totals.tip)?)
            .bind(cents(receipt.totals.total)?)
            .bind(order.reconciled)
            .bind(order.sender_check.as_str())
            .bind(now_text())
            .bind(order.grocer.as_str())
            .bind(optional_cents(receipt.totals.discount)?)
            .execute(&mut *tx)
            .await
            .map_err(|e| database_error("insert order", e))?;

            for (line, alias) in receipt.lines.iter().zip(&order.alias_ids) {
                let flags = serde_json::Value::from(line.flags.as_letters()).to_string();
                sqlx::query(
                    "insert into grocery_order_lines \
                       (order_number, line_no, department, raw_name, alias_id, \
                        qty_first_thousandths, qty_second_thousandths, weight_thousandths, \
                        weight_unit, unit_price_cents, unit_price_per, options_price_cents, \
                        final_price_cents, flags, billed_qty_thousandths) \
                     values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                )
                .bind(number)
                .bind(i32::try_from(line.line_no).unwrap_or(i32::MAX))
                .bind(&line.department)
                .bind(&line.raw_name)
                .bind(alias.get())
                .bind(thousandths(line.qty_first)?)
                .bind(thousandths(line.qty_second)?)
                .bind(
                    line.weight
                        .as_ref()
                        .map(|w| thousandths(w.value))
                        .transpose()?,
                )
                .bind(line.weight.as_ref().map(|w| w.unit.as_str()))
                .bind(line.unit_price.map(|u| cents(u.amount)).transpose()?)
                .bind(line.unit_price.map(|u| u.per.as_str()))
                .bind(optional_cents(line.options_price)?)
                .bind(cents(line.final_price)?)
                .bind(flags)
                .bind(thousandths(line.billed_qty())?)
                .execute(&mut *tx)
                .await
                .map_err(|e| database_error("insert order line", e))?;
            }
            for anomaly in &receipt.anomalies {
                // The store keeps the place and the reason of an anomaly and no cell of
                // the row (ADR 0021).
                sqlx::query(
                    "insert into order_line_anomalies \
                       (raw_message_id, order_number, row_index, raw_cells, reason) \
                     values (?1, ?2, ?3, '[]', ?4)",
                )
                .bind(message_id)
                .bind(number)
                .bind(i32::try_from(anomaly.row_index).unwrap_or(i32::MAX))
                .bind(&anomaly.reason)
                .execute(&mut *tx)
                .await
                .map_err(|e| database_error("insert anomaly", e))?;
            }
        }

        // The guarded transition (REAS-STATE-003): exactly one row, or nothing happened.
        let result = sqlx::query(
            "update raw_messages \
             set parse_state = ?1, version = version + 1, order_number = coalesce(?2, order_number) \
             where id = ?3 and parse_state = ?4 and version = ?5",
        )
        .bind(finish.next_state.as_str())
        .bind(order_number)
        .bind(message_id)
        .bind(finish.expected_state.as_str())
        .bind(finish.expected_version)
        .execute(&mut *tx)
        .await
        .map_err(|e| database_error("transition message", e))?;
        if result.rows_affected() != 1 {
            // Dropping the transaction rolls it back.
            return Err(StoreError::Conflict {
                message: finish.message,
                expected: finish.expected_state,
                version: finish.expected_version,
            });
        }
        tx.commit().await.map_err(|e| database_error("commit", e))
    }

    async fn purchases(&self, grocer: Grocer) -> Result<Vec<Purchase>, StoreError> {
        let rows: Vec<(i64, String, String, i64, i64)> = sqlx::query_as(
            "select u.product_id, u.order_number, u.delivery_date, u.billed_qty_thousandths, \
                    u.final_price_cents \
               from purchases u \
               join grocery_orders o on o.order_number = u.order_number \
               join products p on p.id = u.product_id \
              where o.grocer = ?1 and p.grocer = ?1",
        )
        .bind(grocer.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("list purchases", e))?;
        rows.into_iter()
            .map(|(id, order_number, delivery_date, billed, price)| {
                Ok(Purchase {
                    product: ProductId::new(id).map_err(|e| invalid_row("purchases", id, &e))?,
                    order_number: OrderNumber::parse_for(grocer, &order_number)
                        .map_err(|e| invalid_row("purchases", id, &e))?,
                    delivery_date: date("purchases", id, &delivery_date)?,
                    quantity: quantity("purchases", id, billed)?,
                    price: money("purchases", id, price)?,
                    units: decimal_of_thousandths(billed),
                })
            })
            .collect()
    }

    async fn delivery_dates(&self, grocer: Grocer) -> Result<Vec<Date>, StoreError> {
        let rows: Vec<(String,)> = sqlx::query_as(
            "select delivery_date from grocery_orders where grocer = ?1 order by delivery_date",
        )
        .bind(grocer.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("list delivery dates", e))?;
        rows.iter()
            .map(|(text,)| date("grocery_orders", 0, text))
            .collect()
    }

    async fn muted_products(&self) -> Result<HashSet<ProductId>, StoreError> {
        let rows: Vec<(i64,)> =
            sqlx::query_as("select product_id from product_preferences where muted = 1")
                .fetch_all(&self.pool)
                .await
                .map_err(|e| database_error("list muted products", e))?;
        rows.into_iter()
            .map(|(id,)| ProductId::new(id).map_err(|e| invalid_row("product_preferences", id, &e)))
            .collect()
    }
}

impl ShoppingList for SqliteStore {
    async fn add_addition(&self, addition: &NewAddition<'_>) -> Result<AdditionId, StoreError> {
        let (id,): (i64,) = sqlx::query_as(
            "insert into list_additions \
               (item_text, product_id, reason, added_on, created_at, grocer) \
             values (?1, ?2, ?3, ?4, ?5, ?6) returning id",
        )
        .bind(addition.item.as_str())
        .bind(addition.product.map(ProductId::get))
        .bind(addition.reason.as_str())
        .bind(date_text(addition.added_on))
        .bind(now_text())
        .bind(addition.grocer.as_str())
        .fetch_one(&self.pool)
        .await
        .map_err(|e| database_error("add an addition", e))?;
        AdditionId::new(id).map_err(|e| invalid_row("list_additions", id, &e))
    }

    async fn open_additions(&self, grocer: Grocer) -> Result<Vec<Addition>, StoreError> {
        // The next order of a grocer starts with the latest delivery of that grocer.
        let rows: Vec<(i64, String, Option<i64>, String, String)> = sqlx::query_as(
            "select id, item_text, product_id, reason, added_on from list_additions \
              where grocer = ?1 \
                and added_on >= coalesce( \
                      (select max(delivery_date) from grocery_orders where grocer = ?1), added_on) \
              order by added_on, id",
        )
        .bind(grocer.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("list open additions", e))?;
        rows.into_iter()
            .map(|(id, item, product, reason, added_on)| {
                let invalid = |e: &dyn std::fmt::Display| invalid_row("list_additions", id, e);
                Ok(Addition {
                    id: AdditionId::new(id).map_err(|e| invalid(&e))?,
                    item: ItemText::parse(&item).map_err(|e| invalid(&e))?,
                    product: product
                        .map(ProductId::new)
                        .transpose()
                        .map_err(|e| invalid(&e))?,
                    reason: reason.parse::<AddReason>().map_err(|e| invalid(&e))?,
                    added_on: date("list_additions", id, &added_on)?,
                })
            })
            .collect()
    }

    async fn drop_addition(&self, id: AdditionId) -> Result<bool, StoreError> {
        let done = sqlx::query("delete from list_additions where id = ?1")
            .bind(id.get())
            .execute(&self.pool)
            .await
            .map_err(|e| database_error("drop an addition", e))?;
        Ok(done.rows_affected() == 1)
    }
}

impl LeaveOuts for SqliteStore {
    async fn record_leave_out(
        &self,
        event: &NewLeaveOutEvent,
    ) -> Result<LeaveOutEventId, StoreError> {
        let now = now_text();
        let mut tx = self.begin().await?;
        if event.happened == Happened::TickBack {
            // The events of the next order: the ones of `open_leave_outs`.
            sqlx::query(
                "update leave_out_events set taken_back_at = ?1 \
                  where product_id = ?2 and taken_back_at is null \
                    and happened_on >= coalesce( \
                          (select max(o.delivery_date) from grocery_orders o \
                            where o.grocer = (select p.grocer from products p where p.id = ?2)), \
                          happened_on)",
            )
            .bind(&now)
            .bind(event.product.get())
            .execute(&mut *tx)
            .await
            .map_err(|e| database_error("take back the events of a product", e))?;
        }
        let (id,): (i64,) = sqlx::query_as(
            "insert into leave_out_events (product_id, kind, reason, happened_on, happened_at) \
             values (?1, ?2, ?3, ?4, ?5) returning id",
        )
        .bind(event.product.get())
        .bind(event.happened.kind().as_str())
        .bind(event.happened.reason().map(LeaveOutReason::as_str))
        .bind(date_text(event.on))
        .bind(&now)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| database_error("store an event of the question", e))?;
        tx.commit()
            .await
            .map_err(|e| database_error("commit an event of the question", e))?;
        LeaveOutEventId::new(id).map_err(|e| invalid_row("leave_out_events", id, &e))
    }

    async fn open_leave_outs(&self, grocer: Grocer) -> Result<Vec<LeaveOutEvent>, StoreError> {
        // An event is of the grocer of its product, and the next order of a grocer starts
        // with the latest delivery of that grocer.
        let rows: Vec<(i64, i64, String, Option<String>, String, bool)> = sqlx::query_as(
            "select e.id, e.product_id, e.kind, e.reason, e.happened_on, \
                    e.taken_back_at is not null \
               from leave_out_events e join products p on p.id = e.product_id \
              where p.grocer = ?1 \
                and e.happened_on >= coalesce( \
                      (select max(delivery_date) from grocery_orders where grocer = ?1), \
                      e.happened_on) \
              order by e.id",
        )
        .bind(grocer.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("list the events of the question", e))?;
        rows.into_iter()
            .map(|(id, product, kind, reason, on, taken_back)| {
                let invalid = |e: &dyn std::fmt::Display| invalid_row("leave_out_events", id, e);
                let kind = kind.parse::<LeaveOutEventKind>().map_err(|e| invalid(&e))?;
                let reason = reason
                    .map(|text| text.parse::<LeaveOutReason>())
                    .transpose()
                    .map_err(|e| invalid(&e))?;
                Ok(LeaveOutEvent {
                    id: LeaveOutEventId::new(id).map_err(|e| invalid(&e))?,
                    product: ProductId::new(product).map_err(|e| invalid(&e))?,
                    happened: Happened::from_parts(kind, reason).map_err(|e| invalid(&e))?,
                    on: date("leave_out_events", id, &on)?,
                    standing: if taken_back {
                        Standing::TakenBack
                    } else {
                        Standing::Stands
                    },
                })
            })
            .collect()
    }

    async fn record_days_away(&self, days: &DaysAway) -> Result<DaysAwayId, StoreError> {
        let (id,): (i64,) = sqlx::query_as(
            "insert into days_away (first_day, last_day, recorded_at) values (?1, ?2, ?3) returning id",
        )
        .bind(date_text(days.first()))
        .bind(days.last().map(date_text))
        .bind(now_text())
        .fetch_one(&self.pool)
        .await
        .map_err(|e| database_error("store the days away", e))?;
        DaysAwayId::new(id).map_err(|e| invalid_row("days_away", id, &e))
    }

    async fn change_days_away(&self, id: DaysAwayId, days: &DaysAway) -> Result<bool, StoreError> {
        let done = sqlx::query("update days_away set first_day = ?1, last_day = ?2 where id = ?3")
            .bind(date_text(days.first()))
            .bind(days.last().map(date_text))
            .bind(id.get())
            .execute(&self.pool)
            .await
            .map_err(|e| database_error("change the days away", e))?;
        Ok(done.rows_affected() == 1)
    }

    async fn drop_days_away(&self, id: DaysAwayId) -> Result<bool, StoreError> {
        let done = sqlx::query("delete from days_away where id = ?1")
            .bind(id.get())
            .execute(&self.pool)
            .await
            .map_err(|e| database_error("drop the days away", e))?;
        Ok(done.rows_affected() == 1)
    }

    async fn days_away_on(&self, day: Date) -> Result<Option<StoredDaysAway>, StoreError> {
        let row: Option<(i64, String, Option<String>)> = sqlx::query_as(
            "select id, first_day, last_day from days_away \
              where first_day <= ?1 and (last_day is null or last_day >= ?1) \
              order by id desc limit 1",
        )
        .bind(date_text(day))
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| database_error("read the days away", e))?;
        row.map(stored_days_away).transpose()
    }

    async fn next_days_away(&self, day: Date) -> Result<Option<StoredDaysAway>, StoreError> {
        // The days that hold the day are before the ones that start after it; of two rows
        // with one first day, the one that was stored last.
        let row: Option<(i64, String, Option<String>)> = sqlx::query_as(
            "select id, first_day, last_day from days_away \
              where last_day is null or last_day >= ?1 \
              order by first_day, id desc limit 1",
        )
        .bind(date_text(day))
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| database_error("read the next days away", e))?;
        row.map(stored_days_away).transpose()
    }
}

/// The days away of a stored row.
fn stored_days_away(
    (id, first, last): (i64, String, Option<String>),
) -> Result<StoredDaysAway, StoreError> {
    let first = date("days_away", id, &first)?;
    let last = last.map(|text| date("days_away", id, &text)).transpose()?;
    Ok(StoredDaysAway {
        id: DaysAwayId::new(id).map_err(|e| invalid_row("days_away", id, &e))?,
        days: DaysAway::new(first, last).map_err(|e| invalid_row("days_away", id, &e))?,
    })
}

/// One row of `order_lists`: the number, the grocer, the day, the time, the state, why the
/// list was set aside, and the time of "still coming".
type OrderListRow = (
    i64,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
);

impl SqliteStore {
    /// The lines of the list `id`, in their order.
    async fn order_lines(&self, id: i64) -> Result<Vec<OrderLine>, StoreError> {
        let rows: Vec<(String, String, Option<i64>, String)> = sqlx::query_as(
            "select line_text, quantity_text, product_id, origin from order_list_lines \
              where list_id = ?1 order by line_no",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("read the lines of an order list", e))?;
        rows.into_iter()
            .map(|(text, quantity, product, origin)| {
                let invalid = |e: &dyn std::fmt::Display| invalid_row("order_list_lines", id, e);
                let product = product
                    .map(ProductId::new)
                    .transpose()
                    .map_err(|e| invalid(&e))?;
                let origin = origin.parse::<ListOrigin>().map_err(|e| invalid(&e))?;
                OrderLine::new(&text, &quantity, product, origin).map_err(|e| invalid(&e))
            })
            .collect()
    }

    /// The stored list of one row of `order_lists`, with its lines.
    async fn stored_order_list(
        &self,
        (id, grocer, saved_on, saved_at, state, set_aside, still_coming_at): OrderListRow,
    ) -> Result<StoredOrderList, StoreError> {
        let invalid = |e: &dyn std::fmt::Display| invalid_row("order_lists", id, e);
        Ok(StoredOrderList {
            id: OrderListId::new(id).map_err(|e| invalid(&e))?,
            grocer: grocer.parse::<Grocer>().map_err(|e| invalid(&e))?,
            saved_on: date("order_lists", id, &saved_on)?,
            saved_at: time("order_lists", id, &saved_at)?,
            state: state.parse::<OrderListState>().map_err(|e| invalid(&e))?,
            set_aside: set_aside
                .map(|text| text.parse::<SetAside>())
                .transpose()
                .map_err(|e| invalid(&e))?,
            still_coming_at: still_coming_at
                .map(|text| time("order_lists", id, &text))
                .transpose()?,
            lines: self.order_lines(id).await?,
        })
    }
}

impl OrderLists for SqliteStore {
    async fn add_order_list(&self, list: &NewOrderList) -> Result<OrderListId, StoreError> {
        let mut tx = self.begin().await?;
        let (id,): (i64,) = sqlx::query_as(
            "insert into order_lists (saved_on, saved_at, state, grocer) \
             values (?1, ?2, ?3, ?4) returning id",
        )
        .bind(date_text(list.saved_on()))
        .bind(now_text())
        .bind(OrderListState::Waiting.as_str())
        .bind(list.grocer().as_str())
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| database_error("store an order list", e))?;
        for (line_no, line) in (1_i64..).zip(list.lines()) {
            sqlx::query(
                "insert into order_list_lines \
                 (list_id, line_no, line_text, quantity_text, product_id, origin) \
                 values (?1, ?2, ?3, ?4, ?5, ?6)",
            )
            .bind(id)
            .bind(line_no)
            .bind(line.text())
            .bind(line.quantity())
            .bind(line.product().map(ProductId::get))
            .bind(line.origin().as_str())
            .execute(&mut *tx)
            .await
            .map_err(|e| database_error("store a line of an order list", e))?;
        }
        tx.commit()
            .await
            .map_err(|e| database_error("commit an order list", e))?;
        OrderListId::new(id).map_err(|e| invalid_row("order_lists", id, &e))
    }

    async fn order_list(&self, id: OrderListId) -> Result<Option<StoredOrderList>, StoreError> {
        let row: Option<OrderListRow> = sqlx::query_as(
            "select id, grocer, saved_on, saved_at, state, set_aside, still_coming_at \
               from order_lists where id = ?1",
        )
        .bind(id.get())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| database_error("read an order list", e))?;
        match row {
            Some(row) => Ok(Some(self.stored_order_list(row).await?)),
            None => Ok(None),
        }
    }

    async fn waiting_order_lists(
        &self,
        grocer: Grocer,
    ) -> Result<Vec<StoredOrderList>, StoreError> {
        let rows: Vec<OrderListRow> = sqlx::query_as(
            "select id, grocer, saved_on, saved_at, state, set_aside, still_coming_at \
               from order_lists where state = ?1 and grocer = ?2 order by saved_on, id",
        )
        .bind(OrderListState::Waiting.as_str())
        .bind(grocer.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("list the order lists that wait", e))?;
        let mut lists = Vec::with_capacity(rows.len());
        for row in rows {
            lists.push(self.stored_order_list(row).await?);
        }
        Ok(lists)
    }

    async fn move_order_list(
        &self,
        id: OrderListId,
        to: OrderListState,
    ) -> Result<bool, StoreError> {
        // Only a list that waits changes: each other state is an end.
        let done = sqlx::query("update order_lists set state = ?1 where id = ?2 and state = ?3")
            .bind(to.as_str())
            .bind(id.get())
            .bind(OrderListState::Waiting.as_str())
            .execute(&self.pool)
            .await
            .map_err(|e| database_error("change the state of an order list", e))?;
        Ok(done.rows_affected() == 1)
    }

    async fn set_order_list_aside(
        &self,
        id: OrderListId,
        why: SetAside,
    ) -> Result<bool, StoreError> {
        let done = sqlx::query(
            "update order_lists set set_aside = ?1 \
              where id = ?2 and state = ?3 and set_aside is null",
        )
        .bind(why.as_str())
        .bind(id.get())
        .bind(OrderListState::Waiting.as_str())
        .execute(&self.pool)
        .await
        .map_err(|e| database_error("set an order list aside", e))?;
        Ok(done.rows_affected() == 1)
    }
}

/// The product of one row with its name.
fn named_product(
    (id, name, size): (i64, String, Option<String>),
) -> Result<NamedProduct, StoreError> {
    Ok(NamedProduct {
        id: ProductId::new(id).map_err(|e| invalid_row("products", id, &e))?,
        name,
        size,
    })
}

impl Comparisons for SqliteStore {
    async fn unpaired_orders(&self) -> Result<Vec<UnpairedOrder>, StoreError> {
        let rows: Vec<(String, String, String)> = sqlx::query_as(
            "select o.order_number, o.delivery_date, o.grocer from grocery_orders o \
              where not exists (select 1 from receipt_pairings p where p.order_number = o.order_number) \
              order by o.delivery_date, o.order_number",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("list the orders with no pairing", e))?;
        rows.into_iter()
            .map(|(number, day, grocer)| {
                let grocer = grocer
                    .parse::<Grocer>()
                    .map_err(|e| invalid_row("grocery_orders", 0, &e))?;
                Ok(UnpairedOrder {
                    order_number: OrderNumber::parse_for(grocer, &number)
                        .map_err(|e| invalid_row("grocery_orders", 0, &e))?,
                    grocer,
                    delivered_on: date("grocery_orders", 0, &day)?,
                })
            })
            .collect()
    }

    async fn products_of_order(
        &self,
        order: &OrderNumber,
    ) -> Result<Vec<NamedProduct>, StoreError> {
        let rows: Vec<(i64, String, Option<String>)> = sqlx::query_as(
            "select distinct p.id, p.display_name, p.size_text from purchases u \
               join products p on p.id = u.product_id \
              where u.order_number = ?1 order by p.id",
        )
        .bind(order.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("read the products of an order", e))?;
        rows.into_iter().map(named_product).collect()
    }

    async fn named_products(&self, ids: &[ProductId]) -> Result<Vec<NamedProduct>, StoreError> {
        let mut products = Vec::with_capacity(ids.len());
        for id in ids {
            let row: Option<(i64, String, Option<String>)> =
                sqlx::query_as("select id, display_name, size_text from products where id = ?1")
                    .bind(id.get())
                    .fetch_optional(&self.pool)
                    .await
                    .map_err(|e| database_error("read the name of a product", e))?;
            if let Some(row) = row {
                products.push(named_product(row)?);
            }
        }
        Ok(products)
    }

    async fn record_pairing(&self, pairing: &NewPairing<'_>) -> Result<bool, StoreError> {
        let now = now_text();
        let mut tx = self.begin().await?;
        if let Some((list, bought)) = pairing.list {
            // Only a list that waits gets a receipt; the same statement ends its wait.
            let moved =
                sqlx::query("update order_lists set state = ?1 where id = ?2 and state = ?3")
                    .bind(OrderListState::Received.as_str())
                    .bind(list.get())
                    .bind(OrderListState::Waiting.as_str())
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| database_error("give an order list its receipt", e))?;
            if moved.rows_affected() != 1 {
                return Ok(false);
            }
            for (line_no, by) in (1_i64..).zip(bought) {
                sqlx::query(
                    "update order_list_lines set bought_by = ?1 where list_id = ?2 and line_no = ?3",
                )
                .bind(by.map(BoughtBy::as_str))
                .bind(list.get())
                .bind(line_no)
                .execute(&mut *tx)
                .await
                .map_err(|e| database_error("store how a line was bought", e))?;
            }
            for (line_no, purchase) in pairing.instead {
                sqlx::query(
                    "update order_list_lines set bought_product_id = ?1 \
                      where list_id = ?2 and line_no = ?3 and bought_by is null",
                )
                .bind(purchase.get())
                .bind(list.get())
                .bind(line_no)
                .execute(&mut *tx)
                .await
                .map_err(|e| database_error("store the purchase that a line was bought by", e))?;
            }
        }
        sqlx::query(
            "insert into receipt_pairings (order_number, list_id, paired_at) values (?1, ?2, ?3)",
        )
        .bind(pairing.order_number.as_str())
        .bind(pairing.list.map(|(list, _)| list.get()))
        .bind(&now)
        .execute(&mut *tx)
        .await
        .map_err(|e| database_error("store the pairing of an order", e))?;
        for product in pairing.unlisted {
            sqlx::query(
                "insert into unlisted_purchases (order_number, product_id) values (?1, ?2)",
            )
            .bind(pairing.order_number.as_str())
            .bind(product.get())
            .execute(&mut *tx)
            .await
            .map_err(|e| database_error("store a purchase that was on no line", e))?;
        }
        tx.commit()
            .await
            .map_err(|e| database_error("commit the pairing of an order", e))?;
        Ok(true)
    }

    async fn record_without_list(&self, orders: &[OrderNumber]) -> Result<(), StoreError> {
        if orders.is_empty() {
            return Ok(());
        }
        let now = now_text();
        let mut tx = self.begin().await?;
        for order in orders {
            sqlx::query("insert into receipt_pairings (order_number, paired_at) values (?1, ?2)")
                .bind(order.as_str())
                .bind(&now)
                .execute(&mut *tx)
                .await
                .map_err(|e| database_error("mark an order as an order with no list", e))?;
        }
        tx.commit()
            .await
            .map_err(|e| database_error("commit the orders with no list", e))
    }

    async fn open_differences(&self, grocer: Grocer) -> Result<Vec<OpenDifferences>, StoreError> {
        let lists: Vec<(i64, String)> = sqlx::query_as(
            "select l.id, l.saved_on from receipt_pairings p \
               join order_lists l on l.id = p.list_id \
              where p.done_at is null and l.grocer = ?1 order by l.saved_on, l.id",
        )
        .bind(grocer.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("list the comparisons that are shown", e))?;
        let mut open = Vec::new();
        for (id, saved_on) in lists {
            // The latest answer of a line is the one with the largest number.
            let rows: Vec<NotBoughtRow> = sqlx::query_as(
                "select n.line_no, n.line_text, n.product_id, \
                        (select a.answer from order_list_answers a \
                          where a.list_id = n.list_id and a.line_no = n.line_no \
                          order by a.id desc limit 1), \
                        n.bought_product_id \
                   from order_list_lines n \
                  where n.list_id = ?1 and n.bought_by is null order by n.line_no",
            )
            .bind(id)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| database_error("read the lines that were not bought", e))?;
            if rows.is_empty() {
                continue;
            }
            let invalid = |e: &dyn std::fmt::Display| invalid_row("order_list_lines", id, e);
            let lines = rows
                .into_iter()
                .map(|(line_no, text, product, answer, instead)| {
                    Ok(NotBoughtLine {
                        line_no,
                        text,
                        product: product
                            .map(ProductId::new)
                            .transpose()
                            .map_err(|e| invalid(&e))?,
                        answer: answer
                            .map(|text| text.parse::<NotBoughtAnswer>())
                            .transpose()
                            .map_err(|e| invalid(&e))?,
                        bought_instead: instead
                            .map(ProductId::new)
                            .transpose()
                            .map_err(|e| invalid(&e))?,
                    })
                })
                .collect::<Result<Vec<_>, StoreError>>()?;
            open.push(OpenDifferences {
                list: OrderListId::new(id).map_err(|e| invalid_row("order_lists", id, &e))?,
                saved_on: date("order_lists", id, &saved_on)?,
                lines,
            });
        }
        Ok(open)
    }

    async fn unlisted_of(&self, list: OrderListId) -> Result<Vec<NamedProduct>, StoreError> {
        let rows: Vec<(i64, String, Option<String>)> = sqlx::query_as(
            "select p.id, p.display_name, p.size_text from receipt_pairings r \
               join unlisted_purchases u on u.order_number = r.order_number \
               join products p on p.id = u.product_id \
              where r.list_id = ?1 order by p.id",
        )
        .bind(list.get())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("read the purchases on no line of an order list", e))?;
        rows.into_iter().map(named_product).collect()
    }

    async fn answer_not_bought(
        &self,
        list: OrderListId,
        line_no: i64,
        answer: NotBoughtAnswer,
    ) -> Result<bool, StoreError> {
        // Only a line of a compared list that the receipt does not have, and that the
        // person did not put away, gets an answer.
        let done = sqlx::query(
            "insert into order_list_answers (list_id, line_no, answer, answered_at) \
             select n.list_id, n.line_no, ?3, ?4 from order_list_lines n \
               join receipt_pairings p on p.list_id = n.list_id \
              where n.list_id = ?1 and n.line_no = ?2 and n.bought_by is null \
                and n.bought_product_id is null and p.done_at is null",
        )
        .bind(list.get())
        .bind(line_no)
        .bind(answer.as_str())
        .bind(now_text())
        .execute(&self.pool)
        .await
        .map_err(|e| database_error("store the answer of a line that was not bought", e))?;
        Ok(done.rows_affected() == 1)
    }

    async fn answer_pair(&self, answer: &NewPairAnswer) -> Result<bool, StoreError> {
        let mut tx = self.begin().await?;
        // Only a line with a product that the program did not match, of a comparison that
        // is shown, and only a purchase of its receipt that was on no line and that no
        // other line of the list was bought by.
        let stored = sqlx::query(
            "insert into product_pair_answers \
               (grocer, listed_product_id, bought_product_id, answer, score_thousandths, source, answered_at) \
             select l.grocer, n.product_id, u.product_id, ?4, ?5, ?6, ?7 \
               from order_list_lines n \
               join order_lists l on l.id = n.list_id \
               join receipt_pairings p on p.list_id = n.list_id \
               join unlisted_purchases u on u.order_number = p.order_number \
              where n.list_id = ?1 and n.line_no = ?2 and u.product_id = ?3 \
                and n.bought_by is null and n.product_id is not null \
                and n.product_id <> u.product_id and p.done_at is null \
                and not exists (select 1 from order_list_lines o \
                                 where o.list_id = n.list_id and o.line_no <> n.line_no \
                                   and o.bought_product_id = u.product_id)",
        )
        .bind(answer.list.get())
        .bind(answer.line_no)
        .bind(answer.bought.get())
        .bind(answer.answer.as_str())
        .bind(i64::from(answer.closeness.thousandths()))
        .bind(answer.source.as_str())
        .bind(now_text())
        .execute(&mut *tx)
        .await
        .map_err(|e| database_error("store the answer about a pair of products", e))?;
        if stored.rows_affected() != 1 {
            return Ok(false);
        }
        let line = match answer.answer {
            PairAnswer::Yes => {
                "update order_list_lines set bought_product_id = ?3 \
                  where list_id = ?1 and line_no = ?2"
            }
            PairAnswer::No => {
                "update order_list_lines set bought_product_id = null \
                  where list_id = ?1 and line_no = ?2 and bought_product_id = ?3"
            }
        };
        sqlx::query(line)
            .bind(answer.list.get())
            .bind(answer.line_no)
            .bind(answer.bought.get())
            .execute(&mut *tx)
            .await
            .map_err(|e| database_error("store the purchase that a line was bought by", e))?;
        tx.commit()
            .await
            .map_err(|e| database_error("commit the answer about a pair of products", e))?;
        Ok(true)
    }

    async fn pair_answers(&self, grocer: Grocer) -> Result<Vec<PairVerdict>, StoreError> {
        // The latest answer of a pair is the one with the largest number, whichever of the
        // two products was on the list.
        let rows: Vec<(i64, i64, i64, String)> = sqlx::query_as(
            "select a.id, a.listed_product_id, a.bought_product_id, a.answer \
               from product_pair_answers a \
              where a.grocer = ?1 and a.id = ( \
                select max(b.id) from product_pair_answers b \
                 where b.grocer = a.grocer \
                   and min(b.listed_product_id, b.bought_product_id) \
                       = min(a.listed_product_id, a.bought_product_id) \
                   and max(b.listed_product_id, b.bought_product_id) \
                       = max(a.listed_product_id, a.bought_product_id)) \
              order by a.id",
        )
        .bind(grocer.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("read the answers about pairs of products", e))?;
        rows.into_iter()
            .map(|(id, one, other, answer)| {
                let invalid =
                    |e: &dyn std::fmt::Display| invalid_row("product_pair_answers", id, e);
                Ok(PairVerdict {
                    one: ProductId::new(one).map_err(|e| invalid(&e))?,
                    other: ProductId::new(other).map_err(|e| invalid(&e))?,
                    answer: answer.parse::<PairAnswer>().map_err(|e| invalid(&e))?,
                })
            })
            .collect()
    }

    async fn finish_differences(&self, list: OrderListId) -> Result<bool, StoreError> {
        let done = sqlx::query(
            "update receipt_pairings set done_at = ?1 where list_id = ?2 and done_at is null",
        )
        .bind(now_text())
        .bind(list.get())
        .execute(&self.pool)
        .await
        .map_err(|e| database_error("put the lines of a comparison away", e))?;
        Ok(done.rows_affected() == 1)
    }

    async fn say_still_coming(&self, list: OrderListId, at: Timestamp) -> Result<bool, StoreError> {
        let done =
            sqlx::query("update order_lists set still_coming_at = ?1 where id = ?2 and state = ?3")
                .bind(time_text(at))
                .bind(list.get())
                .bind(OrderListState::Waiting.as_str())
                .execute(&self.pool)
                .await
                .map_err(|e| database_error("store that an order is still coming", e))?;
        Ok(done.rows_affected() == 1)
    }
}

impl Usage for SqliteStore {
    async fn record_opening(&self, at: Timestamp) -> Result<(), StoreError> {
        sqlx::query("insert into window_openings (opened_at) values (?1)")
            .bind(time_text(at))
            .execute(&self.pool)
            .await
            .map_err(|e| database_error("store an opening of the window", e))?;
        Ok(())
    }

    async fn record_sync(&self, kind: SyncKind, at: Timestamp) -> Result<(), StoreError> {
        sqlx::query("insert into syncs (kind, ended_at) values (?1, ?2)")
            .bind(kind.as_str())
            .bind(time_text(at))
            .execute(&self.pool)
            .await
            .map_err(|e| database_error("store the end of a sync", e))?;
        Ok(())
    }

    async fn last_opening_before(&self, at: Timestamp) -> Result<Option<Timestamp>, StoreError> {
        // The texts of two times are in the order of the times: `time_text` writes each
        // with the same number of places.
        let row: Option<(i64, String)> = sqlx::query_as(
            "select id, opened_at from window_openings where opened_at < ?1 \
              order by opened_at desc, id desc limit 1",
        )
        .bind(time_text(at))
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| database_error("read the last opening of the window", e))?;
        row.map(|(id, text)| time("window_openings", id, &text))
            .transpose()
    }

    async fn last_sync(&self) -> Result<Option<Timestamp>, StoreError> {
        let row: Option<(i64, String)> = sqlx::query_as(
            "select id, ended_at from syncs order by ended_at desc, id desc limit 1",
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| database_error("read the end of the last sync", e))?;
        row.map(|(id, text)| time("syncs", id, &text)).transpose()
    }
}

impl HomeSwaps for SqliteStore {
    async fn swaps(&self) -> Result<Vec<Swap>, StoreError> {
        let rows: Vec<(i64, String, String, bool)> =
            sqlx::query_as("select id, recipe_says, at_home, dietary from home_swaps order by id")
                .fetch_all(&self.pool)
                .await
                .map_err(|e| database_error("list home swaps", e))?;
        rows.into_iter()
            .map(|(id, says, at_home, dietary)| {
                Swap::new(&says, &at_home, dietary).map_err(|e| invalid_row("home_swaps", id, &e))
            })
            .collect()
    }

    async fn put_swap(&self, swap: &Swap) -> Result<bool, StoreError> {
        let mut tx = self.begin().await?;
        let (known,): (bool,) =
            sqlx::query_as("select exists (select 1 from home_swaps where recipe_says = ?1)")
                .bind(swap.says())
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| database_error("look for the home swap", e))?;
        sqlx::query(
            "insert into home_swaps (recipe_says, at_home, dietary, created_at) \
             values (?1, ?2, ?3, ?4) \
             on conflict (recipe_says) do update \
             set at_home = excluded.at_home, dietary = excluded.dietary",
        )
        .bind(swap.says())
        .bind(swap.at_home())
        .bind(swap.dietary())
        .bind(now_text())
        .execute(&mut *tx)
        .await
        .map_err(|e| database_error("store home swap", e))?;
        tx.commit().await.map_err(|e| database_error("commit", e))?;
        Ok(!known)
    }

    async fn remove_swap(&self, says: &str) -> Result<bool, StoreError> {
        // The same form as a side of a swap has: one space between words, small letters.
        let says = says
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let removed = sqlx::query("delete from home_swaps where recipe_says = ?1")
            .bind(says)
            .execute(&self.pool)
            .await
            .map_err(|e| database_error("remove home swap", e))?
            .rows_affected();
        Ok(removed > 0)
    }
}

/// One row of `kept_recipes`: its number, the dish, the title, the address, what it makes
/// and the day it was read.
type KeptRecipeRow = (i64, String, String, String, Option<String>, String);

impl SqliteStore {
    /// The kept recipe of one row, with its lines. Each text goes through the constructors
    /// of the domain.
    async fn kept_recipe_of(&self, row: KeptRecipeRow) -> Result<KeptRecipe, StoreError> {
        let (id, dish, title, address, makes, read_on) = row;
        let lines: Vec<(String, Option<String>, bool)> = sqlx::query_as(
            "select line_text, item, corrected from kept_recipe_lines \
             where recipe_id = ?1 order by line_no",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("list the lines of a kept recipe", e))?;
        let dish = DishName::parse(&dish).map_err(|e| invalid_row("kept_recipes", id, &e))?;
        let address =
            PageAddress::parse(&address).map_err(|e| invalid_row("kept_recipes", id, &e))?;
        let read_on = date("kept_recipes", id, &read_on)?;
        KeptRecipe::new(dish, address, &title, makes.as_deref(), read_on, lines)
            .map_err(|e| invalid_row("kept_recipes", id, &e))
    }
}

impl KeptRecipes for SqliteStore {
    async fn keep(&self, recipe: &KeptRecipe) -> Result<bool, StoreError> {
        let mut tx = self.begin().await?;
        // The lines of the old recipe go with it: the foreign key removes them.
        let replaced = sqlx::query("delete from kept_recipes where dish_name = ?1")
            .bind(recipe.dish.as_str())
            .execute(&mut *tx)
            .await
            .map_err(|e| database_error("remove the kept recipe of before", e))?
            .rows_affected();
        let id = sqlx::query(
            "insert into kept_recipes (dish_name, title, address, makes, read_on, kept_at) \
             values (?1, ?2, ?3, ?4, ?5, ?6)",
        )
        .bind(recipe.dish.as_str())
        .bind(&recipe.title)
        .bind(recipe.address.as_str())
        .bind(recipe.makes.as_deref())
        .bind(date_text(recipe.read_on))
        .bind(now_text())
        .execute(&mut *tx)
        .await
        .map_err(|e| database_error("store a kept recipe", e))?
        .last_insert_rowid();
        for (line_no, line) in (1_i64..).zip(&recipe.lines) {
            sqlx::query(
                "insert into kept_recipe_lines \
                 (recipe_id, line_no, line_text, item, item_rule_version, corrected) \
                 values (?1, ?2, ?3, ?4, ?5, ?6)",
            )
            .bind(id)
            .bind(line_no)
            .bind(&line.text)
            .bind(line.item.as_ref().map(ItemName::as_str))
            .bind(i64::from(ITEM_RULE_VERSION))
            .bind(line.corrected)
            .execute(&mut *tx)
            .await
            .map_err(|e| database_error("store a line of a kept recipe", e))?;
        }
        tx.commit().await.map_err(|e| database_error("commit", e))?;
        Ok(replaced == 0)
    }

    async fn kept(&self, dish: &DishName) -> Result<Option<KeptRecipe>, StoreError> {
        let row: Option<KeptRecipeRow> = sqlx::query_as(
            "select id, dish_name, title, address, makes, read_on from kept_recipes \
             where dish_name = ?1",
        )
        .bind(dish.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| database_error("read a kept recipe", e))?;
        match row {
            Some(row) => Ok(Some(self.kept_recipe_of(row).await?)),
            None => Ok(None),
        }
    }

    async fn all_kept(&self) -> Result<Vec<KeptRecipe>, StoreError> {
        let rows: Vec<KeptRecipeRow> = sqlx::query_as(
            "select id, dish_name, title, address, makes, read_on from kept_recipes \
             order by dish_name",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("list the kept recipes", e))?;
        let mut recipes = Vec::with_capacity(rows.len());
        for row in rows {
            recipes.push(self.kept_recipe_of(row).await?);
        }
        Ok(recipes)
    }

    async fn correct_item(
        &self,
        dish: &DishName,
        line_no: usize,
        item: Option<&ItemName>,
    ) -> Result<bool, StoreError> {
        // A number that the store cannot hold is the number of no line.
        let Ok(line_no) = i64::try_from(line_no) else {
            return Ok(false);
        };
        let changed = sqlx::query(
            "update kept_recipe_lines set item = ?1, corrected = 1 \
             where line_no = ?2 \
             and recipe_id = (select id from kept_recipes where dish_name = ?3)",
        )
        .bind(item.map(ItemName::as_str))
        .bind(line_no)
        .bind(dish.as_str())
        .execute(&self.pool)
        .await
        .map_err(|e| database_error("correct the item of a line", e))?
        .rows_affected();
        Ok(changed == 1)
    }
}

// The key of a shop is the SHA-256 of its name in small letters, made by `shop_key`.
impl ShopChoices for SqliteStore {
    async fn choice_of(
        &self,
        platform: Platform,
        shop: &MealName,
    ) -> Result<ShopChoice, StoreError> {
        let key = shop_key(shop.as_str());
        sqlx::query(
            "insert into shop_choices (platform, name_sha256, name, first_seen) \
             values (?1, ?2, ?3, ?4) \
             on conflict (platform, name_sha256) do nothing",
        )
        .bind(platform.as_str())
        .bind(&key)
        .bind(shop.as_str())
        .bind(now_text())
        .execute(&self.pool)
        .await
        .map_err(|e| database_error("remember shop", e))?;
        let (food,): (Option<bool>,) = sqlx::query_as(
            "select food from shop_choices where platform = ?1 and name_sha256 = ?2",
        )
        .bind(platform.as_str())
        .bind(&key)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| database_error("read shop choice", e))?;
        Ok(match food {
            Some(true) => ShopChoice::Food,
            Some(false) => ShopChoice::NoFood,
            None => ShopChoice::Waiting,
        })
    }

    async fn choose(
        &self,
        platform: Platform,
        shop: &MealName,
        food: bool,
    ) -> Result<ShopChanged, StoreError> {
        let key = shop_key(shop.as_str());
        let mut tx = self.begin().await?;
        let (was_known,): (bool,) = sqlx::query_as(
            "select exists (select 1 from shop_choices where platform = ?1 and name_sha256 = ?2)",
        )
        .bind(platform.as_str())
        .bind(&key)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| database_error("look for the shop", e))?;
        // The name stays for a shop that sells food and goes for one that sells none, and
        // with it the time when the store saw the shop first.
        sqlx::query(
            "insert into shop_choices (platform, name_sha256, name, food, first_seen) \
             values (?1, ?2, ?3, ?4, ?5) \
             on conflict (platform, name_sha256) do update \
             set food = excluded.food, name = excluded.name, \
                 first_seen = case when excluded.food = 1 then shop_choices.first_seen \
                                   else excluded.first_seen end",
        )
        .bind(platform.as_str())
        .bind(&key)
        .bind(food.then(|| shop.as_str()))
        .bind(food)
        .bind(if food { now_text() } else { NO_TIME.to_owned() })
        .execute(&mut *tx)
        .await
        .map_err(|e| database_error("store shop choice", e))?;
        let mut orders_removed = 0;
        if !food {
            // The name of a restaurant is compared without regard to capitals here and not
            // in a statement: SQLite makes small letters of the letters of ASCII only.
            let orders: Vec<(i64, i64, String)> = sqlx::query_as(
                "select id, receipt_raw_message_id, restaurant_name from restaurant_orders \
                 where platform = ?1",
            )
            .bind(platform.as_str())
            .fetch_all(&mut *tx)
            .await
            .map_err(|e| database_error("list the orders of the platform", e))?;
            let wanted = shop.as_str().to_lowercase();
            for (order_id, message_id, _) in orders
                .iter()
                .filter(|(_, _, name)| name.to_lowercase() == wanted)
            {
                // The message of the order waits again: when the user says "food" later,
                // the next import reads it. A message in the state `parsed` is not read
                // again.
                sqlx::query(
                    "update raw_messages set parse_state = 'unsupported', version = version + 1 \
                     where id = ?1",
                )
                .bind(message_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| database_error("let the message of the shop wait again", e))?;
                let removed = sqlx::query("delete from restaurant_orders where id = ?1")
                    .bind(order_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| database_error("delete the order of a shop without food", e))?
                    .rows_affected();
                orders_removed = u64::saturating_add(orders_removed, removed);
            }
        }
        tx.commit().await.map_err(|e| database_error("commit", e))?;
        Ok(ShopChanged {
            was_known,
            orders_removed,
        })
    }

    async fn known_shops(&self, platform: Platform) -> Result<KnownShops, StoreError> {
        let mut rows: Vec<(Option<String>, Option<bool>, String)> =
            sqlx::query_as("select name, food, first_seen from shop_choices where platform = ?1")
                .bind(platform.as_str())
                .fetch_all(&self.pool)
                .await
                .map_err(|e| database_error("list shops", e))?;
        // By the name without regard to capitals, then by the time of the first receipt.
        rows.sort_by_cached_key(|(name, _, first_seen)| {
            (name.as_deref().map(str::to_lowercase), first_seen.clone())
        });
        let mut known = KnownShops::default();
        for (name, food, _) in rows {
            let parsed = |name: Option<String>| {
                MealName::parse(name.as_deref().unwrap_or_default())
                    .map_err(|e| invalid_row("shop_choices", 0, &e))
            };
            match food {
                Some(true) => known.food.push(parsed(name)?),
                None => known.waiting.push(parsed(name)?),
                Some(false) => known.no_food = known.no_food.saturating_add(1),
            }
        }
        Ok(known)
    }
}

impl MealStore for SqliteStore {
    async fn finish_meal_parse(&self, finish: &MealFinish<'_>) -> Result<MealWritten, StoreError> {
        let mut tx = self.begin().await?;
        let message_id = finish.message.get();
        insert_attempt(&mut tx, message_id, &finish.attempt).await?;

        let mut written = MealWritten::NoOrder;
        if let Some(order) = &finish.order {
            let receipt = order.receipt;
            // The order of a message is replaced: its dishes go with it.
            sqlx::query("delete from restaurant_orders where receipt_raw_message_id = ?1")
                .bind(message_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| database_error("delete restaurant order", e))?;
            // One order number of a platform is one order: when another message has it, no
            // row comes back, and this mail is a second mail of that order.
            let inserted: Option<(i64,)> = sqlx::query_as(
                "insert into restaurant_orders \
                   (receipt_raw_message_id, platform, order_ref, restaurant_name, ordered_on, \
                    subtotal_cents, total_cents, reconciled, parser_name, parser_version, parsed_at) \
                 values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11) \
                 on conflict (platform, order_ref) where order_ref is not null do nothing \
                 returning id",
            )
            .bind(message_id)
            .bind(order.platform.as_str())
            .bind(&receipt.order_ref)
            .bind(receipt.restaurant.as_str())
            .bind(date_text(order.ordered_on))
            .bind(cents(receipt.subtotal)?)
            .bind(optional_cents(receipt.total)?)
            .bind(order.reconciled)
            .bind(finish.attempt.parser.name)
            .bind(finish.attempt.parser.version)
            .bind(now_text())
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| database_error("insert restaurant order", e))?;
            // The dishes go with the order: a second mail of an order writes none.
            if let Some((order_id,)) = inserted {
                written = MealWritten::Order;
                for dish in &receipt.dishes {
                    sqlx::query(
                        "insert into restaurant_order_lines \
                           (order_id, line_no, dish_name, detail, quantity_thousandths, price_cents) \
                         values (?1, ?2, ?3, ?4, ?5, ?6)",
                    )
                    .bind(order_id)
                    .bind(i32::try_from(dish.line_no).unwrap_or(i32::MAX))
                    .bind(dish.name.as_str())
                    .bind(&dish.detail)
                    .bind(thousandths(dish.quantity)?)
                    .bind(cents(dish.price)?)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| database_error("insert restaurant order line", e))?;
                }
            } else {
                written = MealWritten::SecondMail;
            }
        }

        // The guarded transition (REAS-STATE-003): exactly one row, or nothing happened.
        let result = sqlx::query(
            "update raw_messages set parse_state = ?1, version = version + 1 \
             where id = ?2 and parse_state = ?3 and version = ?4",
        )
        .bind(finish.next_state.as_str())
        .bind(message_id)
        .bind(finish.expected_state.as_str())
        .bind(finish.expected_version)
        .execute(&mut *tx)
        .await
        .map_err(|e| database_error("transition message", e))?;
        if result.rows_affected() != 1 {
            // Dropping the transaction rolls it back.
            return Err(StoreError::Conflict {
                message: finish.message,
                expected: finish.expected_state,
                version: finish.expected_version,
            });
        }
        tx.commit().await.map_err(|e| database_error("commit", e))?;
        Ok(written)
    }

    async fn dish_lines(&self) -> Result<Vec<DishLine>, StoreError> {
        let rows: Vec<DishRow> = sqlx::query_as(
            "select o.id, o.restaurant_name, o.ordered_on, l.dish_name, l.detail, \
                    l.quantity_thousandths, l.price_cents \
             from restaurant_order_lines l join restaurant_orders o on o.id = l.order_id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("list dish lines", e))?;
        rows.into_iter()
            .map(|(id, restaurant, ordered_on, name, detail, qty, price)| {
                Ok(DishLine {
                    order: id,
                    restaurant,
                    ordered_on: date("restaurant_orders", id, &ordered_on)?,
                    name,
                    detail,
                    quantity: quantity("restaurant_order_lines", id, qty)?,
                    price: money("restaurant_order_lines", id, price)?,
                })
            })
            .collect()
    }
}

impl Catalog for SqliteStore {
    async fn resolve_alias(&self, request: &AliasRequest<'_>) -> Result<AliasId, StoreError> {
        let name_norm = request.normalized.name_norm.as_str();
        let size_norm = request.normalized.size_norm.as_str();
        // One transaction that holds the write lock from its start: no other writer makes
        // the same alias between the look and the insert.
        let mut tx = self.begin().await?;
        let existing: Option<(i64,)> = sqlx::query_as(
            "select id from product_aliases \
             where grocer = ?3 and name_norm = ?1 and size_norm = ?2",
        )
        .bind(name_norm)
        .bind(size_norm)
        .bind(request.grocer.as_str())
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| database_error("find alias", e))?;
        if let Some((id,)) = existing {
            return AliasId::new(id).map_err(|e| invalid_row("product_aliases", id, &e));
        }
        let (product_id,): (i64,) = sqlx::query_as(
            "insert into products \
               (display_name, size_text, sold_by, department, created_at, grocer) \
             values (?1, ?2, ?3, ?4, ?5, ?6) returning id",
        )
        .bind(&request.normalized.display_name)
        .bind(&request.normalized.size_text)
        .bind(request.sold_by.as_str())
        .bind(request.department)
        .bind(now_text())
        .bind(request.grocer.as_str())
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| database_error("insert product", e))?;
        let (id,): (i64,) = sqlx::query_as(
            "insert into product_aliases \
               (name_norm, size_norm, product_url_path, product_id, home_product_id, source, \
                first_seen_raw_name, grocer) \
             values (?1, ?2, ?3, ?4, ?4, 'auto', ?5, ?6) returning id",
        )
        .bind(name_norm)
        .bind(size_norm)
        .bind(request.product_url_path)
        .bind(product_id)
        .bind(request.raw_name)
        .bind(request.grocer.as_str())
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| database_error("insert alias", e))?;
        tx.commit().await.map_err(|e| database_error("commit", e))?;
        AliasId::new(id).map_err(|e| invalid_row("product_aliases", id, &e))
    }

    async fn product_labels(&self, grocer: Grocer) -> Result<Vec<ProductLabel>, StoreError> {
        let rows: Vec<LabelRow> = sqlx::query_as(
            "select p.id, p.display_name, p.size_text, p.sold_by, p.department, \
                        (select l.raw_name from grocery_order_lines l \
                           join product_aliases a on a.id = l.alias_id \
                           join grocery_orders o on o.order_number = l.order_number \
                          where a.product_id = p.id \
                          order by o.delivery_date desc, l.line_no limit 1) as latest_raw_name \
                 from products p where p.grocer = ?1 order by p.id",
        )
        .bind(grocer.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("list product labels", e))?;
        rows.into_iter()
            .map(
                |(id, display_name, size_text, sold_by, department, latest_raw_name)| {
                    Ok(ProductLabel {
                        id: ProductId::new(id).map_err(|e| invalid_row("products", id, &e))?,
                        latest_raw_name: latest_raw_name.unwrap_or_else(|| display_name.clone()),
                        display_name,
                        size_text,
                        sold_by: sold_by
                            .parse::<SoldBy>()
                            .map_err(|e| invalid_row("products", id, &e))?,
                        department,
                    })
                },
            )
            .collect()
    }

    async fn alias_overviews(&self, grocer: Grocer) -> Result<Vec<AliasOverview>, StoreError> {
        #[derive(sqlx::FromRow)]
        struct AliasRow {
            id: i64,
            product_id: i64,
            home_product_id: i64,
            name_norm: String,
            size_norm: String,
            first_seen_raw_name: String,
            sold_by: String,
            orders: i64,
            first: Option<String>,
            last: Option<String>,
        }
        let rows: Vec<AliasRow> = sqlx::query_as(
            "select a.id, a.product_id, a.home_product_id, a.name_norm, a.size_norm, \
                    a.first_seen_raw_name, h.sold_by, \
                    count(distinct l.order_number) as orders, \
                    min(o.delivery_date) as first, max(o.delivery_date) as last \
             from product_aliases a \
             join products h on h.id = a.home_product_id \
             left join grocery_order_lines l on l.alias_id = a.id \
             left join grocery_orders o on o.order_number = l.order_number \
             where a.grocer = ?1 \
             group by a.id, h.sold_by order by a.id",
        )
        .bind(grocer.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("list aliases", e))?;
        rows.into_iter()
            .map(|row| {
                let id = row.id;
                let invalid = |e: &dyn std::fmt::Display| invalid_row("product_aliases", id, e);
                let day = |text: Option<String>| {
                    text.map(|text| date("product_aliases", id, &text))
                        .transpose()
                };
                Ok(AliasOverview {
                    facts: AliasFacts {
                        alias: AliasId::new(id).map_err(|e| invalid(&e))?,
                        product: ProductId::new(row.product_id).map_err(|e| invalid(&e))?,
                        home: ProductId::new(row.home_product_id).map_err(|e| invalid(&e))?,
                        name_norm: row.name_norm,
                        size_norm: row.size_norm,
                        sold_by: row.sold_by.parse::<SoldBy>().map_err(|e| invalid(&e))?,
                    },
                    printed_name: row.first_seen_raw_name,
                    orders: u64::try_from(row.orders).unwrap_or(0),
                    first: day(row.first)?,
                    last: day(row.last)?,
                })
            })
            .collect()
    }

    async fn move_aliases(&self, moves: &[Move]) -> Result<(), StoreError> {
        let mut tx = self.begin().await?;
        for change in moves {
            // An alias moves to a product of its own grocer only (ADR 0041).
            let other_grocer: Option<(i64,)> = sqlx::query_as(
                "select 1 from product_aliases a join products p on p.id = ?2 \
                  where a.id = ?1 and a.grocer <> p.grocer",
            )
            .bind(change.alias.get())
            .bind(change.to.get())
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| database_error("compare the grocers of a move", e))?;
            if other_grocer.is_some() {
                return Err(StoreError::InvalidRow {
                    table: "product_aliases",
                    id: change.alias.get(),
                    reason: "the product of the move is of another grocer".to_owned(),
                });
            }
            let done = sqlx::query("update product_aliases set product_id = ?2 where id = ?1")
                .bind(change.alias.get())
                .bind(change.to.get())
                .execute(&mut *tx)
                .await
                .map_err(|e| database_error("move alias", e))?
                .rows_affected();
            if done != 1 {
                // The alias was there when the plan was made. Nothing is committed.
                return Err(StoreError::InvalidRow {
                    table: "product_aliases",
                    id: change.alias.get(),
                    reason: "the alias to move is not in the store".to_owned(),
                });
            }
        }
        tx.commit().await.map_err(|e| database_error("commit", e))
    }
}
