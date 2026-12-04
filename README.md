# Quartermaster

A personal tool that turns the receipt mail of your grocery and restaurant orders into an order history on your own machine. It says what your next grocery order most likely holds, which dishes you order most from restaurants, and what to buy to cook those dishes at home. It places no orders and talks to no retailer.

It is written in Rust and keeps its data in one SQLite file. It follows the [REAS engineering standard](https://github.com/abenamer/reas), vendored at `standards/reas/`. The documentation is an [Open Knowledge Format bundle](docs/index.md) that targets ASD-STE100 Simplified Technical English. Full STE compliance is not verified; see the [self-audit](docs/self-audit.md).

## What it does

* **Reads your receipts.** Grocery orders of FreshDirect, and restaurant orders through Seamless, Grubhub, Toast and the shops of Square that you name as food shops. It stores the items of a receipt: the shop, the day, each product or dish with its amount and its price. It stores no subject and no body of a mail ([ADR 0021](docs/decisions/0021-store-the-extracted-items-and-not-the-mail.md)).
* **Your next order.** `qm due` lists the essentials and the extras that your latest orders hold most, a short "remember this?" list, and the items that you add by hand with a reason ([Recommendation](docs/concepts/recommendation.md)).
* **What you eat.** `qm eaten` lists the dishes that you order most from restaurants, each with the options that it usually has.
* **Cook it at home.** Keep a recipe for a meal in the desktop window, from a page that you choose; the program comes with no recipe. `qm recipe` prints the ingredients of a recipe that you kept. `qm swap` records what you use at home in place of what a recipe says. `qm basket` says what to buy for a dish: for each ingredient the product that you bought last, with the price that you last paid.
* **One name for one product.** A shop renames its products. `qm merge page` shows the receipt names side by side, and you say which are the same thing to you. Two sizes of a product stay two items.

The [command line reference](docs/reference/cli.md) lists every command, and the [changelog](CHANGELOG.md) says what changed.

## Two ways to use it

**The desktop window**, for Windows and macOS ([ADR 0033](docs/decisions/0033-the-desktop-window-is-a-thin-tauri-shell.md)). It has five screens today: "Next order", "What we eat at home", "What we eat out", "Recipes" and "Get your receipts". It needs no Docker and no terminal. More screens are planned; the command line has all of the program.

* GitHub Actions builds an installer for Windows and an application for macOS on each pull request and on `main` (`.github/workflows/app.yml`). They are artifacts of the run and are kept for 14 days.
* They are not signed, so the operating system warns before it opens them. The program is for the maintainer and a few friends for now.

**The `qm` command**, which runs as a container. See [Quick start](#quick-start).

Both keep the same kind of database file, `qm.sqlite`.

## How your receipts get in

FreshDirect has no public API and this tool does not scrape a site, so your receipts come from your own mailbox.

### A Google Takeout export

You export the mail once and give the tool the file. Nothing leaves your machine.

1. In Gmail, create a filter for `from:service@freshdirect.com` that applies a new label, `FreshDirect`, and tick "Also apply filter to matching conversations" so the old receipts get the label too.
2. Open <https://takeout.google.com>. Deselect everything, select Mail, choose "All Mail data included", deselect everything there and select only the label `FreshDirect`. Request one export as a .zip. Google takes hours to a day to build it and sends you a mail when it is ready.
3. Download the archive, or archives when Google splits a large export, into a folder of your exports directory, `~/qm-data/takeout-data/` for example. Do not unzip them: the import reads each archive in place, one message at a time, and extracts nothing. The export carries your name, address, phone and card digits. It never enters this repository.
4. Nothing to configure: the import stores the items of a receipt and no mail, so it asks for no redaction terms.

A label of FreshDirect gives the grocery orders only. For the restaurant orders too, export the whole mailbox: the import stores the mail of FreshDirect and of the restaurant platforms and nothing of another sender. An import of a later export adds only the new messages.

In the window, the screen "Get your receipts" has these steps and a file chooser. For the command, the runbook [Export your FreshDirect mail and import it](docs/runbooks/takeout-export.md) has them with the expected output.

### A fetch from Gmail, for experienced developers

`qm gmail login` and `qm fetch` read new receipts from Gmail with read-only access. You need an OAuth client of your own project in Google Cloud, and you use the option at your own risk: see [Fetch new receipts from Gmail](docs/runbooks/gmail-fetch.md). The window offers the same fetch as an advanced option with a warning ([ADR 0034](docs/decisions/0034-the-window-fetches-from-gmail-for-a-person-with-an-oauth-client.md)); it cannot sign in yet, and uses the sign-in file of `qm gmail login`.

## Privacy

Real receipts never enter this repository, even redacted; it may become public. The mail export lives outside it. See [Privacy](docs/concepts/privacy.md).

If you work in this repository with Claude Code: `.claude/settings.json` comes with the clone, and for a session that starts at the top of the repository its `deny` rules refuse a read of the places where your mail and your personal data are: `.env`, your exports directory `~/qm-data`, your configuration and state directories, and a mailbox or message file in any place. The rules name no person; `~/` is your own home directory. If you keep the exports, the configuration or the Gmail token in another place, copy `.claude/settings.local.example.json` to `.claude/settings.local.json` and write your places into it. [What a Claude session may not read](docs/concepts/privacy.md#what-a-claude-session-may-not-read) lists each rule and what the rules do not stop.

## Quick start

For the `qm` command. Nothing is installed on the host; the command runs as a container, and the database is one file. Start the Takeout export first, since Google needs time to build it.

1. `cp .env.example .env`, and `mkdir -p ~/.local/state/qrtrmastr` for the database file.
2. `docker compose build qm` builds the command.
3. Nothing to prepare in the database: the first command makes the file `qm.sqlite` in your state folder (`~/.local/state/qrtrmastr`), with its schema.
4. With the archives in place: `docker compose run --rm qm import --takeout /data/takeout-data`, then `docker compose run --rm qm due`. Inside the container your exports directory is `/data` and your configuration directory is `/config`.
5. For the restaurants: `docker compose run --rm qm eaten`, then `docker compose run --rm qm basket "<a dish of that list>"`.

`docker compose run --rm qm --help` repeats what the tool needs. [Develop and run](docs/runbooks/develop.md) covers the toolchain and the checks. [Back up the database and restore it](docs/runbooks/backup-and-restore.md) says how to copy the database file and how to put a copy back.

## Checks

    scripts/check.sh all

`scripts/check.sh` is the one list of the checks: format, compile, lint, tests, the documentation build, the supply-chain scans, the documentation checker and the privacy canary. It prints each command that it runs, and its last line names what it did not run. No check needs a database server. Every pull request runs the same script in GitHub Actions; see [ADR 0002](docs/decisions/0002-pull-requests-and-the-security-review-on-every-commit.md).

## License

MIT. The vendored REAS text is CC BY 4.0 and its examples MIT; see `standards/reas/`.
