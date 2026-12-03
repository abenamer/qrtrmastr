-- A recipe that the person kept for a dish, read from a page that they chose (ADR 0036).
-- One recipe for a dish: a new one takes the place of the old one.
create table kept_recipes (
  id         integer primary key,
  dish_name  text not null unique,
  title      text not null,
  address    text not null,
  makes      text,
  read_on    text not null,
  kept_at    text not null
) strict;

-- The ingredient lines of a kept recipe, in the order of the page. `item` is the plain name
-- that a basket matches on: the rule of `item_rule_version` took it from the line, or a
-- person gave it (`corrected`).
create table kept_recipe_lines (
  recipe_id          integer not null references kept_recipes (id) on delete cascade,
  line_no            integer not null,
  line_text          text not null,
  item               text,
  item_rule_version  integer not null,
  corrected          integer not null default 0,
  primary key (recipe_id, line_no),
  constraint kept_recipe_lines_line_no_check check (line_no >= 1),
  constraint kept_recipe_lines_corrected_check check (corrected in (0, 1))
) strict;
