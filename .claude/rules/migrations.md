---
paths:
  - "migrations-sqlite/**"
---

# Migrations

- The schema of the store in SQLite is in `migrations-sqlite/` (ADR 0032). Migrations only add. Never drop a table or a column that holds data, and never rewrite a migration file that is merged: SQLx embeds the directory at compile time and checks the applied ones by checksum. A command applies the pending ones when it opens the database, on the machine of each person who has the program.
- A new file is numbered after the last one (`0002_...sql`) with a snake_case name that says what it adds. Start it with a comment that says why, in the voice of the other migrations.
- A check constraint that lists values is named `<table>_<column>_check` and lists exactly the texts of the matching `text_enum!` in `src/domain/states.rs`; SQLite cannot drop a constraint: to admit a value, make the table again in the migration (a new table, a copy of the rows, a rename), with foreign keys in mind. A test of `tests/sqlite.rs` inserts each value of each list.
- Every index has a comment naming the query it serves (REAS-DATA-001). No index only because a query filters a column.
- Update [docs/reference/schema.md](../../docs/reference/schema.md): the table's row and a `sources` entry for the migration. Note the migration in the changelog and the log.
- Types: an amount is whole cents in a column that ends in `_cents`, a quantity whole thousandths in one that ends in `_thousandths`, a date and a time are text, a truth value is 0 or 1 with a check constraint, and each table is `STRICT`. The conversions are in `src/adapters/sqlite/values.rs`.
- A folder that the build reads is named in `Dockerfile` and `.dockerignore`.
