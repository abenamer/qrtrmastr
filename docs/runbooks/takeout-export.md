---
type: Runbook
title: Export your FreshDirect mail and import it
description: The one-time Google Takeout export of the receipts, and the import through Docker Compose.
tags: [runbook, import, takeout]
generated: { by: "process:claude-code", at: "2026-11-13T23:30:00Z" }
updated: 2026-12-02
sources:
  - id: reader
    resource: ../../src/adapters/mail/mod.rs
    title: The FreshDirect mail reader
  - id: takeout
    resource: ../../src/adapters/mail/takeout.rs
    title: The Takeout export reader
  - id: config
    resource: ../../src/adapters/config.rs
    title: Settings
  - id: compose
    resource: ../../compose.yaml
    title: Compose file
---

# Export your FreshDirect mail and import it

## Prerequisites

* The command is built: `docker compose build qm` ([Develop and run](/runbooks/develop.md)). The first command makes the database file.
* About ten minutes for the Gmail and Takeout steps, then hours to a day for Google to build the export.

## Why an export

FreshDirect has no public API and the tool does not scrape its site, so the receipts come from your mailbox. The tool does not log in to Gmail: a one-time Takeout export is the mail source of the MVP, and the Gmail API is deferred ([ADR 0003](/decisions/0003-one-time-takeout-import-with-the-gmail-api-deferred.md)). `qm --help` repeats these steps in short.

## Procedure

1. In Gmail, create a filter for `from:service@freshdirect.com` that applies a new label, `FreshDirect`. Tick "Also apply filter to matching conversations" so the old mail gets the label too.
2. Open <https://takeout.google.com>. Deselect everything, select Mail, choose "All Mail data included", deselect everything there and select the label `FreshDirect`. Request one export as a .zip. A label of FreshDirect gives the grocery orders only. For the restaurant orders too, leave out step 1 and export all the mail: the import stores the mail of FreshDirect and of the restaurant platforms, and nothing of another sender.
3. When the mail from Google arrives, download the archive into a folder of your exports directory (`~/qm-data/` by default, `QM_DATA_DIR` in `.env`), for example `~/qm-data/takeout-data/`. Google splits a large export into more than one `.zip`; put them all in the folder. Do not unzip them. The archives carry your name, address, phone and card digits: never copy them into the repository, never print their content in a Claude Code session. The guard hook refuses the common forms of that.
4. Nothing to configure for the import: it stores the items of a receipt and no subject and no body of the mail, so it asks for no redaction terms. A `[redaction]` section in a configuration file of before 2026-11-24 is not read.
5. Import. The exports directory is `/data` inside the container:

       docker compose run --rm qm import --takeout /data/takeout-data

   The path is a folder, one archive, or one mailbox file. The command reads every `.zip` in the folder in place, and every `.mbox` file of an export you unzipped earlier, in name order; it extracts nothing and holds one message in memory at a time, so the size of an archive does not matter. One archive is open at a time, and the log names each as it is opened and when it is done. An export of the whole mailbox works too: mail from FreshDirect and from the restaurant platforms of the configuration (Seamless, Grubhub, Toast, Square, Clover, DoorDash) is stored, every other message is counted under "from other senders" and nothing of it is stored. A whole mailbox of 100 GB takes a long time; the run can be stopped and started again, and messages already stored are skipped. `--mbox` is an accepted alias of `--takeout`.

   Expected result: three lines of counts, for example

       messages read 312, new 312, already known 0, from other senders 0
       new by platform: freshdirect 312
       freshdirect receipts parsed 101, partial 2, failed 0, unsupported 3, anomalies 9

   A line for Seamless and a line for Grubhub follow when the export holds receipts of them. The mail of the other restaurant platforms is stored and waits: no parser reads it yet. A later run over mail that the store knows prints `nothing new: no new mail and no receipt to read`.

   A path the command cannot open, a folder without an archive or a mailbox file, an archive without Mail in it, or a file that is not a readable archive is an error with status 1 that prints the path and these steps in short; check the path after `/data`. Messages read before the error are stored, and the next run skips them. A missing `[redaction]` section is an error that prints the section to add. "Left for later" are the placed and updated mails, which no parser reads yet. "Unsupported" receipts are in a layout the parser does not know; they are stored and wait for a parser version. A "REFUSED" line means personal data survived redaction in a message; above twenty refusals the lines are one per cause with a count (platform, message kind, part, kind of term, and the check that found it), never the text. The message was not stored, the command exits with status 1, and you add the surviving term to the configuration and import again.
6. Check: `docker compose run --rm qm due` prints a plausible list. `docker compose run --rm qm due --json` gives the same as data.

## Repeat later

Request a new Takeout export, put the archive in the same folder and import the folder again. Messages already stored are counted as known and skipped; only the new ones are added. That is the MVP's incremental sync. You can delete an archive from the folder after its import succeeded.

## Recover

* A failed import is re-run as is; the import is idempotent.
* To start over, move the database file `qm.sqlite` away while no command runs; the next import makes a new one. Keep the old file until you are sure.
