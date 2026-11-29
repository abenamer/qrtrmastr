-- Restaurant orders as the receipt states them: the restaurant, the day and each dish with
-- its price (ADR 0024). The fees, the tax and the tip of an order are not stored: the purpose
-- is which dishes are ordered again and what they cost.
create table restaurant_orders (
  id                      bigint generated always as identity primary key,
  receipt_raw_message_id  bigint not null unique references raw_messages (id),
  platform                text not null,
  order_ref               text,                           -- the number of the platform, if printed
  restaurant_name         text not null,
  ordered_on              date not null,                  -- of the receipt, or else of the mail
  subtotal                numeric(10,2) not null,
  total                   numeric(10,2),
  reconciled              boolean not null,               -- the dish prices sum to the subtotal
  parser_name             text not null,
  parser_version          int  not null,
  parsed_at               timestamptz not null default now()
);

create table restaurant_order_lines (
  id          bigint generated always as identity primary key,
  order_id    bigint not null references restaurant_orders (id) on delete cascade,
  line_no     int  not null,
  dish_name   text not null,
  detail      text,                                       -- the options after the name
  quantity    numeric(10,3) not null,
  price       numeric(10,2) not null,                     -- of the line, options included
  unique (order_id, line_no)
);
