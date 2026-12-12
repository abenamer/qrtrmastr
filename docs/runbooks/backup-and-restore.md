---
type: Runbook
title: Back up the database and restore it
description: How to take a backup of the database file, where to keep it, how to restore it, and what to do with a PostgreSQL database of an earlier version.
tags: [runbook, database, backup, operations]
generated: { by: "process:claude-code", at: "2026-11-30T23:40:00Z" }
updated: 2026-12-12
sources:
  - id: store
    resource: ../../src/adapters/sqlite/mod.rs
    title: SqliteStore, which opens the file
  - id: test
    resource: ../../tests/sqlite.rs
    title: The test that a copy of the file opens with each row
  - id: compose
    resource: ../../compose.yaml
    title: The Compose file with the state folder
  - id: reas-data-003
    resource: ../../standards/reas/standard/persistence.md
    title: REAS-DATA-003, data outlives the container
---

# Back up the database and restore it

The database of `qm` is one file: `qm.sqlite` ([ADR 0032](/decisions/0032-the-store-is-one-sqlite-file.md)). It is in your state folder, `~/.local/state/qrtrmastr` on Linux, unless `QM_STATE_DIR` or `QM_DATABASE` names another place. It is a file of your machine and not a volume of Docker: no command of Docker removes it.

The desktop window has a database of its own, with the same name, in the data folder of the application: `%APPDATA%\\app.qrtrmastr.desktop\\qm.sqlite` on Windows and `~/Library/Application Support/app.qrtrmastr.desktop/qm.sqlite` on macOS. Close the window before you copy the file or put a backup in its place. The steps below are the same for it, with that path. Take a backup before you install a version whose changelog says that it makes tables again.

What a loss costs: the orders can be imported again from a Takeout export and from Gmail, for as long as the mail is there. What you typed is only in the database: the names that you merged, the shops that you named as food or not, your home swaps, and your additions to the next order.

## 1. Take a backup

1. Let each `qm` command end. The file is whole between two commands: the program keeps no second file beside it.
2. Copy the file:

       cp ~/.local/state/qrtrmastr/qm.sqlite ~/qm-backup-$(date +%F).sqlite

   Expected result: a file of some megabytes with today's date in its name.

## 2. Copy the backup to another place

Copy the file to another disk or another machine. A backup on the same disk protects you from a wrong command. It does not protect you from a lost machine.

The file holds what you bought and when. It holds no subject and no body of a mail. Keep it as private as the mail all the same, and do not put it into a repository.

## 3. Restore

1. Let each `qm` command end.
2. Put the backup in the place of the file:

       cp ~/qm-backup-2026-11-30.sqlite ~/.local/state/qrtrmastr/qm.sqlite

3. Run `docker compose run --rm qm due`.

   Expected result: the report names the orders of the day of the backup. A command applies the migrations that a newer version of the program has, so a backup of an older version opens.

A test of the project does these steps on each pull request: it copies a database file, writes on, and opens the copy with the rows of the time of the copy (`a_copy_of_the_file_is_a_backup_that_opens_with_each_row` in `tests/sqlite.rs`).

## What never to do

* Do not copy the file while a command runs: a copy in the middle of a write can be a file that does not open.
* Do not keep the only backup on the disk that holds the file.

## A PostgreSQL database of an earlier version

Until 2026-11-30 the data was in a PostgreSQL container, `qm-postgres`, with the Docker volume `qm_postgres_data`. The program does not read it any more, and the Compose file does not name it. The command that copied it into the file, `qm copy-from-postgres`, was in the program for one version and is gone.

* The container and the volume stay on your machine until you remove them. Nothing of the project removes them.
* They can hold the redacted text of mail that a version of before 2026-11-24 stored ([ADR 0021](/decisions/0021-store-the-extracted-items-and-not-the-mail.md)). So can a dump in `backups/`.
* When you are sure that the file has your data: `docker rm -f qm-postgres`, then `docker volume rm qm_postgres_data`, and delete the dumps of `backups/`. These commands cannot be taken back.
