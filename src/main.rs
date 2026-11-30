//! The composition root (REAS-ARCH-001): the one place that builds the concrete adapters and
//! wires them to the use cases. Every command fails with a non-zero exit status when its use
//! case fails (REAS-RUST-005). The clock is read here and passed in; the domain never reads it.

use std::process::ExitCode;

use clap::Parser;
use secrecy::ExposeSecret;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::filter_fn;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use qrtrmastr::adapters::cli::merge::{read_choices, render_merge_page};
use qrtrmastr::adapters::cli::page::{render_eaten_page, render_habit_page};
use qrtrmastr::adapters::cli::wire::{DueReportJson, HabitReportJson, SimpleReportJson};
use qrtrmastr::adapters::cli::{
    Cli, Command, GmailAction, MergeAction, NOTHING_NEW, ShopAnswer, SwapAction, ask_reason,
    ask_shop, json_text, log_line_is_safe, render_added, render_basket, render_due, render_eaten,
    render_habit, render_import, render_meals, render_outline, render_recipe, render_recipes,
    render_shop_changed, render_shops, render_simple, render_swaps, render_unread_rows,
    terminal_lines, terminal_text,
};
use qrtrmastr::adapters::config::{ConfigError, Settings};
use qrtrmastr::adapters::mail::PlatformMail;
use qrtrmastr::adapters::mail::gmail::{self, Endpoints, GmailApi, GmailError, SignIn, TokenFile};
use qrtrmastr::adapters::mail::takeout::TakeoutExport;
use qrtrmastr::adapters::postgres::PostgresStore;
use qrtrmastr::adapters::receipts::outline::page_outline;
use qrtrmastr::adapters::receipts::registry::Registry;
use qrtrmastr::adapters::receipts::seamless::MealParsers;
use qrtrmastr::adapters::recipes;
use qrtrmastr::application::basket::FillBasket;
use qrtrmastr::application::eaten::{EatenOptions, WhatWeEat};
use qrtrmastr::application::import::ImportMail;
use qrtrmastr::application::list::ManageList;
use qrtrmastr::application::meals::ParseMeals;
use qrtrmastr::application::merge::MergeProducts;
use qrtrmastr::application::migrate::Migrate;
use qrtrmastr::application::outline::{OutlineMail, PageLine};
use qrtrmastr::application::parse::ParsePending;
use qrtrmastr::application::ports::{HomeSwaps, MailSource, RawMessageStore, ShopChoices};
use qrtrmastr::application::recommend::{Due, DueOptions, HabitOptions};
use qrtrmastr::domain::ids::AdditionId;
use qrtrmastr::domain::list::ItemText;
use qrtrmastr::domain::meal::MealName;
use qrtrmastr::domain::recipe::Recipe;
use qrtrmastr::domain::recommend::days_between;
use qrtrmastr::domain::states::Platform;
use qrtrmastr::domain::swap::Swap;

fn main() -> ExitCode {
    // html5ever warns once per misplaced node in a mail's tables ("foster parenting not
    // implemented"); in a whole mailbox that is millions of lines and no defect. The warnings
    // stay hidden unless RUST_LOG names html5ever itself.
    let html5ever = if std::env::var("RUST_LOG").is_ok_and(|value| value.contains("html5ever")) {
        "html5ever=warn"
    } else {
        "html5ever=error"
    };
    #[expect(
        clippy::expect_used,
        reason = "the directive is one of the two constants above"
    )]
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info"))
        .add_directive(html5ever.parse().expect("a constant directive is valid"));
    // A directive of RUST_LOG for a module of a library would win over the directive above,
    // so a second filter holds the libraries that print mail or tokens at a safe level,
    // whatever RUST_LOG asks (`log_line_is_safe`).
    let no_mail_text = filter_fn(|meta| log_line_is_safe(meta.target(), meta.level()));
    tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .with(filter)
        .with(no_mail_text)
        .init();
    let cli = Cli::parse();
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("error: cannot start the runtime: {error}");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(run(cli)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {}", error_text(&error));
            ExitCode::FAILURE
        }
    }
}

async fn connect(settings: &Settings) -> anyhow::Result<PostgresStore> {
    Ok(PostgresStore::connect(
        settings.database_url.expose_secret(),
        settings.db_max_connections,
    )
    .await?)
}

fn token_file(settings: &Settings) -> anyhow::Result<TokenFile> {
    let dir = settings
        .state_dir
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("no state directory; set QM_STATE"))?;
    Ok(TokenFile::in_dir(dir))
}

/// Stores the new messages of a source and parses the FreshDirect receipts that wait: what
/// `qm import` and `qm fetch` share.
async fn import_from(
    source: impl MailSource,
    settings: &Settings,
    show_unread_rows: bool,
) -> anyhow::Result<()> {
    let reader = PlatformMail::new(settings.file.import.sender_platforms());
    let store = connect(settings).await?;
    // The pages of the receipts stay in memory from the import to the parse run and are not
    // stored: the store keeps what a parser extracts, not the mail (ADR 0021).
    let import = ImportMail::new(source, reader, store.clone())
        .keeping_pages_of(&[
            Platform::Freshdirect,
            Platform::Seamless,
            Platform::Grubhub,
            Platform::Toast,
            Platform::Square,
        ])
        .keeping_unsorted_pages_of(&[Platform::Seamless, Platform::Grubhub])
        .run()
        .await?;
    let parse = ParsePending::new(store.clone(), Registry::default())
        .run(Platform::Freshdirect, &import.pages)
        .await?;
    print!("{}", render_import(&import, &parse));
    let mut nothing_new = import.inserted == 0 && parse.attempts() == 0;
    // Seamless and Grubhub have a parser (ADR 0024), and Toast has one (ADR 0025); the
    // receipts of the other restaurant platforms wait.
    let meals = ParseMeals::new(store, MealParsers);
    for platform in [
        Platform::Seamless,
        Platform::Grubhub,
        Platform::Toast,
        Platform::Square,
    ] {
        let report = meals.run(platform, &import.pages).await?;
        print!("{}", render_meals(platform, &report));
        nothing_new = nothing_new && report.attempts() == 0 && report.waiting_for_a_choice == 0;
    }
    if nothing_new {
        print!("{NOTHING_NEW}");
    }
    if show_unread_rows {
        print!("{}", render_unread_rows(&parse));
    }
    Ok(())
}

/// `qm gmail login`: the consent in the user's browser, then the refresh token into its file.
async fn gmail_login(settings: &Settings) -> anyhow::Result<()> {
    use std::io::{BufRead, IsTerminal};

    let credentials = settings.gmail.clone().ok_or(GmailError::NoCredentials)?;
    let file = token_file(settings)?;
    if !std::io::stdin().is_terminal() {
        anyhow::bail!("`qm gmail login` asks you to paste an address; run it in a terminal");
    }
    let endpoints = Endpoints::default();
    let sign_in = SignIn::begin()?;
    eprintln!(
        "1. Open this address in a browser and approve read-only access to your mail:\n\n{}\n\n\
         2. The browser then goes to an address that starts with {} and shows an error page:\n   \
         nothing listens there, and that is expected.\n\
         3. Copy that whole address from the address bar, paste it here and press Enter.\n",
        sign_in.authorization_url(&endpoints, &credentials),
        gmail::REDIRECT_URI
    );
    let mut pasted = String::new();
    std::io::stdin().lock().read_line(&mut pasted)?;
    let code = sign_in.code_from_redirect(&pasted)?;
    let refresh = tokio::task::spawn_blocking(move || {
        sign_in.exchange(&gmail::agent(true), &endpoints, &credentials, &code)
    })
    .await??;
    file.save(&refresh)?;
    println!("signed in; `qm fetch` reads your new receipts");
    Ok(())
}

/// The text of a failed command for the terminal (REAS-SEC-006).
///
/// An error can quote a stored value, a path or an answer of a server, so its text is
/// encoded as one line. A configuration error is the exception: its text is the program's own,
/// it holds configuration only. Its line breaks stay; each line is still encoded. The error must be
/// the configuration error alone: with a context beside it, the text is one line like any other.
fn error_text(error: &anyhow::Error) -> String {
    let text = format!("{error:#}");
    if error.chain().len() == 1 && error.downcast_ref::<ConfigError>().is_some() {
        terminal_lines(&text)
    } else {
        terminal_text(&text)
    }
}

async fn run(cli: Cli) -> anyhow::Result<()> {
    let settings = Settings::load()?;
    match cli.command {
        Command::Migrate => {
            let store = connect(&settings).await?;
            let report = Migrate::new(store).run().await?;
            for applied in &report.applied {
                println!("applied {}", terminal_text(&applied.to_string()));
            }
            println!(
                "{} applied now, {} already applied",
                report.applied.len(),
                report.already_applied
            );
            Ok(())
        }
        Command::Import {
            takeout,
            show_unread_rows,
        } => import_from(TakeoutExport::new(takeout), &settings, show_unread_rows).await,
        Command::Outline {
            takeout,
            platform,
            kind,
            top,
        } => {
            let reader = PlatformMail::new(settings.file.import.sender_platforms());
            let outline = |html: &str| {
                page_outline(html)
                    .iter()
                    .map(|line| PageLine {
                        text: line.text(),
                        pattern: line.pattern(),
                    })
                    .collect()
            };
            let report = OutlineMail::new(TakeoutExport::new(takeout), reader, outline)
                .run(platform, kind)
                .await?;
            print!("{}", render_outline(&report, top));
            Ok(())
        }
        Command::Gmail {
            action: GmailAction::Login,
        } => gmail_login(&settings).await,
        Command::Fetch {
            since,
            max,
            show_unread_rows,
        } => {
            let credentials = settings.gmail.clone().ok_or(GmailError::NoCredentials)?;
            let refresh = token_file(&settings)?.load()?;
            // A week of overlap costs a few known messages and covers a late delivery.
            let after = match since {
                Some(day) => Some(day.to_zoned_datetime(jiff::tz::TimeZone::UTC)?.timestamp()),
                None => connect(&settings)
                    .await?
                    .newest_received_at()
                    .await?
                    // The time of a message is the Date header its sender wrote: one in the future
                    // must not move the search past today.
                    .map(|newest| {
                        newest
                            .min(jiff::Timestamp::now())
                            .saturating_sub(jiff::SignedDuration::from_hours(7 * 24))
                    })
                    .transpose()?,
            };
            let senders: Vec<String> = settings
                .file
                .import
                .sender_platforms()
                .into_iter()
                .map(|(sender, _)| sender)
                .collect();
            let endpoints = Endpoints::default();
            let agent = gmail::agent(true);
            // The HTTP client blocks; keep it off the executor (REAS-RUST-007).
            let access = {
                let (agent, endpoints) = (agent.clone(), endpoints.clone());
                tokio::task::spawn_blocking(move || {
                    gmail::access_token(&agent, &endpoints, &credentials, &refresh)
                })
                .await??
            };
            let source = GmailApi::new(
                agent,
                &endpoints,
                access,
                gmail::search_query(&senders, after),
                max,
            );
            import_from(source, &settings, show_unread_rows).await
        }
        Command::Due {
            as_of,
            include_tentative,
            include_lapsed,
            include_not_due,
            simple,
            json,
            top,
            gap,
            remember,
            seed,
            html,
        } => {
            let store = connect(&settings).await?;
            let due = Due::new(store, settings.file.recommend.thresholds());
            let as_of = as_of.unwrap_or_else(|| jiff::ZonedDateTime::now().date());
            if !simple && !gap {
                // The habit rule is the default (ADR 0009).
                // The shuffle of the reminders is fixed for a day unless a seed is given.
                let options = HabitOptions {
                    extras: top,
                    remember,
                    seed: seed.unwrap_or_else(|| {
                        // The day as a number: the days since the first day of year 1, that day counted.
                        days_between(jiff::civil::date(1, 1, 1), as_of)
                            .saturating_add(1)
                            .unsigned_abs()
                    }),
                };
                let report = due.run_habit(options, as_of).await?;
                if html {
                    print!("{}", render_habit_page(&report));
                } else if json {
                    println!("{}", json_text(&HabitReportJson::from(&report))?);
                } else {
                    print!("{}", render_habit(&report));
                }
            } else if simple {
                let report = due.run_simple().await?;
                if json {
                    println!("{}", json_text(&SimpleReportJson::from(&report))?);
                } else {
                    print!("{}", render_simple(&report));
                }
            } else {
                let options = DueOptions {
                    include_tentative,
                    include_lapsed,
                    include_not_due,
                };
                let report = due.run(as_of, options).await?;
                if json {
                    println!("{}", json_text(&DueReportJson::from(&report))?);
                } else {
                    print!("{}", render_due(&report));
                }
            }
            Ok(())
        }
        Command::Add { item, reason } => {
            let item = ItemText::parse(&item.join(" "))?;
            // Every addition carries its reason (ADR 0011): asked for when it is not given.
            let reason = match reason {
                Some(reason) => reason,
                None if std::io::IsTerminal::is_terminal(&std::io::stdin()) => {
                    ask_reason(item.as_str(), std::io::stdin().lock(), std::io::stderr())?
                        .ok_or_else(|| anyhow::anyhow!("no reason given; nothing was added"))?
                }
                None => anyhow::bail!(
                    "say why with --reason: out-of-stock, running-low, recipe, new-food or repeat-favorite"
                ),
            };
            let store = connect(&settings).await?;
            let today = jiff::ZonedDateTime::now().date();
            let added = ManageList::new(store).add(item, reason, today).await?;
            print!("{}", render_added(&added));
            Ok(())
        }
        Command::Drop { id } => {
            let store = connect(&settings).await?;
            if ManageList::new(store).drop(AdditionId::new(id)?).await? {
                println!("dropped {id}");
                Ok(())
            } else {
                anyhow::bail!("no addition has the number {id}")
            }
        }
        Command::Eaten { top, drinks, html } => {
            let store = connect(&settings).await?;
            let report = WhatWeEat::new(store)
                .report(EatenOptions { top, drinks })
                .await?;
            let book = recipes::built_in()?;
            if html {
                print!("{}", render_eaten_page(&report, &book));
            } else {
                print!("{}", render_eaten(&report, &book));
            }
            Ok(())
        }
        Command::Recipe { name } => {
            let book = recipes::built_in()?;
            let name = name.join(" ");
            if name.trim().is_empty() {
                print!("{}", render_recipes(&book));
                return Ok(());
            }
            let Some(recipe) = book.named(&name) else {
                anyhow::bail!("no recipe for that name; `qm recipe` lists the recipes");
            };
            // The swaps of the user are read on top of the recipe.
            let swaps = connect(&settings).await?.swaps().await?;
            print!("{}", render_recipe(recipe, &swaps));
            Ok(())
        }
        Command::Basket { names } => {
            let book = recipes::built_in()?;
            if names.iter().all(|name| name.trim().is_empty()) {
                println!("name the dishes: qm basket \"tuna roll\" \"pepperoni pizza\"");
                print!("{}", render_recipes(&book));
                return Ok(());
            }
            let mut chosen = Vec::new();
            for name in &names {
                let Some(recipe) = book.named(name) else {
                    anyhow::bail!(
                        "no recipe is named {}; `qm recipe` lists the recipes",
                        terminal_text(name)
                    );
                };
                // A dish that is named two times is in the basket one time.
                if !chosen.iter().any(|c: &&Recipe| c.name == recipe.name) {
                    chosen.push(recipe);
                }
            }
            let store = connect(&settings).await?;
            let baskets = FillBasket::new(store).baskets(&chosen, &book).await?;
            print!("{}", render_basket(&baskets));
            Ok(())
        }
        Command::Swap { action } => {
            let store = connect(&settings).await?;
            match action {
                None => {}
                Some(SwapAction::Add {
                    says,
                    at_home,
                    dietary,
                }) => {
                    let swap = Swap::new(&says, &at_home, dietary)?;
                    let new = store.put_swap(&swap).await?;
                    println!("{}", if new { "added" } else { "changed" });
                }
                Some(SwapAction::Remove { says }) => {
                    if !store.remove_swap(&says).await? {
                        anyhow::bail!("no swap for these words; `qm swap` lists your swaps");
                    }
                    println!("removed");
                }
            }
            let book = recipes::built_in()?;
            print!("{}", render_swaps(&store.swaps().await?, &book));
            Ok(())
        }
        Command::Shops {
            food,
            not_food,
            list,
        } => {
            // Square is the one platform whose shops are of many kinds (ADR 0026).
            let platform = Platform::Square;
            let store = connect(&settings).await?;
            if list {
                print!("{}", render_shops(&store.known_shops(platform).await?));
                return Ok(());
            }
            if !food.is_empty() || !not_food.is_empty() {
                for (names, sells_food) in [(&food, true), (&not_food, false)] {
                    for name in names {
                        let shop = MealName::parse(name)?;
                        let changed = store.choose(platform, &shop, sells_food).await?;
                        print!("{}", render_shop_changed(&shop, sells_food, changed));
                    }
                }
                println!("import the mail again to read the receipts of the shops with food");
                return Ok(());
            }
            let known = store.known_shops(platform).await?;
            if known.waiting.is_empty() {
                println!("no shop waits for your choice");
                return Ok(());
            }
            if !std::io::IsTerminal::is_terminal(&std::io::stdin()) {
                print!("{}", render_shops(&known));
                println!("answer with `qm shops --food NAME` or `qm shops --not-food NAME`");
                return Ok(());
            }
            let mut answered = 0_usize;
            for shop in &known.waiting {
                let answer = ask_shop(shop.as_str(), std::io::stdin().lock(), std::io::stderr())?;
                let sells_food = match answer {
                    ShopAnswer::Food => true,
                    ShopAnswer::NoFood => false,
                    ShopAnswer::Skip => continue,
                    ShopAnswer::Quit => break,
                };
                let _ = store.choose(platform, shop, sells_food).await?;
                answered = answered.saturating_add(1);
            }
            println!("{answered} answer(s) stored; import the mail again to read the receipts");
            Ok(())
        }
        Command::Merge { action } => {
            let merge = MergeProducts::new(connect(&settings).await?);
            match action {
                MergeAction::Page => print!("{}", render_merge_page(&merge.overview().await?)?),
                MergeAction::Apply { file } => {
                    let wanted = match file {
                        Some(path) => read_choices(std::fs::File::open(&path).map_err(|e| {
                            anyhow::anyhow!("cannot open {}: {}", path.display(), e.kind())
                        })?)?,
                        None => read_choices(std::io::stdin().lock())?,
                    };
                    let applied = merge.apply(&wanted).await?;
                    println!(
                        "{} merged item(s) in the file, {} receipt name(s) set apart; {} receipt \
                         name(s) changed their item",
                        applied.items, applied.apart, applied.moved
                    );
                }
            }
            Ok(())
        }
        Command::EraseStoredMail { yes } => {
            let store = connect(&settings).await?;
            if yes {
                let erased = store.erase_stored_mail_text().await?;
                println!(
                    "emptied the stored subject and body of {} message(s) and the stored cells of \
                     {} anomaly row(s); the orders and their lines are as they were",
                    erased.messages, erased.anomalies
                );
                if erased.never_parsed > 0 {
                    println!(
                        "{} of the messages were receipts that no parser had read; they get an \
                         order when you import their mail again",
                        erased.never_parsed
                    );
                }
            } else {
                let held = store.stored_mail_text().await?;
                println!(
                    "{} message(s) hold a stored subject or body, and {} anomaly row(s) hold \
                     stored cells; nothing is changed. Run `qm erase-stored-mail --yes` to empty \
                     them. The subject and the body cannot be read back afterwards.",
                    held.messages, held.anomalies
                );
                if held.never_parsed > 0 {
                    println!(
                        "{} of the messages are receipts that no parser has read yet. Run \
                         `qm import` or `qm fetch` one time first: it parses them from their \
                         stored page. After `--yes` they wait for a new import of their mail.",
                        held.never_parsed
                    );
                }
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn a_configuration_error_keeps_its_lines_and_any_other_error_is_one_line() {
        // A configuration error is the program's own text with a path in it. The path is
        // outside data: a control character in it is shown as text.
        let file_error = |path: &str| ConfigError::File {
            path: PathBuf::from(path),
            reason: "unknown variant at import.restaurant_senders".to_owned(),
        };
        let shown = error_text(&anyhow::Error::from(file_error("/config/a\u{1b}[2J.toml")));
        assert!(
            shown.starts_with("cannot read the configuration file /config/a\\u{1b}[2J.toml:"),
            "{shown:?}"
        );
        assert!(!shown.contains('\u{1b}'));

        // A configuration error with a context is not the program's own text alone.
        let with_context = anyhow::Error::from(file_error("/config/config.toml"))
            .context("stored value x\nerror: forged");
        let shown = error_text(&with_context);
        assert!(!shown.contains('\n'), "{shown:?}");
        assert!(
            shown.starts_with("stored value x\\u{a}error: forged: cannot read the configuration"),
            "{shown:?}"
        );

        // Any other error can quote outside data: a line break in it would forge a line.
        let other = anyhow::anyhow!("row 7 holds \"x\nerror: forged\u{1b}[2J\"");
        let shown = error_text(&other.context("list the purchases"));
        assert_eq!(
            shown,
            "list the purchases: row 7 holds \"x\\u{a}error: forged\\u{1b}[2J\""
        );
    }
}
