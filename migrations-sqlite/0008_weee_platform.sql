-- Weee as a platform, and an alias of one grocer (ADR 0041, step 2).
--
-- SQLite cannot change a check or a unique rule of a table, so the two tables are made
-- again: a new table, the rows copied, the old table dropped, the new one renamed. Other
-- tables refer to both. The program switches the enforcement of the references off before
-- it runs the migrations and checks each reference after them (src/adapters/sqlite/mod.rs).
-- No row changes: each one is copied with its identifier.

-- The view reads product_aliases; SQLite refuses the rename while it is there.
drop view purchases;

-- raw_messages: the platform may be 'weee'.
create table raw_messages_new (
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
    check (platform in ('freshdirect', 'seamless', 'grubhub', 'toast', 'square', 'clover', 'doordash', 'weee')),
  constraint raw_messages_key_kind_check    check (key_kind in ('message_id', 'sha256')),
  constraint raw_messages_kind_check        check (kind in ('placed', 'updated', 'receipt', 'unknown')),
  constraint raw_messages_parse_state_check check (parse_state in ('fetched', 'parsed', 'partial', 'failed', 'unsupported')),
  constraint raw_messages_dkim_pass_check   check (dkim_pass in (0, 1))
) strict;

insert into raw_messages_new
  (id, platform, message_key, key_kind, received_at, kind, dkim_pass, order_number,
   source_sha256, parse_state, version, imported_at)
select id, platform, message_key, key_kind, received_at, kind, dkim_pass, order_number,
       source_sha256, parse_state, version, imported_at
from raw_messages;

drop table raw_messages;
alter table raw_messages_new rename to raw_messages;

create index raw_messages_state_received_idx on raw_messages (platform, parse_state, received_at);
create index raw_messages_order_number_idx on raw_messages (order_number);

-- product_aliases: a name and a size are one alias for each grocer.
create table product_aliases_new (
  id                   integer primary key,
  name_norm            text not null,
  size_norm            text not null default '',
  product_url_path     text,
  product_id           integer not null references products (id),
  home_product_id      integer not null references products (id),
  source               text not null,
  first_seen_raw_name  text not null,
  grocer               text not null default 'freshdirect',
  unique (grocer, name_norm, size_norm),
  constraint product_aliases_source_check check (source in ('auto', 'manual')),
  constraint product_aliases_grocer_check check (grocer in ('freshdirect', 'weee'))
) strict;

insert into product_aliases_new
  (id, name_norm, size_norm, product_url_path, product_id, home_product_id, source,
   first_seen_raw_name, grocer)
select id, name_norm, size_norm, product_url_path, product_id, home_product_id, source,
       first_seen_raw_name, grocer
from product_aliases;

drop table product_aliases;
alter table product_aliases_new rename to product_aliases;

create index product_aliases_product_idx on product_aliases (product_id);

-- The view, as migration 0001 made it.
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
