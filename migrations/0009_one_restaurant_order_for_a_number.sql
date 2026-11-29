-- A platform can send two mails for one order: a confirmation when the restaurant starts the
-- order, and a receipt. Both hold the dishes. One order number of a platform is one order
-- (ADR 0024); the second mail writes no second order.
create unique index restaurant_orders_platform_order_ref_key
  on restaurant_orders (platform, order_ref)
  where order_ref is not null;
