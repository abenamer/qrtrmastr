-- The order list of a person and what the program compares it with (ADR 0039). A person says
-- "I'm ready to order", and the ticked rows of the next order are stored with the day. The
-- list waits for its receipt; then it is compared with it. No row of these tables is deleted.
create table order_lists (
  id        integer primary key,
  saved_on  text not null,
  saved_at  text not null,
  state     text not null,
  constraint order_lists_state_check
    check (state in ('waiting', 'received', 'not-ordered', 'replaced'))
) strict;

-- The lines of an order list, in the order of the screen. `product_id` is empty for a line
-- that the person typed and that names no one product. `bought_by` is empty until the list
-- is compared with its receipt, and stays empty for a line that the receipt does not have.
create table order_list_lines (
  list_id        integer not null references order_lists (id),
  line_no        integer not null,
  line_text      text not null,
  quantity_text  text not null,
  product_id     integer references products (id),
  origin         text not null,
  bought_by      text,
  primary key (list_id, line_no),
  constraint order_list_lines_line_text_check check (length(line_text) between 1 and 400),
  constraint order_list_lines_quantity_text_check check (length(quantity_text) between 1 and 40),
  constraint order_list_lines_origin_check
    check (origin in ('essentials', 'extras', 'remember', 'additions')),
  constraint order_list_lines_bought_by_check
    check (bought_by in ('product', 'another-size', 'words'))
) strict;

-- What the person answered for a line that the receipt does not have. Each answer is a row,
-- and the latest one of a line counts: an answer that is changed is not deleted.
create table order_list_answers (
  id           integer primary key,
  list_id      integer not null,
  line_no      integer not null,
  answer       text not null,
  answered_at  text not null,
  foreign key (list_id, line_no) references order_list_lines (list_id, line_no),
  constraint order_list_answers_answer_check check (answer in ('forgot', 'shop-did-not-have-it'))
) strict;

-- Which order list a receipt was compared with. `list_id` is empty for a receipt with no
-- list: the order was placed without "I'm ready to order". `done_at` is the time when the
-- person answered each line that was not bought, or put the lines away.
create table receipt_pairings (
  order_number  text primary key references grocery_orders (order_number),
  list_id       integer unique references order_lists (id),
  paired_at     text not null,
  done_at       text
) strict;

-- A purchase of a compared receipt that was on no line of its order list. Nothing asks about
-- it; a later analysis reads what the suggestions did not name.
create table unlisted_purchases (
  order_number  text not null references receipt_pairings (order_number),
  product_id    integer not null references products (id),
  primary key (order_number, product_id)
) strict;

-- Each time the window was opened, and each time an import or a fetch ended (ADR 0039). The
-- program says how long ago the receipts were last read. The times are in this file and in
-- no log.
create table window_openings (
  id         integer primary key,
  opened_at  text not null
) strict;

create table syncs (
  id        integer primary key,
  kind      text not null,
  ended_at  text not null,
  constraint syncs_kind_check check (kind in ('takeout', 'gmail'))
) strict;
