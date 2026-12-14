-- What the person answered when the program asked "Did you buy A instead?" (ADR 0042): a
-- line of an order list was not on the receipt, and the receipt had a close product that was
-- on no line. An answer is for the pair of the two products, at one grocer. Each answer is a
-- row, and the latest one of a pair counts, whichever of its two products was on the list:
-- an answer that is changed is not deleted. `score_thousandths` is the score of the two names
-- when the person answered; `source` says if the program asked or the person named the
-- purchase.
create table product_pair_answers (
  id                 integer primary key,
  grocer             text not null,
  listed_product_id  integer not null references products (id),
  bought_product_id  integer not null references products (id),
  answer             text not null,
  score_thousandths  integer not null,
  source             text not null,
  answered_at        text not null,
  constraint product_pair_answers_grocer_check check (grocer in ('freshdirect', 'weee')),
  constraint product_pair_answers_answer_check check (answer in ('yes', 'no')),
  constraint product_pair_answers_source_check check (source in ('question', 'picked')),
  constraint product_pair_answers_score_thousandths_check
    check (score_thousandths between 0 and 1000),
  constraint product_pair_answers_pair_check check (listed_product_id <> bought_product_id)
) strict;

-- The purchase that a line was bought by, after a "Yes". `bought_by` stays empty for such a
-- line: it says how the program matched a line, and the person matched this one.
alter table order_list_lines add column bought_product_id integer references products (id);
