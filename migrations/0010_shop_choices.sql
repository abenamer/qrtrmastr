-- The shops of a platform whose shops are of many kinds, and whether each sells food (ADR
-- 0026). A Square receipt is stored as a restaurant order only when the maintainer has said
-- that its shop sells food.
--
-- A shop is known by the SHA-256 of its name in small letters. The name itself is kept while
-- the shop waits for its choice, because the choice is asked by name, and while the shop
-- sells food. When the choice is "no food" the name is removed: the store then knows the
-- shop again and does not hold what it is.
create table shop_choices (
  platform     text  not null,
  name_sha256  bytea not null,
  name         text,
  food         boolean,                       -- null: no choice yet
  first_seen   timestamptz not null default now(),
  primary key (platform, name_sha256),
  constraint shop_choices_name_check check ((food is false) = (name is null))
);
