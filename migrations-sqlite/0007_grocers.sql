-- The grocer of each thing (ADR 0041). The program had one grocer, FreshDirect, and gets a
-- second one. Each grocery order, product, alias, addition and order list belongs to one
-- grocer, and each row of before this migration is of FreshDirect: the default says so, and
-- no other value of a row changes. A next order reads the rows of one grocer only.
alter table grocery_orders add column grocer text not null default 'freshdirect'
  constraint grocery_orders_grocer_check check (grocer in ('freshdirect', 'weee'));
alter table products add column grocer text not null default 'freshdirect'
  constraint products_grocer_check check (grocer in ('freshdirect', 'weee'));
alter table product_aliases add column grocer text not null default 'freshdirect'
  constraint product_aliases_grocer_check check (grocer in ('freshdirect', 'weee'));
alter table list_additions add column grocer text not null default 'freshdirect'
  constraint list_additions_grocer_check check (grocer in ('freshdirect', 'weee'));
alter table order_lists add column grocer text not null default 'freshdirect'
  constraint order_lists_grocer_check check (grocer in ('freshdirect', 'weee'));
