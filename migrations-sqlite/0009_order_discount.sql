-- What a receipt takes off the order, such as a coupon of Weee (ADR 0041, step 5), in whole
-- cents above zero. Null when the receipt prints none; each order of before has none. The
-- parser gives no amount of zero or below; no check of the table holds that.
alter table grocery_orders add column discount_cents integer;
