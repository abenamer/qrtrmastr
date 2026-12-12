-- The time at which the person said of an order list with no receipt "Yes, it's still coming"
-- (ADR 0039). The program asks again only after a sync that ended later. Empty for a list
-- that the person was not asked about.
alter table order_lists add column still_coming_at text;
