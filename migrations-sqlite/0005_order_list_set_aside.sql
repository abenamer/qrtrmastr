-- An order list that waits and no longer holds the screen "Next order" (ADR 0039). The person
-- used "Change what I ordered" (`changing`: the next list that is stored takes its place) or
-- "Start another order" (`another`: the list keeps waiting for its receipt). Empty for a list
-- that holds the screen, and for each list of before this column.
alter table order_lists add column set_aside text
  constraint order_lists_set_aside_check check (set_aside in ('changing', 'another'));
