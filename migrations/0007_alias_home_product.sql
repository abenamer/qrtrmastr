-- The home of an alias: the product that the import made for it (ADR 0023). A merge points
-- `product_id` at the home of another alias; to take the alias apart again is to point it at
-- its own home. Before this migration no alias was merged, so each alias is at its home.
alter table product_aliases add column home_product_id bigint references products (id);
update product_aliases set home_product_id = product_id;
alter table product_aliases alter column home_product_id set not null;
