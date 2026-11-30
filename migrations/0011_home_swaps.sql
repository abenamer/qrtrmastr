-- Home swaps: what the household uses at home in place of what a recipe says (ADR 0029).
-- A swap is in plain words in small letters, and one ingredient of a recipe has one swap.
create table home_swaps (
  id           bigint generated always as identity primary key,
  recipe_says  text not null unique,
  at_home      text not null,
  dietary      boolean not null default false,       -- the user avoids the ingredient
  created_at   timestamptz not null default now()
);
