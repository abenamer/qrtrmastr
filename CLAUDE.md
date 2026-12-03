# Claude instructions

This project follows the [REAS standard](https://github.com/abenamer/reas). Its text is vendored at [standards/reas/standard/index.md](standards/reas/standard/index.md), and the rules for Rust load from `.claude/rules/rust.md` when you touch Rust. Start at [docs/index.md](docs/index.md).

@AGENTS.md

# Commands

`scripts/check.sh` is the one list of the checks. CI and the Stop hook call it, and `scripts/check.sh lists` fails when a workflow or the hook runs one of its commands without it. Add a check to the script, never to a workflow or the hook.

- The checks: `scripts/check.sh all` runs every group, and the last line names what it did not run. No check needs a database server: the store is SQLite, and a test opens a database in memory or in a temporary file.
- One group: `scripts/check.sh rust` (toolchain, format, the layers, compile, lint, the planted lint violations, unit tests, doc tests, documentation build), `layers` (the domain and the application layer name no library of an adapter), `planted`, `toolchain`, `compile`, `database` (every test target, with the tests of the store in SQLite), `deny`, `audit`, `docs`, `privacy` (the `rules` group, then the canary over every tracked file: shapes, and your real terms when `~/.config/qrtrmastr/canary-terms.txt` exists), `rules` (the `Read` deny rules of `.claude/settings.json` and the list in `docs/concepts/privacy.md` are the same), `hooks`, `targets` (the fuzz targets, their seeds and their lockfile are in step), `unsafe` (the count of unsafe items of each package is the one of `unsafe-baseline.tsv`; it needs `cargo-geiger` 0.13.0, and `all` runs it only when the tool is there; `scripts/check.sh unsafe write` writes the baseline after a change of `Cargo.lock`, with a reason in the log for a count that grew), `lists`. Not in `all`: `scripts/check.sh fuzz` runs the seven fuzz targets, 30 seconds each; it needs `cargo-fuzz` and the nightly toolchain that the script names ([docs/runbooks/develop.md](docs/runbooks/develop.md))
- While you work: `cargo fmt --all` to format; unit tests, no database: `cargo test --lib`; one module: `cargo test --lib <module>`; the store in SQLite, no server: `cargo test --test sqlite --test sqlite_store`
- Run: `qm import --takeout <path>`, `qm due`, `qm eaten`; each command opens the database file (`QM_DATABASE`, else `qm.sqlite` in the state directory) and applies its migrations first

# Commit protocol (ADR 0002)

1. Work on a branch from `main`. Nothing is committed to `main` directly; branch protection enforces it, and the guard hook refuses the common forms of such a push as a backstop.
2. Before each commit, run the `/security-review` skill over the pending changes and record its findings and what was done about them in that day's entry of [docs/log.md](docs/log.md), even when it found nothing. The rule is literal: every commit, including a one-line follow-up, a documentation-only change and a change to the privacy canary or the hooks. A fix the review asks for goes into the same commit, and a follow-up commit gets its own review. Two commits were made without one: the bootstrap commit that created `main`, before a base existed to review against, and a three-line canary follow-up on 2026-11-13 that was reviewed retroactively the next day; neither is a precedent.
3. Run every group of `scripts/check.sh` that applies to the change, and report only the commands that ran; the script prints each one.
4. Push the branch and open a pull request. Merge only when all CI jobs pass. The seven jobs are required by branch protection.
5. A Dependabot pull request is never merged as Dependabot left it: its commit had no review, and the seven jobs are a toolchain, not the review. Redo the bump on a branch from `main` under points 1 to 4: check that the pinned commit is the one the tag names on the source repository (`git ls-remote --tags`; for an annotated tag the `^{}` line is the commit) and that it matches what Dependabot proposed, read the release notes between the two versions for changed inputs, permissions or behaviour, then review, log and open the pull request. The tag check shows what the tag names today, not that the tag is honest; the release notes and the match with Dependabot's proposal are the stronger evidence. Dependabot closes its own pull request once `main` carries the version. Push nothing to a Dependabot branch; Dependabot stops maintaining a branch that someone else has changed. Version updates arrive grouped once a month; a security update arrives on its own and is handled the same way.

# Conventions

- Layout: `src/domain` (pure), `src/application` (use cases and ports), `src/adapters` (SQLite, mail, CLI), `src/main.rs` (composition root). Add a port only at a genuine boundary, name the concrete adapter, add no forwarding layers.
- Lifecycles are enums with explicit transitions (`domain::states`). Use the identifier newtypes in `domain::ids`; never pass a bare `i64` or `String` key.
- Every change updates the OKF bundle in `docs/` the same day: the log, the changelog and the concept or reference it touches, in the words of [docs/terminology.md](docs/terminology.md). ASD-STE100 Issue 9 is a target; never claim verified compliance.
- A recommendation rule or parser version is backtested or fixture-tested and recorded in an ADR before it is the default.
- Report only the checks you executed, with their output.

# Privacy

- Real receipts never enter git; the repository may become public. The program stores the items that it extracts from a receipt and no subject and no body of a mail (ADR 0021). The tests and CI run on `tests/fixtures/synthetic/` only.
- Never print a raw mail export, `.mbox` or `.eml` file, or anything under the Takeout directory: they carry the maintainer's address and phone. The Read deny and the permission prompts are the controls; the guard hook refuses the common forms as a backstop. Inspect the orders and their lines in the database instead.
- Never log a message body, a subject or a database URL.

# Gotchas

- Migrations only add (`migrations-sqlite/`). A check constraint that lists values is named `<table>_<column>_check` and matches a `text_enum!` in `domain::states`.
- The store is one SQLite file (ADR 0032): `src/adapters/sqlite`, with its schema in `migrations-sqlite/`. A command opens the file (`QM_DATABASE`, else `qm.sqlite` in the state directory) and applies the pending migrations. Money is whole cents and a quantity whole thousandths in the store; `src/adapters/sqlite/values.rs` converts. `cargo audit` ignores nothing. Add a folder that the build reads to `Dockerfile` and `.dockerignore` too: no check builds the image.
- The desktop window (ADR 0033) is `app/`: the screens in `app/ui/` (plain HTML, CSS and JavaScript; a text of the program goes into the page with `textContent`, never as HTML), and the shell package `app/src-tauri/`, which has its own lockfile and does not build on Linux here. A thing that a screen shows or does is a method of `App` in `src/adapters/app`, with a test in `tests/app.rs`; the shell only passes values through. `.github/workflows/app.yml` compiles the shell and builds the installers.
- The hooks in `.claude/settings.json` format Rust after each edit and run the checks and the privacy canary before a turn ends; reading `.env`, the local fixtures, `backups/` or the mail export is denied there, and the guard hook refuses the common forms of `docker compose down -v`, `docker volume rm`, a forced push, a push to main, and a command that prints an export. The hook is best effort; the denies, the prompts and branch protection are the controls.
