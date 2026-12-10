-- Why a person left a suggested product out of the next order (ADR 0038). Each event of the
-- question is one row, and no row is deleted: a tick that is taken off, a reason that is
-- chosen, and a tick that is put back. A tick that is put back marks the earlier rows of the
-- product for that order with `taken_back_at`; the lists and the lifetimes read the rows
-- without the mark only, and a later analysis reads each row.
create table leave_out_events (
  id             integer primary key,
  product_id     integer not null references products (id),
  kind           text not null,
  reason         text,
  happened_on    text not null,
  happened_at    text not null,
  taken_back_at  text,
  constraint leave_out_events_kind_check check (kind in ('tick-off', 'reason', 'tick-back')),
  constraint leave_out_events_reason_check
    check (reason in ('still-have-it', 'bought-elsewhere', 'plenty-to-eat', 'away', 'out-of-season',
                      'stopped-buying', 'make-it-ourselves', 'wrong-product', 'not-this-time')),
  constraint leave_out_events_reason_of_kind_check check ((kind = 'reason') = (reason is not null))
) strict;

-- The days on which the household is not at home, as the person gave them (ADR 0038). No day
-- of them counts for the lifetime of a product. `last_day` is empty while the person has not
-- said that they are back. The days are in this file and in no log.
create table days_away (
  id           integer primary key,
  first_day    text not null,
  last_day     text,
  recorded_at  text not null,
  constraint days_away_last_day_check check (last_day is null or last_day >= first_day)
) strict;
