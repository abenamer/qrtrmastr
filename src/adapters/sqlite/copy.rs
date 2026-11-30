//! The one-time copy of the PostgreSQL store into the SQLite store (ADR 0032, step 3).
//!
//! PostgreSQL gives each row as one JSON list of numbers, texts and nulls: an amount as
//! whole cents, a quantity as whole thousandths, a time in the one form of this store, a
//! binary value as hexadecimal text. The copy binds each value to the insert of SQLite and
//! adds nothing. It goes with the PostgreSQL store in step 4.

use sqlx::postgres::PgPool;
use sqlx::sqlite::SqliteArguments;
use sqlx::{Sqlite, Transaction};

use super::{SqliteStore, database_error};
use crate::application::ports::StoreError;

/// The form of a time of PostgreSQL as this store writes it.
macro_rules! time_of {
    ($column:literal) => {
        concat!(
            "to_char(",
            $column,
            " at time zone 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')"
        )
    };
}

/// One table: its name, the statement of PostgreSQL that gives each row as a JSON list, and
/// the insert of SQLite that takes the values of the list in their order.
struct Table {
    name: &'static str,
    read: &'static str,
    write: &'static str,
}

/// The tables in an order in which each row finds the rows that it names.
const TABLES: &[Table] = &[
    Table {
        name: "raw_messages",
        read: concat!(
            "select json_build_array(id, platform, message_key, key_kind, ",
            time_of!("received_at"),
            ", kind, dkim_pass::int, order_number, encode(source_sha256, 'hex'), parse_state, \
             version, ",
            time_of!("imported_at"),
            ")::text from raw_messages order by id"
        ),
        write: "insert into raw_messages (id, platform, message_key, key_kind, received_at, \
                kind, dkim_pass, order_number, source_sha256, parse_state, version, imported_at) \
                values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, unhex(?9), ?10, ?11, ?12)",
    },
    Table {
        name: "parse_attempts",
        read: concat!(
            "select json_build_array(id, raw_message_id, parser_name, parser_version, outcome, \
             error, anomaly_count, ",
            time_of!("attempted_at"),
            ")::text from parse_attempts order by id"
        ),
        write: "insert into parse_attempts (id, raw_message_id, parser_name, parser_version, \
                outcome, error, anomaly_count, attempted_at) \
                values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    },
    Table {
        name: "products",
        read: concat!(
            "select json_build_array(id, display_name, size_text, sold_by, department, ",
            time_of!("created_at"),
            ")::text from products order by id"
        ),
        write: "insert into products (id, display_name, size_text, sold_by, department, \
                created_at) values (?1, ?2, ?3, ?4, ?5, ?6)",
    },
    Table {
        name: "product_aliases",
        read: "select json_build_array(id, name_norm, size_norm, product_url_path, product_id, \
               home_product_id, source, first_seen_raw_name)::text \
               from product_aliases order by id",
        write: "insert into product_aliases (id, name_norm, size_norm, product_url_path, \
                product_id, home_product_id, source, first_seen_raw_name) \
                values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    },
    Table {
        name: "grocery_orders",
        read: concat!(
            "select json_build_array(order_number, delivery_date::text, delivery_window, ",
            time_of!("placed_at"),
            ", receipt_raw_message_id, parser_name, parser_version, (subtotal * 100)::bigint, \
             (tax * 100)::bigint, (bottle_deposit * 100)::bigint, (delivery_fee * 100)::bigint, \
             (service_fee * 100)::bigint, (tip * 100)::bigint, (total * 100)::bigint, \
             reconciled::int, sender_check, ",
            time_of!("parsed_at"),
            ")::text from grocery_orders order by order_number"
        ),
        write: "insert into grocery_orders (order_number, delivery_date, delivery_window, \
                placed_at, receipt_raw_message_id, parser_name, parser_version, subtotal_cents, \
                tax_cents, bottle_deposit_cents, delivery_fee_cents, service_fee_cents, \
                tip_cents, total_cents, reconciled, sender_check, parsed_at) \
                values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
    },
    Table {
        name: "grocery_order_lines",
        read: "select json_build_array(id, order_number, line_no, department, raw_name, alias_id, \
               (qty_first * 1000)::bigint, (qty_second * 1000)::bigint, (weight * 1000)::bigint, \
               weight_unit, (unit_price * 100)::bigint, unit_price_per, \
               (options_price * 100)::bigint, (final_price * 100)::bigint, to_json(flags)::text, \
               (billed_qty * 1000)::bigint)::text \
               from grocery_order_lines order by id",
        write: "insert into grocery_order_lines (id, order_number, line_no, department, \
                raw_name, alias_id, qty_first_thousandths, qty_second_thousandths, \
                weight_thousandths, weight_unit, unit_price_cents, unit_price_per, \
                options_price_cents, final_price_cents, flags, billed_qty_thousandths) \
                values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
    },
    Table {
        name: "order_line_anomalies",
        // The cells of a row are text of a mail: the copy takes none (ADR 0021).
        read: "select json_build_array(id, raw_message_id, order_number, row_index, '[]'::text, reason, \
               resolved::int)::text from order_line_anomalies order by id",
        write: "insert into order_line_anomalies (id, raw_message_id, order_number, row_index, \
                raw_cells, reason, resolved) values (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    },
    Table {
        name: "product_preferences",
        read: concat!(
            "select json_build_array(product_id, muted::int, note, ",
            time_of!("updated_at"),
            ")::text from product_preferences order by product_id"
        ),
        write: "insert into product_preferences (product_id, muted, note, updated_at) \
                values (?1, ?2, ?3, ?4)",
    },
    Table {
        name: "list_additions",
        read: concat!(
            "select json_build_array(id, item_text, product_id, reason, added_on::text, ",
            time_of!("created_at"),
            ")::text from list_additions order by id"
        ),
        write: "insert into list_additions (id, item_text, product_id, reason, added_on, \
                created_at) values (?1, ?2, ?3, ?4, ?5, ?6)",
    },
    Table {
        name: "restaurant_orders",
        read: concat!(
            "select json_build_array(id, receipt_raw_message_id, platform, order_ref, \
             restaurant_name, ordered_on::text, (subtotal * 100)::bigint, (total * 100)::bigint, \
             reconciled::int, parser_name, parser_version, ",
            time_of!("parsed_at"),
            ")::text from restaurant_orders order by id"
        ),
        write: "insert into restaurant_orders (id, receipt_raw_message_id, platform, order_ref, \
                restaurant_name, ordered_on, subtotal_cents, total_cents, reconciled, \
                parser_name, parser_version, parsed_at) \
                values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
    },
    Table {
        name: "restaurant_order_lines",
        read: "select json_build_array(id, order_id, line_no, dish_name, detail, \
               (quantity * 1000)::bigint, (price * 100)::bigint)::text \
               from restaurant_order_lines order by id",
        write: "insert into restaurant_order_lines (id, order_id, line_no, dish_name, detail, \
                quantity_thousandths, price_cents) values (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    },
    Table {
        name: "shop_choices",
        read: concat!(
            "select json_build_array(platform, encode(name_sha256, 'hex'), name, food::int, ",
            time_of!("first_seen"),
            ")::text from shop_choices order by platform, name_sha256"
        ),
        write: "insert into shop_choices (platform, name_sha256, name, food, first_seen) \
                values (?1, unhex(?2), ?3, ?4, ?5)",
    },
    Table {
        name: "home_swaps",
        read: concat!(
            "select json_build_array(id, recipe_says, at_home, dietary::int, ",
            time_of!("created_at"),
            ")::text from home_swaps order by id"
        ),
        write: "insert into home_swaps (id, recipe_says, at_home, dietary, created_at) \
                values (?1, ?2, ?3, ?4, ?5)",
    },
];

/// How many rows the copy wrote into each table, in the order of the copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copied(pub Vec<(&'static str, u64)>);

fn bad_row(table: &'static str, reason: &'static str) -> StoreError {
    StoreError::InvalidRow {
        table,
        id: 0,
        reason: reason.to_owned(),
    }
}

/// Writes one row. Each value of the list is a whole number, a text or nothing.
async fn write_row(
    tx: &mut Transaction<'_, Sqlite>,
    table: &Table,
    row: &str,
) -> Result<(), StoreError> {
    let values: Vec<serde_json::Value> = serde_json::from_str(row)
        .map_err(|_| bad_row(table.name, "the row of PostgreSQL is no JSON list"))?;
    let mut insert: sqlx::query::Query<'_, Sqlite, SqliteArguments> = sqlx::query(table.write);
    for value in values {
        insert = match value {
            serde_json::Value::Null => insert.bind(None::<i64>),
            serde_json::Value::String(text) => insert.bind(text),
            serde_json::Value::Number(number) => insert.bind(
                number
                    .as_i64()
                    .ok_or_else(|| bad_row(table.name, "a number of the row is no whole number"))?,
            ),
            serde_json::Value::Bool(_)
            | serde_json::Value::Array(_)
            | serde_json::Value::Object(_) => {
                return Err(bad_row(
                    table.name,
                    "a value of the row is no number, no text and not nothing",
                ));
            }
        };
    }
    insert
        .execute(&mut **tx)
        .await
        .map_err(|e| database_error("write a copied row", e))?;
    Ok(())
}

impl SqliteStore {
    /// Copies each row of the PostgreSQL store into this store, in one transaction: all of
    /// it, or nothing. This store must have its schema and no message, no product, no shop
    /// and no swap.
    ///
    /// # Errors
    ///
    /// - [`StoreError::InvalidRow`] with the table `raw_messages` and the reason that the
    ///   store is not empty, when this store holds a row already; nothing is written.
    /// - [`StoreError::InvalidRow`] when a row of PostgreSQL has a value that is no whole
    ///   number, no text and not nothing; nothing is written.
    /// - [`StoreError::Database`] when a statement of either store fails; nothing is written.
    pub async fn copy_from_postgres(&self, postgres: &PgPool) -> Result<Copied, StoreError> {
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|e| database_error("begin", e))?;
        let (held,): (i64,) = sqlx::query_as(
            "select (select count(*) from raw_messages) + (select count(*) from products) \
                  + (select count(*) from shop_choices) + (select count(*) from home_swaps)",
        )
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| database_error("look for rows", e))?;
        if held != 0 {
            return Err(bad_row(
                "raw_messages",
                "the store to copy into is not empty",
            ));
        }
        let mut copied = Vec::new();
        for table in TABLES {
            let rows: Vec<(String,)> = sqlx::query_as(table.read)
                .fetch_all(postgres)
                .await
                .map_err(|e| database_error("read the rows of PostgreSQL", e))?;
            for (row,) in &rows {
                write_row(&mut tx, table, row).await?;
            }
            copied.push((table.name, u64::try_from(rows.len()).unwrap_or(u64::MAX)));
        }
        tx.commit().await.map_err(|e| database_error("commit", e))?;
        Ok(Copied(copied))
    }
}
