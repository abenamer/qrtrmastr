---
type: Architecture Decision
title: The store is one SQLite file
description: Why the store moves from a PostgreSQL server to one SQLite file, what two trials of an embedded PostgreSQL showed, how values are stored in SQLite, and the four steps of the move.
tags: [decision, storage, desktop]
generated: { by: "process:claude-code", at: "2026-11-30T23:00:00Z" }
updated: 2026-11-30
sources:
  - id: schema
    resource: ../../migrations-sqlite/0001_schema.sql
    title: The schema of the store in SQLite
  - id: store
    resource: ../../src/adapters/sqlite/mod.rs
    title: SqliteStore
  - id: adr-0021
    resource: 0021-store-the-extracted-items-and-not-the-mail.md
    title: ADR 0021, no mail is stored
---

# ADR 0032: The store is one SQLite file

## Status

Accepted. The maintainer decided it on 2026-11-30. It changes two decisions that [ADR 0001](/decisions/0001-ports-and-adapters-for-a-private-tool.md) lists as costly to reverse: the schema, and the store behind the ports.

## Context

The maintainer decided on 2026-11-29 and 2026-11-30 that the program becomes a desktop program, that other people install it fast and without a heavy burden of security, and that mail comes in by a Google Takeout export first. The store of today is a PostgreSQL server in Docker. A person who installs the program would have to install Docker and start a database.

Two ways to keep PostgreSQL inside the program were tried on 2026-11-30, in a scratch folder, with the commands of the program and no change of its code.

* `pglite-oxide` 0.5.1, PostgreSQL as WebAssembly. The 11 migrations and five commands ran. A new project did not compile without the lockfile of the package, because the package pins versions before a release of its WebAssembly engine. When several commands ran one after another, a later connection was reset, and the server took no connection until it was started again. The package has a new name since.
* `oliphaunt` 0.3.2, its successor, a native PostgreSQL 18. In a container of Debian 13 the migrations and three rounds of five commands ran with no error. Its files for Linux need glibc 2.38, so it does not run on Debian 12, which the maintainer uses. It has no build for a Mac with an Intel processor. The extension `pg_trgm` is a second package whose version must be the version of the runtime exactly. Its server form is about ten processes of PostgreSQL. It is the work of one author, with fewer than 1,000 downloads.

The maintainer then chose SQLite.

## Decision

* The store is one SQLite file. The library is `sqlx` with its SQLite driver, which bundles the C source of SQLite: the program needs no library of the machine.
* The new store is `SqliteStore` in `src/adapters/sqlite`, behind the ports that exist. No port changes for it.
* Its schema is in `migrations-sqlite/`. The first file has what the 11 migrations of PostgreSQL make. Until `SqliteStore` is the store of the commands, that file can change; after that, a migration only adds.
* An amount of money is a whole number of cents, and a quantity a whole number of thousandths. SQLite has no exact decimal type. The adapter converts at the row, with a check, to `Money` and `Quantity`.
* A date is the text `YYYY-MM-DD`. A time is the text of RFC 3339 in UTC with six decimal places of the second, always, so that the texts sort in the order of the times. A truth value is 0 or 1, with a check constraint. A list of texts is a JSON text.
* The adapter writes the time of now into a row where PostgreSQL had a default of `now()`.
* A transaction that writes begins with `BEGIN IMMEDIATE`: it takes the write lock at its start and waits there for another writer.
* The adapter compares two names without regard to capitals itself, and makes the key of a shop itself. SQLite makes small letters of the letters of ASCII only.
* Each table is `STRICT`. Each connection checks foreign keys.
* The journal is a rollback journal, which SQLite deletes after each transaction. The database is one file when no command runs, and a copy of the file is a backup. A write-ahead log was the first choice of step 1; a trial of step 3 showed that a command that ends leaves the newest rows in the log file, so that a copy of the database file alone would lose them.
* The file is `QM_DATABASE`, else `qm.sqlite` in the state directory. The program makes the file and its folder.
* When a command opens the database, the system shall apply the migrations that are not applied. A person who installs the program runs no migration by hand. `qm migrate` stays and shows what a run applies.
* `qm copy-from-postgres` copies each table of the PostgreSQL store into an empty database file, in one transaction, and changes nothing in PostgreSQL. PostgreSQL gives an amount as whole cents and a quantity as whole thousandths, so the copy does no arithmetic. It copies no subject, no body and no cell of an anomaly. Step 1 planned to read the orders again from the export; the copy keeps each number of a row and needs no export.
* The command `qm erase-stored-mail` is removed: the new store has nothing to erase.
* The schema has no column for the subject or the body of a mail ([ADR 0021](/decisions/0021-store-the-extracted-items-and-not-the-mail.md)), and no trigram index: no statement of the program reads one.
* The system shall keep each check constraint that lists values the same as its `text_enum!` of `domain::states`; a test inserts each value of each list.
* The move has four steps, each a pull request: (1) the schema and `SchemaStore`; (2) the other ports, with the tests of `tests/database.rs` against the new store; (3) the commands use `SqliteStore`, and a one-time command copies each row of the PostgreSQL store into the file; (4) the PostgreSQL store, its migrations, Docker Compose and the checks that need a server are removed.

## Consequences

* A person installs one program. There is no server to start, and a backup is a copy of one file.
* `libsqlite3-sys` is compiled now, at 0.40.0. RUSTSEC-2026-0459 affects versions before 0.39.0, and `cargo audit` ignores no advisory since this change.
* The build has C source that it did not have: SQLite. `unsafe-baseline.tsv` counts five more packages. No one reviewed the C source; it is recorded as a finding for the maintainer.
* Until step 4 the repository had two stores and two folders of migrations. Since step 4 it has one of each.
* SQLite has one writer at a time. The program has one user and one process, and a statement waits five seconds for the writer.
* The transition of a message with its version (REAS-STATE-003) and the transaction of a parse (REAS-DATA-002) are kept in step 2, with their tests.
* The integration tests of the new store need no server, so each person and CI can run them.

## Alternatives

* **`pglite-oxide` and `oliphaunt`.** Tried, as above. Refused by the maintainer after the trials.
* **`postgresql_embedded`.** A package with a large community that carries and starts a real PostgreSQL. Not tried. It is a hidden server with a larger download.
* **`rusqlite` in place of `sqlx`.** Not done: the adapter of PostgreSQL uses `sqlx`, and the same library keeps the two stores alike while both exist.

## Runs

* Step 4, on 2026-11-30: the PostgreSQL adapter, its eleven migrations, `tests/database.rs`, the copy and its command, the settings `DATABASE_URL` and `DB_MAX_CONNECTIONS`, the service and the volume of the Compose file, the groups `sqlx` and the server of `database` in `scripts/check.sh` and in CI, and `scripts/restore_drill.sh` are removed. `sqlx` has the SQLite driver only; `jiff-sqlx` and the PostgreSQL driver leave the build, and `unsafe-baseline.tsv` counts 230 packages where it counted 242. A new test copies a database file, writes on, and opens the copy with the rows of the time of the copy: the backup and the restore of REAS-DATA-003. The data of the maintainer was copied into the file before this step, with a backup of PostgreSQL first; the container and the volume of PostgreSQL stay on that machine until the maintainer removes them.
* Step 3, on 2026-11-30. One test against PostgreSQL and SQLite together: a store with two grocery orders, a restaurant order, two shops, a swap, an addition and a muted product is copied, and each of 14 port operations gives the same answer over the two stores; the key of a shop that PostgreSQL made is the key that the adapter makes; a second copy is refused. The tests of `tests/cli.rs` need no server now: a command makes its file and its folder, the file is the one file of its folder after a command, and the copy needs `DATABASE_URL` while no other command reads it.
* A trial on the data of the maintainer on 2026-11-30, in a scratch folder, read by a session: the copy of 13 tables took about 2 seconds, with the row counts of PostgreSQL (2,611 messages, 512 grocery orders with 8,057 lines, 621 restaurant orders with 1,909 lines, 1,776 products, 36 shops, 2 swaps). Eight commands (`eaten`, three forms of `due`, `swap`, `shops --list`, `basket`, `recipe`) printed the same bytes from the copy as from PostgreSQL.
* The image of Docker did not build after step 1: `Dockerfile` and `.dockerignore` did not name `migrations-sqlite/`. No check builds the image, so the pull requests of steps 1 and 2 were green. Step 3 names the folder in both files.
* The tests of step 2, on 2026-11-30: 30 in `tests/sqlite_store.rs`, which are 29 of the 34 tests of `tests/database.rs` over `SqliteStore` and one of the columns of the table of the messages. The five that are not copied test a thing of PostgreSQL only or are in `tests/sqlite.rs`: the migrations, the list of the tables, the check constraint of a kind, the stored page of an older row, and the erasing of stored text. 18 of the 29 passed with no change of the test; the other 11 had a statement in the SQL of PostgreSQL in the test. The test of two writers uses a file, so that each writer has a connection; it passed 8 times of 8. Two more tests in `tests/sqlite.rs` (a shop in letters outside ASCII, the form of a stored time) and three of the conversions in the module.
* The tests of step 1: 5 in `tests/sqlite.rs`: the migration applied one time, the tables and the view, each label of the domain taken and another text refused, a wrong type and a missing order refused, and a file that keeps its rows.
* `cargo audit` on both lockfiles with no advisory ignored: passed on 2026-11-30.
