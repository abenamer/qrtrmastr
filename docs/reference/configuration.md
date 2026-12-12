---
type: Technical Reference
title: Configuration
description: Every environment variable the application reads, with its default.
tags: [configuration, reference]
generated: { by: "process:claude-code", at: "2026-11-13T18:00:00Z" }
updated: 2026-12-12
sources:
  - id: config
    resource: ../../src/adapters/config.rs
    title: Settings reader
  - id: env-example
    resource: ../../.env.example
    title: Example environment file
---

# Configuration

`qm` reads these variables from the environment. If a `.env` file exists in the working directory, it is loaded first. `.env.example` lists them with placeholders; `.env` is ignored by git and denied to the assistant.

| Variable | Required | Default | Meaning |
| --- | --- | --- | --- |
| `QM_DATABASE` | no | `qm.sqlite` in the state directory | The file of the database ([ADR 0032](/decisions/0032-the-store-is-one-sqlite-file.md)). The program makes the file and its folder, and the schema in it, when they are not there. `/state/qm.sqlite` in the container. |
| `QM_GMAIL_CLIENT_ID` | for `qm fetch` | none | The client ID of your own OAuth client, type "Desktop app" ([Fetch new receipts from Gmail](/runbooks/gmail-fetch.md)). |
| `QM_GMAIL_CLIENT_SECRET` | for `qm fetch` | none | Its client secret. Held as a secret in memory and never logged. |
| `QM_STATE` | no | the user's state directory, `~/.local/state/qrtrmastr` on Linux | Where the database file is kept, unless `QM_DATABASE` names another place, and the Gmail refresh token, in `gmail-token.json` with mode 0600. `/state` in the container, which is `QM_STATE_DIR` on the host. |
| `RUST_LOG` | no | `info` | Log filter, in `tracing` syntax, for example `info,sqlx=warn`. |

The Compose file reads `QM_DATA_DIR` (default `~/qm-data`) and `QM_CONFIG_DIR` (default `~/.config/qrtrmastr`) to mount your exports and your configuration into the `qm` container as `/data` and `/config`, both read-only, and `QM_STATE_DIR` (default `~/.local/state/qrtrmastr`) to mount the folder of the database file as `/state`; see [Develop and run](/runbooks/develop.md). Inside the container `QM_DATABASE`, `QM_STATE` and `QM_CONFIG` are set by the Compose file.

## The files of the desktop window

The desktop window reads no variable and no configuration file. It keeps its files in the data folder that the operating system gives the program ([ADR 0033](/decisions/0033-the-desktop-window-is-a-thin-tauri-shell.md)).

| File | Made by | What it holds |
| --- | --- | --- |
| `qm.sqlite` | the window, at its first start | The database. |
| `gmail-client.json` | the form "Advanced: fetch from Gmail" ([ADR 0034](/decisions/0034-the-window-fetches-from-gmail-for-a-person-with-an-oauth-client.md)) | The client ID and the client secret of the OAuth client of the person, and the mark that the person uses the option at their own risk. Plain text, not encrypted. Mode 0600 on macOS; on Windows the permissions of the folder. A file without the mark is not used. |
| `gmail-token.json` | `qm gmail login`; a person copies it into the folder until the window can sign in | The refresh token of the sign-in to Google. Plain text, not encrypted. With the client secret it gives read access to each mail of the mailbox. |

## The configuration file

`qm` reads `config.toml` from the user's configuration directory, `~/.config/qrtrmastr/` on Linux, or from the path in `QM_CONFIG`. A missing file is fine until a command needs a section. Any value can be overridden by an environment variable `QM_<SECTION>__<KEY>`, for example `QM_RECOMMEND__MIN_PURCHASES=4`.

| Section | Key | Default | Meaning |
| --- | --- | --- | --- |
| `[recommend]` | `min_purchases` | `3` | Purchases needed before an item is recommended. |
| `[recommend]` | `lapsed_after_gaps` | `3` | An item not bought for more than this many usual gaps is lapsed. |
| `[import]` | `senders` | `["service@freshdirect.com"]` | The exact From addresses that are FreshDirect's. |
| `[import]` | `weee_senders` | `["noreply@sayweee.com"]` | The exact From addresses that are Weee's, the second grocer ([ADR 0041](/decisions/0041-receipts-of-weee-and-a-next-order-for-each-grocer.md)). `qm import` stores the record of a mail of these addresses; no parser reads it yet, and `qm fetch` and the fetch of the window do not search Gmail for them yet. |
| `[import.restaurant_senders]` | `seamless` | `["orders@eat.seamless.com"]` | The exact From addresses of Seamless order mail. |
| `[import.restaurant_senders]` | `grubhub` | `["orders@eat.grubhub.com", "no-reply@grubhub.com"]` | The same for Grubhub. |
| `[import.restaurant_senders]` | `toast` | `["no-reply@toasttab.com"]` | The same for Toast. |
| `[import.restaurant_senders]` | `square` | `["messenger@messaging.squareup.com"]` | The same for Square. |
| `[import.restaurant_senders]` | `clover` | `["app@clover.com"]` | The same for Clover. |
| `[import.restaurant_senders]` | `doordash` | `["no-reply@doordash.com"]` | The same for DoorDash. |

A `[import.restaurant_senders]` table in the file replaces the whole default: list every platform you want stored. A key that is not one of the six platforms is an error. Mail from an address that is in neither list is counted and not stored ([ADR 0007](/decisions/0007-restaurant-mail-is-stored-at-import-and-parsed-later.md)).

The file has no `[redaction]` section since 2026-11-27: the program stores no subject and no body of a mail, so it redacts nothing ([ADR 0021](/decisions/0021-store-the-extracted-items-and-not-the-mail.md)). A section of that name in a file of before is not read, and you can delete it. The file `canary-terms.txt` beside the configuration is still used by the local privacy canary, which looks for your terms in the files of the repository.
