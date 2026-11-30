-- The schema of the store in SQLite (ADR 0032): what migrations 0001 to 0011 of the
-- PostgreSQL store make, in the types of SQLite, without the columns that ADR 0021 emptied
-- (the subject and the body of a mail).
--
-- An amount of money is a whole number of cents; a quantity is a whole number of
-- thousandths. SQLite has no exact decimal type, and a whole number is exact
-- (REAS-RUST-008). A date is the text YYYY-MM-DD and a time is the text of RFC 3339 in UTC,
-- which sort as text in the order of time. A truth value is 0 or 1. Each table is STRICT:
-- SQLite refuses a value of another type.

create table raw_messages (
  id             integer primary key,
  platform       text not null,
  message_key    text not null unique,
  key_kind       text not null,
  received_at    text not null,
  kind           text not null,
  dkim_pass      integer not null,
  order_number   text,
  source_sha256  blob not null unique,
  parse_state    text not null default 'fetched',
  version        integer not null default 0,
  imported_at    text not null,
  constraint raw_messages_platform_check
    check (platform in ('freshdirect', 'seamless', 'grubhub', 'toast', 'square', 'clover', 'doordash')),
  constraint raw_messages_key_kind_check    check (key_kind in ('message_id', 'sha256')),
  constraint raw_messages_kind_check        check (kind in ('placed', 'updated', 'receipt', 'unknown')),
  constraint raw_messages_parse_state_check check (parse_state in ('fetched', 'parsed', 'partial', 'failed', 'unsupported')),
  constraint raw_messages_dkim_pass_check   check (dkim_pass in (0, 1))
) strict;

create index raw_messages_state_received_idx on raw_messages (platform, parse_state, received_at);
create index raw_messages_order_number_idx on raw_messages (order_number);

create table parse_attempts (
  id              integer primary key,
  raw_message_id  integer not null references raw_messages (id),
  parser_name     text not null,
  parser_version  integer not null,
  outcome         text not null,
  error           text,
  anomaly_count   integer not null default 0,
  attempted_at    text not null,
  constraint parse_attempts_outcome_check check (outcome in ('ok', 'partial', 'failed', 'unsupported'))
) strict;

create index parse_attempts_message_idx on parse_attempts (raw_message_id, attempted_at desc);

create table grocery_orders (
  order_number            text primary key,
  delivery_date           text not null,
  delivery_window         text,
  placed_at               text,
  receipt_raw_message_id  integer not null references raw_messages (id),
  parser_name             text not null,
  parser_version          integer not null,
  subtotal_cents          integer not null,
  tax_cents               integer,
  bottle_deposit_cents    integer,
  delivery_fee_cents      integer,
  service_fee_cents       integer,
  tip_cents               integer,
  total_cents             integer not null,
  reconciled              integer not null,
  sender_check            text not null default 'verified',
  parsed_at               text not null,
  constraint grocery_orders_sender_check_check check (sender_check in ('verified', 'non-verified')),
  constraint grocery_orders_reconciled_check   check (reconciled in (0, 1))
) strict;

create index grocery_orders_delivery_date_idx on grocery_orders (delivery_date);

create table products (
  id            integer primary key,
  display_name  text not null,
  size_text     text,
  sold_by       text not null,
  department    text,
  created_at    text not null,
  constraint products_sold_by_check check (sold_by in ('each', 'weight'))
) strict;

create table product_aliases (
  id                   integer primary key,
  name_norm            text not null,
  size_norm            text not null default '',
  product_url_path     text,
  product_id           integer not null references products (id),
  home_product_id      integer not null references products (id),
  source               text not null,
  first_seen_raw_name  text not null,
  unique (name_norm, size_norm),
  constraint product_aliases_source_check check (source in ('auto', 'manual'))
) strict;

create index product_aliases_product_idx on product_aliases (product_id);

create table grocery_order_lines (
  id                   integer primary key,
  order_number         text not null references grocery_orders (order_number) on delete cascade,
  line_no              integer not null,
  department           text,
  raw_name             text not null,
  alias_id             integer not null references product_aliases (id),
  qty_first_thousandths   integer,
  qty_second_thousandths  integer,
  weight_thousandths      integer,
  weight_unit          text,
  unit_price_cents     integer,
  unit_price_per       text,
  options_price_cents  integer,
  final_price_cents    integer not null,
  -- The flags of the line as printed, T, S, D, as a JSON list of texts.
  flags                text not null default '[]',
  billed_qty_thousandths  integer not null,
  unique (order_number, line_no)
) strict;

create index grocery_order_lines_alias_idx on grocery_order_lines (alias_id);

create table order_line_anomalies (
  id              integer primary key,
  raw_message_id  integer not null references raw_messages (id),
  order_number    text,
  row_index       integer not null,
  -- The cells of the row as a JSON list of texts.
  raw_cells       text not null,
  reason          text not null,
  resolved        integer not null default 0,
  constraint order_line_anomalies_resolved_check check (resolved in (0, 1))
) strict;

create table product_preferences (
  product_id  integer primary key references products (id),
  muted       integer not null default 0,
  note        text,
  updated_at  text not null,
  constraint product_preferences_muted_check check (muted in (0, 1))
) strict;

create view purchases as
select p.id as product_id,
       o.order_number,
       o.delivery_date,
       l.billed_qty_thousandths,
       l.final_price_cents,
       l.flags,
       l.raw_name
from grocery_order_lines l
join product_aliases a on a.id = l.alias_id
join products p on p.id = a.product_id
join grocery_orders o on o.order_number = l.order_number;

create table list_additions (
  id          integer primary key,
  item_text   text not null,
  product_id  integer references products (id),
  reason      text not null,
  added_on    text not null,
  created_at  text not null,
  constraint list_additions_item_text_check check (length(item_text) between 1 and 120),
  constraint list_additions_reason_check
    check (reason in ('out-of-stock', 'running-low', 'recipe', 'new-food', 'repeat-favorite'))
) strict;

create table restaurant_orders (
  id                      integer primary key,
  receipt_raw_message_id  integer not null unique references raw_messages (id),
  platform                text not null,
  order_ref               text,
  restaurant_name         text not null,
  ordered_on              text not null,
  subtotal_cents          integer not null,
  total_cents             integer,
  reconciled              integer not null,
  parser_name             text not null,
  parser_version          integer not null,
  parsed_at               text not null,
  constraint restaurant_orders_reconciled_check check (reconciled in (0, 1))
) strict;

create unique index restaurant_orders_platform_order_ref_key
  on restaurant_orders (platform, order_ref)
  where order_ref is not null;

create table restaurant_order_lines (
  id                   integer primary key,
  order_id             integer not null references restaurant_orders (id) on delete cascade,
  line_no              integer not null,
  dish_name            text not null,
  detail               text,
  quantity_thousandths integer not null,
  price_cents          integer not null,
  unique (order_id, line_no)
) strict;

create table shop_choices (
  platform     text not null,
  name_sha256  blob not null,
  name         text,
  -- Null: no choice yet.
  food         integer,
  first_seen   text not null,
  primary key (platform, name_sha256),
  constraint shop_choices_food_check check (food in (0, 1)),
  constraint shop_choices_name_check check ((food is 0) = (name is null))
) strict;

create table home_swaps (
  id           integer primary key,
  recipe_says  text not null unique,
  at_home      text not null,
  dietary      integer not null default 0,
  created_at   text not null,
  constraint home_swaps_dietary_check check (dietary in (0, 1))
) strict;
