//! The command line, an inbound adapter: it turns arguments into use-case calls in `main.rs`
//! and renders the reports the use cases return.

pub mod merge;
pub mod page;
pub mod wire;

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use jiff::civil::Date;

use crate::application::eaten::EatenReport;
use crate::application::import::ImportReport;
use crate::application::list::Added;
use crate::application::meals::MealReport;
use crate::application::outline::OutlineReport;
use crate::application::parse::ParseReport;
use crate::application::ports::{KnownShops, ShopChanged};
use crate::application::recommend::{DueReport, HabitReport, SimpleReport};
use crate::domain::bakeoff::{Bakeoff, LIST_LENGTHS, Rule};
use crate::domain::basket::DishBasket;
use crate::domain::eaten::{Eaten, OptionCount};
use crate::domain::meal::MealName;
use crate::domain::recipe::{Recipe, RecipeBook};
use crate::domain::recommend::Status;
use crate::domain::states::{AddReason, MessageKind, Platform};
use crate::domain::swap::{Swap, swap_for, touches};

/// The arguments of one run of `qm`, as `clap` parses them. The help text of the program is
/// in the `about` and `long_about` of the attribute below, not in this comment.
#[derive(Debug, Parser)]
#[command(
    name = "qm",
    version,
    about = "Quartermaster: a grocery order history from receipt emails, and a recommended next cart",
    long_about = "Quartermaster: a grocery order history from receipt emails, and a recommended next cart.\n\n\
        The tool needs a Google Takeout export of your mail. It talks to no retailer \
        and reads no mailbox. In Gmail, give the receipts a label with a filter on \
        from:service@freshdirect.com; at https://takeout.google.com export Mail, that label only, \
        as a .zip; put the archive in your exports directory (~/qm-data, /data inside the container) \
        and import that folder: archives are read in place, one after the other. An export of \
        the whole mailbox works too: only mail from FreshDirect and from the restaurant \
        platforms in the configuration (Seamless, Grubhub, Toast, Square, Clover, DoorDash) is \
        stored, and only FreshDirect receipts are parsed so far. \
        The tool stores the items of each receipt, and no subject and no body of a mail. \
        The steps, with the expected output: docs/runbooks/takeout-export.md"
)]
pub struct Cli {
    /// The command to run.
    #[command(subcommand)]
    pub command: Command,
}

/// The commands of `qm`.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Apply the pending database migrations. Running it again applies nothing.
    Migrate,
    /// Import Google Takeout exports: store the FreshDirect and restaurant-platform mail, then
    /// parse the new FreshDirect receipts. Idempotent: messages already stored are skipped.
    ///
    /// The path is a folder that holds the .zip archives as Google delivers them, one archive,
    /// or an unzipped `Takeout/Mail/<label>.mbox` file. Archives are read in place, one at a
    /// time; nothing is extracted. Through Compose the path starts with /data. How to
    /// request the export: docs/runbooks/takeout-export.md
    Import {
        /// A folder of Takeout archives, one archive, or one mailbox file.
        #[arg(long, visible_alias = "mbox", value_name = "PATH")]
        takeout: PathBuf,
        /// Also print each row of a receipt that the parser could not read, as its shape:
        /// a for a letter, 9 for a digit. No text of the row is printed.
        #[arg(long)]
        show_unread_rows: bool,
    },
    /// Read the new receipts straight from Gmail, then store and parse them as `qm import`
    /// does. Needs `qm gmail login` once. Reads the mail of the configured senders received
    /// since a week before the newest stored message; known messages are skipped.
    Fetch {
        /// Read mail received since this day instead.
        #[arg(long, value_name = "YYYY-MM-DD")]
        since: Option<Date>,
        /// The most messages one run reads.
        #[arg(long, default_value_t = 500, value_name = "N")]
        max: usize,
        /// Also print each row of a receipt that the parser could not read, as its shape:
        /// a for a letter, 9 for a digit. No text of the row is printed.
        #[arg(long)]
        show_unread_rows: bool,
    },
    /// Sign in to Gmail for `qm fetch`.
    Gmail {
        /// What to do with the Gmail sign-in.
        #[command(subcommand)]
        action: GmailAction,
    },
    /// Compare four rules for the next order on your latest orders: the habit rule of
    /// `qm due`, recency and frequency, a chance in closed form, and a chance from samples.
    /// Each rule sees only the orders before the one it is tested on. It changes nothing.
    Bakeoff {
        /// How many of the latest orders to test the rules on.
        #[arg(long, default_value_t = 60, value_name = "N")]
        orders: usize,
        /// The seed of the samples of the sampled rule. One seed gives one result.
        #[arg(long, default_value_t = 1, value_name = "NUMBER")]
        seed: u64,
    },
    /// What your next order most likely holds: the essentials (in a quarter of your latest
    /// orders), some extras, and a few things you used to buy. `--gap` and `--simple` are the
    /// two older rules.
    Due {
        /// How many extras to list after the essentials.
        #[arg(long, default_value_t = 10, value_name = "N")]
        top: usize,
        /// How many "remember this?" products to list.
        #[arg(long, default_value_t = 5, value_name = "N")]
        remember: usize,
        /// The seed of the "remember this?" shuffle; the day when omitted, so the list
        /// changes each day. Give another number for another list.
        #[arg(long, value_name = "NUMBER")]
        seed: Option<u64>,
        /// Use the gap rule instead: items whose usual gap between purchases has passed.
        #[arg(long, conflicts_with = "simple")]
        gap: bool,
        /// The day to judge from; today when omitted.
        #[arg(long, value_name = "YYYY-MM-DD")]
        as_of: Option<Date>,
        /// Also list items bought on too few days for a usual gap that the rule trusts.
        #[arg(long)]
        include_tentative: bool,
        /// Also list items not bought for more than three usual gaps.
        #[arg(long)]
        include_lapsed: bool,
        /// Also list items that are not due yet.
        #[arg(long)]
        include_not_due: bool,
        /// Use the simple rule instead: in at least half your orders and missing from the last.
        #[arg(long)]
        simple: bool,
        /// Print JSON instead of a table.
        #[arg(long)]
        json: bool,
        /// Print a web page instead of a table: `qm due --html > ~/next-order.html`, then open
        /// the file in a browser. Not with --gap or --simple.
        #[arg(long, conflicts_with_all = ["json", "gap", "simple"])]
        html: bool,
    },
    /// Add an item to your next order by hand, with the reason. `qm due` lists your additions
    /// until an order is delivered after them. Without --reason the command asks.
    Add {
        /// What to add, as you would search for it: `qm add miso paste`.
        #[arg(required = true, value_name = "ITEM")]
        item: Vec<String>,
        /// Why: out-of-stock (you ran out), running-low (almost out), recipe, new-food or
        /// repeat-favorite.
        #[arg(long, value_name = "REASON")]
        reason: Option<AddReason>,
    },
    /// Remove one of your additions; the number is the one `qm due` prints before it.
    Drop {
        /// The number of the addition to remove.
        #[arg(value_name = "NUMBER")]
        id: i64,
    },
    /// Show what the mail of one platform looks like, with each letter and digit masked:
    /// `qm outline --takeout ~/Takeout --platform seamless`. For the person who writes the
    /// parser of a platform. It reads the mail and stores nothing; only words that any
    /// receipt prints, such as Subtotal and Tip, stay readable.
    Outline {
        /// A Takeout mailbox, archive or folder to read.
        #[arg(long, value_name = "PATH")]
        takeout: PathBuf,
        /// The platform: seamless, grubhub, doordash, toast, square, clover or freshdirect.
        #[arg(long, value_name = "PLATFORM")]
        platform: Platform,
        /// The kind of mail: receipt, placed, updated or unknown.
        #[arg(long, value_name = "KIND", default_value = "receipt")]
        kind: MessageKind,
        /// How many layouts to print in full, the one with the most messages first.
        #[arg(long, default_value_t = 3, value_name = "N")]
        top: usize,
    },
    /// The dishes that you order most from restaurants, each with the options that it
    /// usually has: a "Margherita Pizza" that you order large with pepperoni each time is
    /// listed so. Drinks are left out unless you ask for them.
    Eaten {
        /// How many dishes to list.
        #[arg(long, default_value_t = 25, value_name = "N")]
        top: usize,
        /// List the drinks too.
        #[arg(long)]
        drinks: bool,
        /// Print a web page instead of a table: `qm eaten --html > ~/what-we-eat.html`, then
        /// open the file in a browser.
        #[arg(long)]
        html: bool,
    },
    /// The recipe for a dish that you order: its ingredients with their amounts, and the
    /// page that it is from. Without a name the command lists the recipes. The recipes are
    /// the ones that you kept in the window, on the screen "Recipes"; `qm` comes with none
    /// and looks up nothing on the web.
    Recipe {
        /// The name of a recipe or of a dish: `qm recipe margherita pizza`.
        #[arg(value_name = "NAME")]
        name: Vec<String>,
    },
    /// What to buy to cook dishes at home: `qm basket "tuna roll" "pepperoni pizza"`. For
    /// each dish the list leads with the things that the dish is made of and names, for
    /// each, the product of that kind that you bought last; a thing that you never bought
    /// is in plain words. Salt, oil and the like are in one line after them. Your home
    /// swaps are applied. The amounts are in `qm recipe`.
    Basket {
        /// The names of recipes or of dishes, each in quotation marks when it has a space.
        #[arg(value_name = "NAME")]
        names: Vec<String>,
    },
    /// What you use at home in place of what a recipe says: `qm swap add rice "brown rice"`.
    /// You say an ingredient in plain words, and the swap is for each ingredient of that
    /// kind in each recipe: `rice` is the sushi rice and the jasmine rice, and not the rice
    /// vinegar. A recipe is not changed; `qm recipe` shows the swap beside the ingredient.
    /// Without an action the command lists your swaps and the recipes that each touches.
    Swap {
        /// What to do; nothing lists the swaps.
        #[command(subcommand)]
        action: Option<SwapAction>,
    },
    /// Say which shops of Square sell food. Square is the payment system of shops of every
    /// kind, and `qm` stores the receipts of the shops that you name as food and of no
    /// other. Without an option the command asks about each shop that waits. After your
    /// answers, import the mail again.
    Shops {
        /// A shop that sells food, by its name: `qm shops --food "Example Bakery"`.
        #[arg(long, value_name = "NAME")]
        food: Vec<String>,
        /// A shop that sells no food. Its name and its orders are removed from the store.
        /// The name that you type stays in the history of your shell; the question of
        /// `qm shops` without an option leaves none.
        #[arg(long, value_name = "NAME")]
        not_food: Vec<String>,
        /// List the shops and change nothing.
        #[arg(long, conflicts_with_all = ["food", "not_food"])]
        list: bool,
    },
    /// Say which receipt names are one item to you. A store renames a product, and you
    /// switch from one product to another that you use the same way; `qm due` then counts
    /// them as one. Two sizes are never one item.
    Merge {
        /// What to do.
        #[command(subcommand)]
        action: MergeAction,
    },
}

/// The actions of `qm swap`.
#[derive(Debug, Subcommand)]
pub enum SwapAction {
    /// Add a swap, or change the one for the same words: `qm swap add "coconut oil"
    /// "canola oil" --dietary`.
    Add {
        /// What a recipe says, in plain words: `rice`, `coconut oil`.
        #[arg(value_name = "RECIPE_SAYS")]
        says: String,
        /// What you use at home: `brown rice`.
        #[arg(value_name = "AT_HOME")]
        at_home: String,
        /// You avoid the ingredient for a reason of diet. `qm` is a help for shopping and
        /// gives no advice about a diet.
        #[arg(long)]
        dietary: bool,
    },
    /// Remove the swap for these words: `qm swap remove rice`.
    Remove {
        /// What a recipe says, as you gave it when you added the swap.
        #[arg(value_name = "RECIPE_SAYS")]
        says: String,
    },
}

/// The actions of `qm merge`.
#[derive(Debug, Subcommand)]
pub enum MergeAction {
    /// Print a web page with your receipt names: `qm merge page > ~/merge.html`, then open
    /// the file in a browser. Choose on the page, then save your choices to a file. The page
    /// changes nothing.
    Page,
    /// Apply the file of choices that the page saved: `qm merge apply qm-merges.json`. All
    /// of the file is applied or nothing. Each merge can be taken apart again on the page.
    Apply {
        /// The file that the page saved. Without it the command reads standard input:
        /// `qm merge apply < qm-merges.json`.
        #[arg(value_name = "FILE")]
        file: Option<PathBuf>,
    },
}

/// The actions of `qm gmail`.
#[derive(Debug, Subcommand)]
pub enum GmailAction {
    /// Give the tool read-only access to your mail. It prints an address to open in a
    /// browser, you approve, and you paste back the address the browser ends on. The sign-in
    /// is kept in a file only you can read. Setup: docs/runbooks/gmail-fetch.md
    Login,
}

/// Whether a log line of `target` at `level` may be printed, whatever `RUST_LOG` asks for.
/// Two libraries print what this tool must never log. html5ever prints the tokens of a mail
/// at debug and trace. ureq prints every byte it sends and receives at
/// trace: the Gmail tokens and the raw messages among them. The warnings of html5ever and
/// the debug lines of ureq carry neither. Every other target follows `RUST_LOG`.
pub fn log_line_is_safe(target: &str, level: &tracing::Level) -> bool {
    if target.starts_with("html5ever") {
        *level <= tracing::Level::WARN
    } else if target.starts_with("ureq") {
        *level <= tracing::Level::DEBUG
    } else {
        true
    }
}

/// The report of `qm import` and `qm fetch` as lines for the terminal: the counts of the
/// messages read, the new messages by platform when there are new ones, one line for each
/// malformed message, and the counts of the parse step when the step read a receipt. A
/// message key is outside data and goes through [`terminal_text`].
///
/// The report says what this run did. It does not print a count over all the mail of before,
/// and it does not ask the user to do a thing that changes nothing: the line about receipts
/// that wait is printed only for the receipts that no parser has read yet.
pub fn render_import(import: &ImportReport, parse: &ParseReport) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "messages read {}, new {}, already known {}, from other senders {}\n",
        import.read, import.inserted, import.already_known, import.other_sender
    ));
    if !import.inserted_by_platform.is_empty() {
        let by_platform: Vec<String> = import
            .inserted_by_platform
            .iter()
            .map(|(platform, count)| format!("{platform} {count}"))
            .collect();
        out.push_str(&format!("new by platform: {}\n", by_platform.join(", ")));
    }
    for m in &import.malformed {
        out.push_str(&format!("malformed: {}\n", terminal_text(m)));
    }
    if parse.attempts() > 0 || parse.conflicts > 0 {
        out.push_str(&format!(
            "freshdirect receipts parsed {}, partial {}, failed {}, unsupported {}, anomalies {}",
            parse.parsed, parse.partial, parse.failed, parse.unsupported, parse.anomalies
        ));
        if parse.conflicts > 0 {
            out.push_str(&format!(", conflicts {}", parse.conflicts));
        }
        out.push('\n');
    }
    out.push_str(&never_read_line("freshdirect", parse.never_read));
    out
}

/// The line for the receipts of a platform that no parser has read and whose mail was not
/// in the run; empty when there are none.
fn never_read_line(platform: &str, never_read: usize) -> String {
    if never_read == 0 {
        return String::new();
    }
    format!(
        "{never_read} {platform} receipt(s) were never read: their mail was not in this run. \
         Run `qm import` over the export that holds them, or `qm fetch --since` with an earlier day.\n"
    )
}

/// The last line of a run that stored no new message and read no receipt.
pub const NOTHING_NEW: &str = "nothing new: no new mail and no receipt to read\n";

/// The rows that the parser could not read, one line for each: the order number, the position
/// of the row, the reason, and the shape of each cell between `|` signs. A shape has `a`, `A`
/// and `9` in place of each letter and digit, so the lines hold no text of a receipt; the
/// other characters of a cell are outside data and go through [`terminal_text`].
pub fn render_unread_rows(parse: &ParseReport) -> String {
    let mut out = String::new();
    for row in &parse.unread_rows {
        let cells: Vec<String> = row.shape.iter().map(|cell| terminal_text(cell)).collect();
        out.push_str(&format!(
            "unread row: order {} row {} ({}): {}\n",
            terminal_text(&row.order_number),
            row.row_index,
            terminal_text(&row.reason),
            cells.join(" | ")
        ));
    }
    out
}

/// The lines of `qm import` and `qm fetch` for the receipts of one restaurant platform: the
/// counts when the run read a receipt of the platform, and the line for the receipts that
/// were never read. Empty when the run read none and none waits for its first attempt.
pub fn render_meals(platform: Platform, report: &MealReport) -> String {
    let mut out = String::new();
    if report.attempts() > 0 || report.conflicts > 0 {
        out.push_str(&format!(
            "{platform} receipts parsed {}, partial {}, failed {}, unsupported {}, dish rows not read {}",
            report.parsed, report.partial, report.failed, report.unsupported, report.unread_rows
        ));
        if report.no_food > 0 {
            out.push_str(&format!(", of shops without food {}", report.no_food));
        }
        if report.second_mails > 0 {
            out.push_str(&format!(
                ", second mails of a stored order {}",
                report.second_mails
            ));
        }
        if report.conflicts > 0 {
            out.push_str(&format!(", conflicts {}", report.conflicts));
        }
        out.push('\n');
    }
    if report.waiting_for_a_choice > 0 {
        out.push_str(&format!(
            "{} {platform} receipt(s) are of shops that wait for your choice: run `qm shops`, then import again\n",
            report.waiting_for_a_choice
        ));
    }
    out.push_str(&never_read_line(platform.as_str(), report.never_read));
    out
}

/// What `qm outline` prints: the counts, then each of the first `top` layouts with the masked
/// lines of one message, then the line patterns that more than one message of a hundred
/// has, each with its number of messages, then how many layouts are left. A masked line has no letter and no
/// digit of the mail apart from the kept words; its other characters are outside data and go
/// through [`terminal_text`].
pub fn render_outline(report: &OutlineReport, top: usize) -> String {
    let day = |at: jiff::Timestamp| at.to_zoned_datetime(jiff::tz::TimeZone::UTC).date();
    let mut out = format!(
        "messages read {}, of this platform and kind {}, without a page {}, not readable as mail {}\n{} layout(s)\n",
        report.read,
        report.matched,
        report.without_page,
        report.malformed,
        report.layouts.len()
    );
    for (number, layout) in (1..).zip(report.layouts.iter().take(top)) {
        out.push_str(&format!(
            "\nlayout {number}: {} message(s), {} to {}, {} line(s)\n",
            layout.messages,
            day(layout.first),
            day(layout.last),
            layout.example.len()
        ));
        for line in &layout.example {
            out.push_str(&format!("  {}\n", terminal_text(line)));
        }
    }
    // A pattern of one message in a hundred or fewer is the text of one order, not the design.
    let floor = report.matched.saturating_sub(report.without_page) / 100;
    let common: Vec<_> = report
        .patterns
        .iter()
        .filter(|(_, messages)| *messages > floor)
        .collect();
    out.push_str(&format!(
        "\n{} line pattern(s), {} of them in more than one message of a hundred:\n",
        report.patterns.len(),
        common.len()
    ));
    for (pattern, messages) in common {
        out.push_str(&format!("{messages:6}  {}\n", terminal_text(pattern)));
    }
    let rest: Vec<_> = report.layouts.iter().skip(top).collect();
    if !rest.is_empty() {
        let messages = rest
            .iter()
            .fold(0_u64, |sum, layout| sum.saturating_add(layout.messages));
        out.push_str(&format!(
            "\n{} more layout(s) with {messages} message(s); see them with a larger --top\n",
            rest.len()
        ));
    }
    out
}

/// A text as one piece of a line of the terminal (REAS-SEC-006).
///
/// The terminal is an output context with its own syntax: a control character moves the
/// cursor, clears the screen or starts an escape sequence, and a direction mark reorders what
/// the reader sees. A product name comes from a receipt and an error can quote a stored value,
/// so both are outside data here. Each such character is written as `\u{..}`, which the
/// terminal shows as text; nothing is removed, so the reader sees that it was there.
///
/// The encoding belongs to this sink only. `qm due --json` and the page of `qm due --html`
/// have their own, and the stored text stays as it is. A backslash is not encoded, so a name
/// that holds the six characters `\u{1b}` reads like an encoded one; nothing follows from it.
pub fn terminal_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        if acts_on_a_terminal(character) {
            out.extend(character.escape_unicode());
        } else {
            out.push(character);
        }
    }
    out
}

/// A text of several lines that the program itself wrote, such as the help of a
/// configuration error: each line is encoded as [`terminal_text`] does, and the line breaks
/// stay. Not for a text that can hold outside data, where a line break could forge a line.
pub fn terminal_lines(text: &str) -> String {
    text.split('\n')
        .map(terminal_text)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether a terminal obeys the character or hides it from the reader: a control character,
/// a mark that changes the direction of the text after it, one of the two separators that a
/// terminal can take for a line break, or a tag character, which no terminal shows and which
/// a program that reads the output still receives. The characters that join an emoji or a
/// script (the zero-width joiners, the variation selectors) are not in the set: text needs
/// them, and they move nothing.
fn acts_on_a_terminal(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{61c}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
                | '\u{e0000}'..='\u{e007f}'
        )
}

/// A report as JSON for `--json` (REAS-SEC-006).
///
/// `serde_json` writes the control characters below U+0020 as escapes, which JSON requires,
/// and every other character as itself. Standard output is often a terminal, so this
/// function also writes as `\uXXXX` each other character that a terminal obeys or hides. The
/// result is the same JSON value: a reader decodes each escape back to the character.
///
/// The pass works on the serialized text. That is correct because `serde_json` writes ASCII
/// only outside a string, and inside a string it never writes a line break as itself; the
/// only characters the pass changes are therefore inside strings. A `serde_json` raw value
/// would break that, because it is written as it is; no report holds one.
///
/// # Errors
///
/// The error of `serde_json` when the value cannot be serialized.
pub fn json_text<T: serde::Serialize>(value: &T) -> Result<String, serde_json::Error> {
    let pretty = serde_json::to_string_pretty(value)?;
    let mut out = String::with_capacity(pretty.len());
    let mut units = [0u16; 2];
    for character in pretty.chars() {
        if character != '\n' && acts_on_a_terminal(character) {
            for unit in character.encode_utf16(&mut units) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        } else {
            out.push(character);
        }
    }
    Ok(out)
}

/// The name of a product with its size, as the receipt printed them. Each output context
/// encodes it for itself: the tables through [`label`], the page through its own `escape`.
fn label_text(row_product: &crate::application::ports::ProductLabel) -> String {
    match &row_product.size_text {
        Some(size) => format!("{} ({size})", row_product.display_name),
        None => row_product.display_name.clone(),
    }
}

/// The name of a product with its size, for a table on the terminal.
fn label(row_product: &crate::application::ports::ProductLabel) -> String {
    terminal_text(&label_text(row_product))
}

fn status_text(status: Status) -> String {
    match status {
        Status::Overdue { days_overdue } => format!("overdue by {days_overdue}d"),
        Status::DueSoon { days_until_due } => format!("due in {days_until_due}d"),
        Status::Tentative => "tentative".to_owned(),
        Status::Lapsed => "lapsed".to_owned(),
        Status::NotDue => "not due".to_owned(),
        Status::BoughtOnce => "bought once".to_owned(),
    }
}

/// The report of the gap rule (`qm due --gap`) as a table for the terminal. The header has
/// the day the rule judges from, the count of orders and the order cadence in days, or
/// `unknown` when the report has none. Each row is one product: times bought, usual gap in
/// days, last purchase, days since, typical quantity and status. `nothing is due` stands in
/// place of the table when the report has no row. A label is cut to 48 characters.
pub fn render_due(report: &DueReport) -> String {
    let mut out = format!(
        "as of {}, {} orders, usual gap between orders {}\n",
        report.as_of,
        report.orders,
        report
            .order_cadence_days
            .map_or("unknown".to_owned(), |d| format!("{d} days"))
    );
    if report.rows.is_empty() {
        out.push_str("nothing is due\n");
        return out;
    }
    out.push_str(&format!(
        "{:<48} {:>6} {:>8} {:>11} {:>6} {:>5}  {}\n",
        "product", "bought", "gap", "last", "since", "qty", "status"
    ));
    for row in &report.rows {
        let r = &row.recommendation;
        out.push_str(&format!(
            "{:<48} {:>6} {:>8} {:>11} {:>6} {:>5}  {}\n",
            truncate(&label(&row.product), 48),
            r.times_bought,
            r.usual_gap_days.map_or("-".to_owned(), |g| format!("{g}d")),
            r.last_bought.to_string(),
            format!("{}d", r.days_since),
            r.typical_quantity,
            status_text(r.status)
        ));
    }
    out
}

fn habit_table(out: &mut String, rows: &[crate::application::recommend::HabitRow]) {
    if rows.is_empty() {
        out.push_str("none\n");
        return;
    }
    out.push_str(&format!(
        "{:<56} {:>8} {:>8} {:>11} {:>5}\n",
        "product", "recent", "longer", "last", "qty"
    ));
    for row in rows {
        let r = &row.recommendation;
        out.push_str(&format!(
            "{:<56} {:>8} {:>8} {:>11} {:>5}\n",
            truncate(&label(&row.product), 56),
            format!("{}/{}", r.in_recent, r.recent_orders),
            format!("{}/{}", r.in_long, r.long_orders),
            r.last_bought.to_string(),
            r.typical_quantity
        ));
    }
}

/// The report of the habit rule (`qm due`) as text for the terminal: the essentials, the
/// extras, the "remember this?" list with the seed of its shuffle, the additions with their
/// number, reason and day, and one line for each product that is left out as stocked. An
/// empty list of the first four prints `none`. A product label and the text of an addition
/// are outside data and go through [`terminal_text`].
pub fn render_habit(report: &HabitReport) -> String {
    let mut out = format!("as of {}, {} orders\n", report.as_of, report.orders);
    out.push_str("\nESSENTIALS: in at least a quarter of your latest orders\n");
    habit_table(&mut out, &report.essentials);
    out.push_str("\nEXTRAS: the next most often in your latest orders\n");
    habit_table(&mut out, &report.extras);
    out.push_str(&format!(
        "\nREMEMBER THIS? bought before, not in your latest orders (--seed {})\n",
        report.seed
    ));
    if report.remember.is_empty() {
        out.push_str("none\n");
    } else {
        out.push_str(&format!(
            "{:<56} {:>8} {:>11}\n",
            "product", "orders", "last"
        ));
    }
    for row in &report.remember {
        out.push_str(&format!(
            "{:<56} {:>8} {:>11}\n",
            truncate(&label(&row.product), 56),
            row.reminder.orders_with_product,
            row.reminder.last_bought.to_string()
        ));
    }
    out.push_str("\nYOUR ADDITIONS: qm add ITEM, qm drop NUMBER\n");
    if report.additions.is_empty() {
        out.push_str("none\n");
    }
    for addition in &report.additions {
        out.push_str(&format!(
            "{:>4}  {:<50} {:<24} {:>11}\n",
            addition.id,
            truncate(&terminal_text(addition.item.as_str()), 50),
            addition.reason.phrase(),
            addition.added_on.to_string()
        ));
    }
    if !report.stocked.is_empty() {
        out.push('\n');
    }
    for row in &report.stocked {
        let r = &row.recommendation;
        if let Some(until) = r.stocked_until {
            out.push_str(&format!(
                "stocked, left out: {} bought {}, expected to last until {}\n",
                truncate(&label(&row.product), 56),
                r.last_bought,
                until
            ));
        }
    }
    out
}

/// The line that `qm add` prints: the number of the addition, the item, the reason, and
/// the product of the history that the text names when it names exactly one.
pub fn render_added(added: &Added) -> String {
    let product = match &added.product {
        Some(product) => format!("; in your history as {}", label(product)),
        None => String::new(),
    };
    format!(
        "added {}: {} ({}){product}\n",
        added.id,
        terminal_text(added.item.as_str()),
        added.reason.phrase()
    )
}

/// What the user answered about one shop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShopAnswer {
    /// The shop sells food.
    Food,
    /// The shop sells no food.
    NoFood,
    /// No answer now; the shop waits.
    Skip,
    /// Stop asking.
    Quit,
}

/// Asks whether a shop sells food, until the answer is `y`, `n`, `s` or `q`. `Quit` when the
/// input ends first. The name of a shop is text of a receipt and goes through
/// [`terminal_text`].
///
/// # Errors
///
/// The error of the input or of the output when a read, a write or a flush fails.
pub fn ask_shop(
    shop: &str,
    mut input: impl std::io::BufRead,
    mut output: impl std::io::Write,
) -> std::io::Result<ShopAnswer> {
    loop {
        write!(
            output,
            "{}: does it sell food? [y]es, [n]o, [s]kip, [q]uit> ",
            terminal_text(shop)
        )?;
        output.flush()?;
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            return Ok(ShopAnswer::Quit);
        }
        match line.trim().to_lowercase().as_str() {
            "y" | "yes" => return Ok(ShopAnswer::Food),
            "n" | "no" => return Ok(ShopAnswer::NoFood),
            "s" | "skip" | "" => return Ok(ShopAnswer::Skip),
            "q" | "quit" => return Ok(ShopAnswer::Quit),
            _ => {}
        }
    }
}

/// The options of a dish as one text: `usually Large, Pepperoni; sometimes Sausage`. Empty
/// when the dish has no option on a fifth of its orders or more. An option is text of a
/// receipt and is not encoded here: the caller encodes the text for its sink.
pub fn usual_options(dish: &Eaten) -> String {
    let names = |options: &[OptionCount]| {
        options
            .iter()
            .map(|option| option.text.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut parts = Vec::new();
    if !dish.usually.is_empty() {
        parts.push(format!("usually {}", names(&dish.usually)));
    }
    if !dish.sometimes.is_empty() {
        parts.push(format!("sometimes {}", names(&dish.sometimes)));
    }
    parts.join("; ")
}

/// What `qm eaten` prints: one line for each dish with its orders, its restaurants, the
/// median price of one and the day of the last order, and below it the options that it
/// usually has. A name and an option are text of a receipt and go through [`terminal_text`].
pub fn render_eaten(report: &EatenReport, book: &RecipeBook) -> String {
    let mut out = format!(
        "{} dishes in your restaurant orders, {} of them on five orders or more\n",
        report.all_dishes, report.on_five_orders_or_more
    );
    if report.dishes.is_empty() {
        out.push_str("no dish to list\n");
        return out;
    }
    out.push_str(&format!(
        "{:<44} {:>6} {:>6} {:>9}  {:<10}\n",
        "dish", "orders", "places", "price", "last"
    ));
    for dish in &report.dishes {
        let name: String = terminal_text(&dish.name).chars().take(44).collect();
        let price = dish
            .price_of_one
            .map_or_else(String::new, |price| format!("${}", price.as_decimal()));
        out.push_str(&format!(
            "{name:<44} {:>6} {:>6} {price:>9}  {}\n",
            dish.orders, dish.places, dish.last
        ));
        let usual = usual_options(dish);
        if !usual.is_empty() {
            out.push_str(&format!("    {}\n", terminal_text(&usual)));
        }
        if let Some(recipe) = book.for_dish(&dish.name) {
            out.push_str(&format!("    recipe: {}\n", terminal_text(&recipe.name)));
        }
    }
    if report.drinks_left_out > 0 {
        out.push_str(&format!(
            "{} drinks are left out; --drinks lists them\n",
            report.drinks_left_out
        ));
    }
    out
}

/// What `qm swap` prints: each swap with the recipes that it touches and the ingredient that
/// it means in each. A swap that touches no recipe says so: it waits for a recipe that has
/// the ingredient.
pub fn render_swaps(swaps: &[Swap], book: &RecipeBook) -> String {
    if swaps.is_empty() {
        return "no home swaps; add one with: qm swap add rice \"brown rice\"\n".to_owned();
    }
    let mut out = format!("{} home swap(s)\n", swaps.len());
    for swap in swaps {
        out.push_str(&format!(
            "{} -> {}{}\n",
            terminal_text(swap.says()),
            terminal_text(swap.at_home()),
            if swap.dietary() { " [dietary]" } else { "" }
        ));
        let touched = touches(swap, book);
        if touched.is_empty() {
            out.push_str("    touches no recipe yet\n");
            continue;
        }
        out.push_str(&format!("    touches {} recipe(s):\n", touched.len()));
        for (recipe, items) in touched {
            out.push_str(&format!(
                "      {} ({})\n",
                terminal_text(&recipe.name),
                terminal_text(&items.join(", "))
            ));
        }
    }
    out
}

/// What `qm basket` prints: for each dish the things to buy, each with the product that the
/// household bought last or the word `new`, then the things that a dish above lists, then
/// the pantry in one line, then what the things cost at the prices last paid and what the
/// dish costs ordered. The two prices are not of the same amount of food, and the text says
/// what each is of; the program does not say which is less. No amount of an ingredient is
/// printed; the recipe has the amounts.
pub fn render_basket(baskets: &[DishBasket]) -> String {
    let mut out = String::new();
    for basket in baskets {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!("{}\n", terminal_text(&basket.dish)));
        for line in &basket.to_buy {
            let mut text = format!("  {:<24} ", terminal_text(&line.want));
            match &line.bought {
                Some(bought) => text.push_str(&format!(
                    "you buy: {} (last {}, {})",
                    terminal_text(&bought.shown),
                    bought.last,
                    bought.price
                )),
                None => text.push_str("new to your orders"),
            }
            if line.optional {
                text.push_str(" [optional]");
            }
            out.push_str(&text);
            out.push('\n');
            if let Some(says) = &line.recipe_says {
                out.push_str(&format!(
                    "      your swap; the recipe says {}\n",
                    terminal_text(says)
                ));
            }
            if !line.also_for.is_empty() {
                out.push_str(&format!(
                    "      also for: {}\n",
                    terminal_text(&line.also_for.join(", "))
                ));
            }
        }
        if !basket.listed_above.is_empty() {
            out.push_str(&format!(
                "  listed above: {}\n",
                terminal_text(&basket.listed_above.join(", "))
            ));
        }
        if !basket.pantry.is_empty() {
            out.push_str(&format!(
                "  from the pantry, if you have none: {}\n",
                terminal_text(&basket.pantry.join(", "))
            ));
        }
        let cost = basket.at_home;
        if cost.priced == 0 {
            out.push_str("  at home, your version: no thing has a price yet\n");
        } else {
            out.push_str(&format!(
                "  at home, your version: {} for {} of the {} things, each at the price \
                 that you last paid for a pack; the recipe: {}\n",
                cost.sum,
                cost.priced,
                cost.things,
                terminal_text(&basket.makes)
            ));
        }
        if let Some(ordered) = &basket.ordered {
            out.push_str(&format!(
                "  ordered: about {} for one {}, on {} order(s)\n",
                ordered.price_of_one,
                terminal_text(&ordered.dish),
                ordered.orders
            ));
        }
    }
    out.push_str("\nqm recipe NAME has the amounts; qm due has your usual order\n");
    out
}

/// What `qm recipe` prints without a name: each recipe with what it makes, its source and
/// the dishes that it is for.
pub fn render_recipes(book: &RecipeBook) -> String {
    if book.recipes().is_empty() {
        return "no recipe is kept\nqm comes with no recipe: keep one for a meal in the window, on the screen Recipes\n".to_owned();
    }
    let mut out = format!("{} recipes\n", book.recipes().len());
    for recipe in book.recipes() {
        out.push_str(&format!(
            "{} ({}; {})\n",
            terminal_text(&recipe.name),
            terminal_text(&recipe.makes),
            terminal_text(&recipe.source)
        ));
        if !recipe.dishes.is_empty() {
            out.push_str(&format!(
                "    for: {}\n",
                terminal_text(&recipe.dishes.join(", "))
            ));
        }
    }
    out.push_str("qm recipe NAME shows one\n");
    out
}

/// What `qm recipe NAME` prints: the recipe with its ingredients by part, the recipes that
/// it needs, its note, and its page. A recipe is read from a page of the web, so each text
/// of it goes through [`terminal_text`].
pub fn render_recipe(recipe: &Recipe, swaps: &[Swap]) -> String {
    let mut out = format!(
        "{}\nmakes {}\n",
        terminal_text(&recipe.name),
        terminal_text(&recipe.makes)
    );
    let mut part: Option<&str> = None;
    for ingredient in &recipe.ingredients {
        if ingredient.part.as_deref() != part {
            part = ingredient.part.as_deref();
            if let Some(part) = part {
                out.push_str(&format!("\n{}\n", terminal_text(part)));
            }
        }
        let mut line = format!(
            "  {:<24} {}",
            terminal_text(&ingredient.item),
            terminal_text(&ingredient.amount)
        );
        if let Some(detail) = &ingredient.detail {
            line.push_str(&format!(" ({})", terminal_text(detail)));
        }
        if ingredient.optional {
            line.push_str(" [optional]");
        }
        out.push_str(line.trim_end());
        out.push('\n');
        // The recipe stays as its page prints it; the swap of the user is a line below.
        if let Some(swap) = swap_for(swaps, ingredient) {
            out.push_str(&format!(
                "      at home you use {}{}\n",
                terminal_text(swap.at_home()),
                if swap.dietary() { " (dietary)" } else { "" }
            ));
        }
    }
    if !recipe.uses.is_empty() {
        out.push_str(&format!(
            "\nneeds first: {}\n",
            terminal_text(&recipe.uses.join(", "))
        ));
    }
    if let Some(note) = &recipe.note {
        out.push_str(&format!("\nnote: {}\n", terminal_text(note)));
    }
    out.push_str(&format!(
        "\nfrom: {}, \"{}\"\n{}\nread on {}\n",
        terminal_text(&recipe.source),
        terminal_text(&recipe.title),
        terminal_text(&recipe.url),
        recipe.read_on
    ));
    out
}

/// The line of `qm shops --food NAME` and `qm shops --not-food NAME` for one name: what was
/// stored, and for a name that the store did not know, that nothing of a shop was removed.
/// A name with another spelling than the one of the receipts is another shop to the store.
pub fn render_shop_changed(shop: &MealName, food: bool, changed: ShopChanged) -> String {
    let name = terminal_text(shop.as_str());
    match (food, changed.was_known) {
        (true, true) => format!("{name}: sells food\n"),
        (true, false) => format!(
            "{name}: sells food. The store has seen no shop with this name: check the spelling against `qm shops --list`\n"
        ),
        (false, true) => format!(
            "{name}: sells no food; its name and {} order(s) are removed\n",
            changed.orders_removed
        ),
        (false, false) => format!(
            "{name}: the store has seen no shop with this name, so nothing was removed. Check the spelling against `qm shops --list`\n"
        ),
    }
}

/// What `qm shops --list` prints, and what `qm shops` prints when it cannot ask: the shops
/// that sell food, the shops that wait, and how many shops sell no food.
pub fn render_shops(known: &KnownShops) -> String {
    let mut out = String::new();
    out.push_str(&format!("shops that sell food: {}\n", known.food.len()));
    for shop in &known.food {
        out.push_str(&format!("  {}\n", terminal_text(shop.as_str())));
    }
    out.push_str(&format!(
        "shops that wait for your choice: {}\n",
        known.waiting.len()
    ));
    for shop in &known.waiting {
        out.push_str(&format!("  {}\n", terminal_text(shop.as_str())));
    }
    out.push_str(&format!(
        "shops that sell no food: {} (their names are not kept)\n",
        known.no_food
    ));
    out
}

/// Asks why an item is added, until an answer names a reason: its number or its text. `None`
/// when the input ends first.
///
/// # Errors
///
/// The error of the input or of the output when a read, a write or a flush fails.
pub fn ask_reason(
    item: &str,
    mut input: impl std::io::BufRead,
    mut output: impl std::io::Write,
) -> std::io::Result<Option<AddReason>> {
    writeln!(output, "Why are you adding {}?", terminal_text(item))?;
    for (number, reason) in (1_usize..).zip(AddReason::ALL) {
        writeln!(output, "  {number}  {}", reason.phrase())?;
    }
    loop {
        write!(output, "1-{}> ", AddReason::ALL.len())?;
        output.flush()?;
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let answer = line.trim().to_lowercase();
        let by_number = answer
            .parse::<usize>()
            .ok()
            .and_then(|n| AddReason::ALL.get(n.checked_sub(1)?));
        let by_text = AddReason::ALL
            .iter()
            .find(|r| r.as_str() == answer || r.phrase() == answer);
        if let Some(reason) = by_number.or(by_text) {
            return Ok(Some(*reason));
        }
    }
}

/// The report of the simple rule (`qm due --simple`) as a table for the terminal: the count
/// of orders, then one row for each product that is in at least half of them and not in the
/// last one, with the orders that hold it and the typical quantity. `none` stands in place
/// of the table when the report has no row. A label is cut to 48 characters.
pub fn render_simple(report: &SimpleReport) -> String {
    let mut out = format!(
        "{} orders; items in at least half of them and missing from the last:\n",
        report.orders
    );
    if report.rows.is_empty() {
        out.push_str("none\n");
        return out;
    }
    out.push_str(&format!("{:<48} {:>8} {:>5}\n", "product", "orders", "qty"));
    for row in &report.rows {
        let r = &row.recommendation;
        out.push_str(&format!(
            "{:<48} {:>8} {:>5}\n",
            truncate(&label(&row.product), 48),
            format!("{}/{}", r.orders_with_product, r.orders_total),
            r.typical_quantity
        ));
    }
    out
}

/// A share as a number with two decimals, `0.43`; `-` when the whole is 0.
fn share(part: usize, whole: usize) -> String {
    let hundredths = part
        .checked_mul(100)
        .and_then(|n| n.checked_add(whole / 2))
        .and_then(|n| n.checked_div(whole));
    match hundredths {
        Some(n) => format!("{}.{:02}", n / 100, n % 100),
        None => "-".to_owned(),
    }
}

/// The report of `qm bakeoff` as a table for the terminal: what was tested, what the two
/// numbers mean, then one row for each rule. For each length of list and for the essentials
/// of the rule: `right`, the share of the listed products that the order held, and `caught`,
/// the share of the order that the list held. For the essentials also how many products the
/// rule listed for one order, as a mean with one decimal.
pub fn render_bakeoff(report: &Bakeoff) -> String {
    let mut out = format!(
        "Bake-off on the latest {} of {} orders. Each rule sees only the orders before the one it is tested on.\n\
         right: the share of the listed products that the order held. caught: the share of the order that the list held.\n\
         essentials: the products that the rule gives a chance of one in four or more; listed is their number for one order.\n\n",
        report.orders_tested, report.orders
    );
    if report.orders_tested == 0 {
        out.push_str("No order has an order before it: nothing to test.\n");
        return out;
    }
    out.push_str(&format!("{:<34}", "rule"));
    for length in LIST_LENGTHS {
        out.push_str(&format!(" {:<13}", format!("top {length}")));
    }
    out.push_str(" essentials\n");
    out.push_str(&format!("{:<34}", ""));
    for _ in LIST_LENGTHS {
        out.push_str(&format!(" {:<13}", "right caught"));
    }
    out.push_str(" listed right caught\n");
    for score in &report.scores {
        let name = match score.rule {
            Rule::Habit => "habit (qm due today)",
            Rule::Traditional => "recency and frequency",
            Rule::Bayes => "chance in closed form (Bayes)",
            Rule::Sampled => "chance from samples (MCMC)",
        };
        out.push_str(&format!("{name:<34}"));
        for tally in &score.at_lengths {
            out.push_str(&format!(
                " {:<5} {:<7}",
                share(tally.right, tally.listed),
                share(tally.right, report.held)
            ));
        }
        let tenths = score
            .essentials
            .listed
            .checked_mul(10)
            .and_then(|n| n.checked_div(report.orders_tested))
            .unwrap_or(0);
        out.push_str(&format!(
            " {:<6} {:<5} {}\n",
            format!("{}.{}", tenths / 10, tenths % 10),
            share(score.essentials.right, score.essentials.listed),
            share(score.essentials.right, report.held)
        ));
    }
    out
}

fn truncate(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        text.to_owned()
    } else {
        let cut: String = text.chars().take(width.saturating_sub(1)).collect();
        format!("{cut}\u{2026}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_setting_lets_a_library_print_mail_or_tokens() {
        use tracing::Level;
        // The HTML parser: its module targets too, at debug and trace.
        for target in [
            "html5ever",
            "html5ever::tokenizer",
            "html5ever::tree_builder",
        ] {
            assert!(log_line_is_safe(target, &Level::WARN), "{target}");
            assert!(log_line_is_safe(target, &Level::ERROR), "{target}");
            assert!(!log_line_is_safe(target, &Level::INFO), "{target}");
            assert!(!log_line_is_safe(target, &Level::DEBUG), "{target}");
            assert!(!log_line_is_safe(target, &Level::TRACE), "{target}");
        }
        // The HTTP client and its protocol crate: trace is the hex dump of every byte.
        for target in ["ureq", "ureq::run", "ureq_proto", "ureq_proto::util"] {
            assert!(log_line_is_safe(target, &Level::DEBUG), "{target}");
            assert!(!log_line_is_safe(target, &Level::TRACE), "{target}");
        }
        for target in [
            "qrtrmastr",
            "sqlx::query",
            "qrtrmastr::adapters::mail::takeout",
        ] {
            assert!(log_line_is_safe(target, &Level::TRACE), "{target}");
        }
    }

    #[test]
    fn the_commands_parse() {
        let cli = Cli::try_parse_from(["qm", "migrate"]).expect("valid arguments");
        assert!(matches!(cli.command, Command::Migrate));
        for flag in ["--takeout", "--mbox"] {
            let cli = Cli::try_parse_from(["qm", "import", flag, "/tmp/export"]).expect("valid");
            assert!(
                matches!(cli.command, Command::Import { takeout, show_unread_rows: false } if takeout == *"/tmp/export")
            );
        }
        // The option that shows the rows that the parser could not read, for both sources.
        let cli = Cli::try_parse_from(["qm", "import", "--takeout", "/x", "--show-unread-rows"])
            .expect("valid");
        assert!(matches!(
            cli.command,
            Command::Import {
                show_unread_rows: true,
                ..
            }
        ));
        let cli = Cli::try_parse_from(["qm", "fetch", "--show-unread-rows"]).expect("valid");
        assert!(matches!(
            cli.command,
            Command::Fetch {
                show_unread_rows: true,
                ..
            }
        ));
        // The two commands of the PostgreSQL store went with it.
        assert!(Cli::try_parse_from(["qm", "erase-stored-mail"]).is_err());
        assert!(Cli::try_parse_from(["qm", "copy-from-postgres"]).is_err());
        // The command of before 2026-11-24 that wrote a stored mail to a file is gone.
        assert!(Cli::try_parse_from(["qm", "fixture", "add", "abc@mail.example"]).is_err());
        let cli = Cli::try_parse_from(["qm", "gmail", "login"]).expect("valid");
        assert!(matches!(
            cli.command,
            Command::Gmail {
                action: GmailAction::Login
            }
        ));
        let cli = Cli::try_parse_from(["qm", "fetch"]).expect("valid");
        assert!(matches!(
            cli.command,
            Command::Fetch {
                since: None,
                max: 500,
                show_unread_rows: false
            }
        ));
        let cli = Cli::try_parse_from(["qm", "fetch", "--since", "2026-11-01", "--max", "20"])
            .expect("valid");
        assert!(matches!(
            cli.command,
            Command::Fetch {
                since: Some(_),
                max: 20,
                show_unread_rows: false
            }
        ));
        let cli = Cli::try_parse_from(["qm", "due", "--as-of", "2026-03-03", "--simple", "--json"])
            .expect("valid");
        assert!(matches!(
            cli.command,
            Command::Due {
                simple: true,
                json: true,
                as_of: Some(_),
                ..
            }
        ));
    }

    #[test]
    fn an_unknown_command_and_a_bad_date_are_errors() {
        assert!(Cli::try_parse_from(["qm", "launch"]).is_err());
        assert!(Cli::try_parse_from(["qm", "due", "--as-of", "yesterday"]).is_err());
        assert!(Cli::try_parse_from(["qm", "import"]).is_err());
    }

    #[test]
    fn a_text_for_the_terminal_keeps_its_letters_and_shows_its_controls_as_text() {
        // Letters of any script, signs and spaces stay as they are.
        for plain in [
            "Whole Milk (1/2 gallon)",
            "Cr\u{e8}me Fra\u{ee}che, 8oz",
            "\u{8c46}\u{8150} tofu \u{1f34b} 50% off & more",
            "",
        ] {
            assert_eq!(terminal_text(plain), plain);
        }
        // Each character that a terminal obeys is written as text, and nothing is removed.
        assert_eq!(terminal_text("a\u{1b}[2Jb"), "a\\u{1b}[2Jb");
        assert_eq!(terminal_text("a\nb\rc\td"), "a\\u{a}b\\u{d}c\\u{9}d");
        assert_eq!(terminal_text("\u{7}\u{8}\u{7f}"), "\\u{7}\\u{8}\\u{7f}");
        // The one-character form of the escape sequence starter, in the second control block.
        assert_eq!(terminal_text("x\u{9b}31m"), "x\\u{9b}31m");
        // Direction marks and the two separators are not control characters for `char`.
        assert_eq!(terminal_text("a\u{202e}b"), "a\\u{202e}b");
        assert_eq!(
            terminal_text("\u{2066}\u{2069}\u{200f}"),
            "\\u{2066}\\u{2069}\\u{200f}"
        );
        assert_eq!(
            terminal_text("a\u{2028}b\u{2029}c"),
            "a\\u{2028}b\\u{2029}c"
        );
        // The characters on each side of the two ranges stay.
        assert_eq!(terminal_text("\u{2029}\u{202a}"), "\\u{2029}\\u{202a}");
        assert_eq!(
            terminal_text("\u{202f}\u{2065}\u{206a}"),
            "\u{202f}\u{2065}\u{206a}"
        );
        assert_eq!(terminal_text("\u{a0}\u{1f}\u{20}"), "\u{a0}\\u{1f} ");
        // A tag character: no terminal shows it, and a program that reads the output gets it.
        assert_eq!(
            terminal_text("a\u{e0041}\u{e007f}b"),
            "a\\u{e0041}\\u{e007f}b"
        );
        assert_eq!(terminal_text("\u{dffff}\u{e0080}"), "\u{dffff}\u{e0080}");
        // What joins an emoji stays: a family of two, and a sign with its variation selector.
        let joined = "\u{1f468}\u{200d}\u{1f467} \u{2764}\u{fe0f}";
        assert_eq!(terminal_text(joined), joined);
    }

    #[test]
    fn a_text_of_several_lines_keeps_its_line_breaks_and_nothing_else() {
        assert_eq!(terminal_lines("one\ntwo\n\nfour"), "one\ntwo\n\nfour");
        assert_eq!(
            terminal_lines("a\u{1b}[2J\nb\rc\n\u{202e}d"),
            "a\\u{1b}[2J\nb\\u{d}c\n\\u{202e}d"
        );
        assert_eq!(terminal_lines(""), "");
    }

    #[test]
    fn the_import_report_names_only_the_receipts_that_were_never_read() {
        // Receipts that had an attempt and whose mail was not in the run: no line. To
        // import their mail again changes nothing while the parser is the same.
        let read_before = ParseReport {
            not_in_this_run: 287,
            never_read: 0,
            ..ParseReport::default()
        };
        let quiet = render_import(&ImportReport::default(), &read_before);
        assert_eq!(quiet.lines().count(), 1, "{quiet}");
        assert!(
            !quiet.contains("never read") && !quiet.contains("287"),
            "{quiet}"
        );
        // The control: receipts that no parser has read get the line, with their number.
        let waiting = ParseReport {
            not_in_this_run: 290,
            never_read: 3,
            ..ParseReport::default()
        };
        let some = render_import(&ImportReport::default(), &waiting);
        assert!(
            some.ends_with(
                "3 freshdirect receipt(s) were never read: their mail was not in this run. \
                 Run `qm import` over the export that holds them, or `qm fetch --since` with an earlier day.\n"
            ),
            "{some}"
        );
        assert!(!some.contains("290"), "{some}");
    }

    #[test]
    fn a_run_that_read_no_receipt_prints_no_line_of_receipt_counts() {
        // A count over the mail of before, such as the messages that are no receipt, is
        // not in the report.
        let idle = ParseReport {
            pending: 1125,
            left_for_later: 1125,
            ..ParseReport::default()
        };
        let report = render_import(&ImportReport::default(), &idle);
        assert_eq!(
            report,
            "messages read 0, new 0, already known 0, from other senders 0\n"
        );
        assert_eq!(idle.attempts(), 0);
        // The control: one receipt read, and the line is there.
        let one = ParseReport { parsed: 1, ..idle };
        assert!(render_import(&ImportReport::default(), &one).ends_with(
            "freshdirect receipts parsed 1, partial 0, failed 0, unsupported 0, anomalies 0\n"
        ));
    }

    #[test]
    fn the_lines_of_a_restaurant_platform_follow_the_same_rules() {
        use crate::application::meals::MealReport;
        let idle = MealReport {
            pending: 13,
            not_in_this_run: 13,
            never_read: 0,
            ..MealReport::default()
        };
        assert_eq!(render_meals(Platform::Seamless, &idle), "");
        let read = MealReport {
            parsed: 4,
            failed: 1,
            never_read: 1,
            not_in_this_run: 13,
            ..MealReport::default()
        };
        assert_eq!(
            render_meals(Platform::Seamless, &read),
            "seamless receipts parsed 4, partial 0, failed 1, unsupported 0, dish rows not read 0\n\
             1 seamless receipt(s) were never read: their mail was not in this run. \
             Run `qm import` over the export that holds them, or `qm fetch --since` with an earlier day.\n"
        );
        assert_eq!(read.attempts(), 5);
        let conflict = MealReport {
            conflicts: 2,
            ..MealReport::default()
        };
        assert!(render_meals(Platform::Grubhub, &conflict).ends_with(", conflicts 2\n"));
    }

    #[test]
    fn the_question_about_a_shop_takes_four_answers_and_asks_again_for_another() {
        let ask = |typed: &str| {
            let mut shown = Vec::new();
            let answer = ask_shop("Example\u{1b}[2J Bakery", typed.as_bytes(), &mut shown).unwrap();
            (answer, String::from_utf8(shown).unwrap())
        };
        assert_eq!(ask("y\n").0, ShopAnswer::Food);
        assert_eq!(ask("No\n").0, ShopAnswer::NoFood);
        assert_eq!(ask("\n").0, ShopAnswer::Skip);
        assert_eq!(ask("q\n").0, ShopAnswer::Quit);
        // The input ends: no more answers.
        assert_eq!(ask("").0, ShopAnswer::Quit);
        // Another text: the question comes again, and the next answer counts.
        let (answer, shown) = ask("maybe\nyes\n");
        assert_eq!(answer, ShopAnswer::Food);
        assert_eq!(shown.matches("does it sell food?").count(), 2);
        // The name of a shop is text of a receipt: a control character is shown as text.
        assert!(
            shown.starts_with("Example\\u{1b}[2J Bakery: does it sell food?"),
            "{shown}"
        );
    }

    fn pizza() -> Eaten {
        use crate::domain::eaten::OptionKind;
        use crate::domain::money::Money;
        let option = |text: &str, kind, orders| OptionCount {
            text: text.to_owned(),
            kind,
            orders,
        };
        Eaten {
            name: "Margherita\u{1b}[2J Pizza".to_owned(),
            orders: 53,
            times: rust_decimal::Decimal::from(55),
            places: 4,
            last: jiff::civil::date(2026, 10, 3),
            price_of_one: Some(Money::parse("30.97").unwrap()),
            usually: vec![
                option("Pepperoni", OptionKind::Choice, 50),
                option("Large", OptionKind::Size, 38),
            ],
            sometimes: vec![option("Sausage", OptionKind::Choice, 14)],
            drink: false,
        }
    }

    fn book_with_a_pizza() -> RecipeBook {
        use crate::domain::recipe::Ingredient;
        let ingredient = |part: Option<&str>, item: &str, amount: &str, optional| Ingredient {
            part: part.map(str::to_owned),
            item: item.to_owned(),
            amount: amount.to_owned(),
            detail: (item == "bread flour").then(|| "or 00 flour".to_owned()),
            optional,
        };
        let recipe = |name: &str, dish: &str, uses: &[&str], ingredients| Recipe {
            name: name.to_owned(),
            dishes: vec![dish.to_owned()],
            makes: "two pizzas".to_owned(),
            source: "Example Kitchen".to_owned(),
            title: "A Pizza".to_owned(),
            url: "https://recipes.example/pizza".to_owned(),
            read_on: jiff::civil::date(2026, 11, 29),
            note: (name == "Pizza").then(|| "Ordered with pepperoni.".to_owned()),
            uses: uses.iter().map(|u| (*u).to_owned()).collect(),
            ingredients,
        };
        RecipeBook::new(vec![
            recipe(
                "Miso soup",
                "Miso Soup",
                &[],
                vec![ingredient(None, "miso", "1 tbsp", false)],
            ),
            recipe(
                "Pizza",
                "Pepperoni Pie",
                &["Miso soup"],
                vec![
                    ingredient(Some("Dough"), "bread flour", "3/4 cup", false),
                    ingredient(Some("Top"), "pepperoni", "16 slices", false),
                    ingredient(Some("Top"), "anchovy", "4", true),
                ],
            ),
        ])
        .unwrap()
    }

    #[test]
    fn the_list_of_no_recipe_says_where_a_recipe_is_kept() {
        let text = render_recipes(&RecipeBook::default());
        assert!(text.starts_with("no recipe is kept\n"), "{text}");
        assert!(text.contains("the screen Recipes"), "{text}");
    }

    #[test]
    fn a_recipe_is_printed_with_its_parts_its_page_and_what_it_needs() {
        let book = book_with_a_pizza();
        assert_eq!(
            render_recipe(book.named("pizza").unwrap(), &[]),
            "Pizza\nmakes two pizzas\n\nDough\n  bread flour              3/4 cup (or 00 flour)\n\n\
             Top\n  pepperoni                16 slices\n  anchovy                  4 [optional]\n\n\
             needs first: Miso soup\n\nnote: Ordered with pepperoni.\n\n\
             from: Example Kitchen, \"A Pizza\"\nhttps://recipes.example/pizza\nread on 2026-11-29\n"
        );
        assert_eq!(
            render_recipes(&book),
            "2 recipes\nMiso soup (two pizzas; Example Kitchen)\n    for: Miso Soup\n\
             Pizza (two pizzas; Example Kitchen)\n    for: Pepperoni Pie\nqm recipe NAME shows one\n"
        );
    }

    #[test]
    fn a_basket_prints_the_product_or_new_and_the_pantry_in_one_line_and_no_amount() {
        use crate::domain::basket::{Bought, HomeCost, Line, Ordered};
        use crate::domain::money::Money;
        let line = |want: &str, bought: Option<Bought>| Line {
            want: want.to_owned(),
            recipe_says: None,
            optional: false,
            bought,
            also_for: Vec::new(),
        };
        let baskets = [
            DishBasket {
                dish: "Tuna\u{1b}[2J roll".to_owned(),
                to_buy: vec![
                    Line {
                        also_for: vec!["Salmon roll".to_owned()],
                        ..line(
                            "nori",
                            Some(Bought {
                                name: "Example Nori".to_owned(),
                                shown: "Example\u{7} Nori - (5ct)".to_owned(),
                                last: jiff::civil::date(2026, 2, 25),
                                orders: 3,
                                price: Money::from_cents(399),
                            }),
                        )
                    },
                    Line {
                        recipe_says: Some("cooked rice".to_owned()),
                        ..line("brown rice", None)
                    },
                    Line {
                        optional: true,
                        ..line("cucumber", None)
                    },
                ],
                listed_above: Vec::new(),
                pantry: vec!["rice vinegar".to_owned(), "sugar".to_owned()],
                makes: "6 thin\u{7} rolls".to_owned(),
                at_home: HomeCost {
                    things: 3,
                    priced: 1,
                    sum: Money::from_cents(399),
                },
                ordered: Some(Ordered {
                    dish: "Tuna\u{7} Roll".to_owned(),
                    price_of_one: Money::from_cents(650),
                    orders: 12,
                }),
            },
            DishBasket {
                dish: "Salmon roll".to_owned(),
                to_buy: vec![line("salmon", None)],
                listed_above: vec!["nori".to_owned()],
                pantry: Vec::new(),
                makes: "2 rolls".to_owned(),
                at_home: HomeCost {
                    things: 2,
                    priced: 0,
                    sum: Money::ZERO,
                },
                ordered: None,
            },
        ];
        assert_eq!(
            render_basket(&baskets),
            "Tuna\\u{1b}[2J roll\n\
             \x20 nori                     you buy: Example\\u{7} Nori - (5ct) (last 2026-02-25, $3.99)\n\
             \x20     also for: Salmon roll\n\
             \x20 brown rice               new to your orders\n\
             \x20     your swap; the recipe says cooked rice\n\
             \x20 cucumber                 new to your orders [optional]\n\
             \x20 from the pantry, if you have none: rice vinegar, sugar\n\
             \x20 at home, your version: $3.99 for 1 of the 3 things, each at the price \
             that you last paid for a pack; the recipe: 6 thin\\u{7} rolls\n\
             \x20 ordered: about $6.50 for one Tuna\\u{7} Roll, on 12 order(s)\n\
             \n\
             Salmon roll\n\
             \x20 salmon                   new to your orders\n\
             \x20 listed above: nori\n\
             \x20 at home, your version: no thing has a price yet\n\
             \n\
             qm recipe NAME has the amounts; qm due has your usual order\n"
        );
    }

    #[test]
    fn a_swap_is_a_line_below_its_ingredient_and_the_list_says_what_each_swap_touches() {
        let book = book_with_a_pizza();
        let swaps = [
            Swap::new("flour", "whole wheat flour", false).unwrap(),
            Swap::new("anchovy", "capers", true).unwrap(),
            Swap::new("coconut oil", "canola oil", true).unwrap(),
        ];
        let text = render_recipe(book.named("pizza").unwrap(), &swaps);
        // The line of the recipe is as the page prints it, and the swap is below it.
        assert!(text.contains(
            "  bread flour              3/4 cup (or 00 flour)\n      at home you use whole wheat flour\n"
        ));
        assert!(text.contains(
            "  anchovy                  4 [optional]\n      at home you use capers (dietary)\n"
        ));
        // The control: an ingredient that no swap means has no such line.
        assert!(text.contains("  pepperoni                16 slices\n  anchovy"));
        assert_eq!(
            render_swaps(&swaps, &book),
            "3 home swap(s)\nflour -> whole wheat flour\n    touches 1 recipe(s):\n      Pizza (bread flour)\n\
             anchovy -> capers [dietary]\n    touches 1 recipe(s):\n      Pizza (anchovy)\n\
             coconut oil -> canola oil [dietary]\n    touches no recipe yet\n"
        );
        assert!(render_swaps(&[], &book).starts_with("no home swaps"));
    }

    #[test]
    fn the_table_of_the_dishes_gives_each_dish_with_its_usual_options() {
        let plain = Eaten {
            name: "Miso Soup".to_owned(),
            usually: Vec::new(),
            sometimes: Vec::new(),
            price_of_one: None,
            ..pizza()
        };
        let report = EatenReport {
            dishes: vec![pizza(), plain],
            all_dishes: 776,
            drinks_left_out: 12,
            on_five_orders_or_more: 82,
        };
        let book = book_with_a_pizza();
        let text = render_eaten(&report, &book);
        assert_eq!(
            usual_options(&pizza()),
            "usually Pepperoni, Large; sometimes Sausage"
        );
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines[0],
            "776 dishes in your restaurant orders, 82 of them on five orders or more"
        );
        // The name of a dish is text of a receipt: a control character is shown as text.
        assert!(lines[2].starts_with("Margherita\\u{1b}[2J Pizza"), "{text}");
        assert!(
            lines[2].ends_with("    53      4    $30.97  2026-10-03"),
            "{text}"
        );
        assert_eq!(lines[3], "    usually Pepperoni, Large; sometimes Sausage");
        // A dish without options has no second line, one without a price has none, and one
        // with a recipe names it.
        assert!(lines[4].starts_with("Miso Soup"), "{text}");
        assert_eq!(lines[5], "    recipe: Miso soup");
        assert_eq!(lines[6], "12 drinks are left out; --drinks lists them");
        assert_eq!(lines.len(), 7);
        let empty = EatenReport {
            dishes: Vec::new(),
            all_dishes: 0,
            drinks_left_out: 0,
            on_five_orders_or_more: 0,
        };
        assert!(render_eaten(&empty, &book).ends_with("no dish to list\n"));
    }

    #[test]
    fn the_line_of_a_choice_says_when_the_store_did_not_know_the_shop() {
        use crate::domain::meal::MealName;
        let shop = MealName::parse("Example Clinic").unwrap();
        let known = ShopChanged {
            was_known: true,
            orders_removed: 3,
        };
        let unknown = ShopChanged {
            was_known: false,
            orders_removed: 0,
        };
        assert_eq!(
            render_shop_changed(&shop, false, known),
            "Example Clinic: sells no food; its name and 3 order(s) are removed\n"
        );
        assert!(render_shop_changed(&shop, false, unknown).contains("nothing was removed"));
        assert_eq!(
            render_shop_changed(&shop, true, known),
            "Example Clinic: sells food\n"
        );
        assert!(render_shop_changed(&shop, true, unknown).contains("check the spelling"));
    }

    #[test]
    fn the_list_of_the_shops_names_the_shops_with_food_and_counts_the_others() {
        use crate::domain::meal::MealName;
        let name = |text: &str| MealName::parse(text).unwrap();
        let known = KnownShops {
            food: vec![name("Example Bakery")],
            waiting: vec![name("Example Books"), name("Example Cafe")],
            no_food: 3,
        };
        assert_eq!(
            render_shops(&known),
            "shops that sell food: 1\n  Example Bakery\n\
             shops that wait for your choice: 2\n  Example Books\n  Example Cafe\n\
             shops that sell no food: 3 (their names are not kept)\n"
        );
    }

    #[test]
    fn the_report_of_a_platform_says_when_shops_wait_for_a_choice() {
        use crate::application::meals::MealReport;
        let report = MealReport {
            parsed: 2,
            unsupported: 1,
            no_food: 1,
            waiting_for_a_choice: 5,
            ..MealReport::default()
        };
        assert_eq!(
            render_meals(Platform::Square, &report),
            "square receipts parsed 2, partial 0, failed 0, unsupported 1, dish rows not read 0, of shops without food 1\n\
             5 square receipt(s) are of shops that wait for your choice: run `qm shops`, then import again\n"
        );
        // The control: a run with no shop that waits has no such line.
        let quiet = MealReport {
            parsed: 2,
            ..MealReport::default()
        };
        assert!(!render_meals(Platform::Square, &quiet).contains("choice"));
        // A run that read nothing and has receipts that wait says so.
        let only_waiting = MealReport {
            waiting_for_a_choice: 1,
            ..MealReport::default()
        };
        assert_eq!(
            render_meals(Platform::Square, &only_waiting),
            "1 square receipt(s) are of shops that wait for your choice: run `qm shops`, then import again\n"
        );
    }

    #[test]
    fn an_unread_row_is_printed_as_one_line_of_shapes() {
        use crate::application::parse::UnreadRow;
        let parse = ParseReport {
            unread_rows: vec![UnreadRow {
                order_number: "12345678901".to_owned(),
                row_index: 7,
                reason: "no rule matched".to_owned(),
                shape: vec![
                    "9/9".to_owned(),
                    "Aaaa\u{1b}[2J Aaaa".to_owned(),
                    "$9.99".to_owned(),
                ],
            }],
            ..ParseReport::default()
        };
        // One line for the row, with a control character of a cell shown as text.
        assert_eq!(
            render_unread_rows(&parse),
            "unread row: order 12345678901 row 7 (no rule matched): 9/9 | Aaaa\\u{1b}[2J Aaaa | $9.99\n"
        );
        assert_eq!(render_unread_rows(&ParseReport::default()), "");
    }

    #[test]
    fn the_last_line_of_the_import_report_names_conflicts_only_when_there_are_some() {
        let parse = |conflicts| ParseReport {
            pending: 9,
            left_for_later: 5,
            parsed: 1,
            partial: 2,
            failed: 3,
            unsupported: 4,
            not_in_this_run: 0,
            never_read: 0,
            unread_rows: Vec::new(),
            anomalies: 6,
            conflicts,
        };
        let last_line = |conflicts| {
            render_import(&ImportReport::default(), &parse(conflicts))
                .lines()
                .last()
                .expect("a line")
                .to_owned()
        };
        let counts =
            "freshdirect receipts parsed 1, partial 2, failed 3, unsupported 4, anomalies 6";
        assert_eq!(last_line(0), counts);
        assert_eq!(last_line(1), format!("{counts}, conflicts 1"));
        assert_eq!(last_line(2), format!("{counts}, conflicts 2"));
    }

    #[test]
    fn the_table_of_the_simple_rule_has_a_row_for_each_product_or_says_none() {
        use crate::application::recommend::SimpleRow;
        use crate::domain::ids::ProductId;
        use crate::domain::money::{Money, Quantity};
        use crate::domain::recommend::SimpleRecommendation;

        let none = render_simple(&SimpleReport {
            orders: 12,
            rows: Vec::new(),
        });
        assert_eq!(
            none,
            "12 orders; items in at least half of them and missing from the last:\nnone\n"
        );
        let product = ProductId::new(7).expect("id");
        let one = render_simple(&SimpleReport {
            orders: 12,
            rows: vec![SimpleRow {
                product: crate::application::ports::ProductLabel {
                    id: product,
                    display_name: "Whole Milk".to_owned(),
                    size_text: Some("1/2 gallon".to_owned()),
                    sold_by: crate::domain::states::SoldBy::Each,
                    department: Some("Dairy".to_owned()),
                    latest_raw_name: "Whole Milk - (1/2 gallon)".to_owned(),
                },
                recommendation: SimpleRecommendation {
                    product,
                    orders_with_product: 9,
                    orders_total: 12,
                    typical_quantity: Quantity::parse("2").expect("a quantity"),
                    last_price: Money::from_cents(579),
                },
            }],
        });
        let lines: Vec<&str> = one.lines().collect();
        assert_eq!(lines.len(), 3, "{one}");
        assert_eq!(
            lines[0],
            "12 orders; items in at least half of them and missing from the last:"
        );
        assert_eq!(
            lines[1],
            format!("{:<48} {:>8} {:>5}", "product", "orders", "qty")
        );
        assert_eq!(
            lines[2],
            format!("{:<48} {:>8} {:>5}", "Whole Milk (1/2 gallon)", "9/12", "2")
        );
    }

    #[test]
    fn the_import_report_shows_a_control_character_of_a_message_key_as_text() {
        // A Message-ID is read before the sender check, and a mail library keeps a folded
        // line break inside it. The second key forges a line of the report.
        let hostile = "a\u{1b}[2J@x.example";
        let forged = "b\r\n messages read 0, new 0@x.example";
        let import = ImportReport {
            read: 2,
            inserted: 0,
            inserted_by_platform: std::collections::BTreeMap::new(),
            already_known: 0,
            other_sender: 0,
            malformed: vec![hostile.to_owned(), forged.to_owned()],
            pages: crate::application::ports::ReceivedPages::default(),
        };
        let report = render_import(&import, &ParseReport::default());
        assert!(
            !report.contains(|c: char| c.is_control() && c != '\n'),
            "{report:?}"
        );
        // The first line and one line for each of the two messages. No receipt was read, so
        // the report has no line of receipt counts.
        assert_eq!(report.lines().count(), 3, "{report:?}");
        assert!(report.contains("malformed: a\\u{1b}[2J@x.example\n"));
        assert!(report.contains("malformed: b\\u{d}\\u{a} messages read 0, new 0@x.example\n"));
    }

    #[test]
    fn a_report_as_json_has_no_character_that_a_terminal_obeys_and_is_the_same_value() {
        // Every class that `serde_json` leaves as the character itself, and two that it
        // escapes: the delete character, the second control block, a direction mark, the line
        // separators, a tag character; a tab and an escape character.
        let text = "a\u{7f}b\u{9b}31m\u{85}c\u{202e}d\u{2028}e\u{2029}f\u{e0041}g\th\u{1b}i \"q\" \\ \u{e9}\u{1f34b}";
        let value = serde_json::json!({ "name": text, "list": [text, "plain"], "n": 3 });
        let json = json_text(&value).expect("json");

        assert!(
            !json.contains(|c: char| acts_on_a_terminal(c) && c != '\n'),
            "{json:?}"
        );
        assert!(json.contains(
            "a\\u007fb\\u009b31m\\u0085c\\u202ed\\u2028e\\u2029f\\udb40\\udc41g\\th\\u001bi"
        ));
        // Letters and signs that are not in the set stay as they are.
        assert!(json.contains("\u{e9}\u{1f34b}"));
        // The same value comes back, and the layout is the one of the pretty printer.
        let back: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");
        assert_eq!(back, value);
        assert_eq!(
            json.lines().count(),
            serde_json::to_string_pretty(&value)
                .expect("json")
                .lines()
                .count()
        );
    }

    #[test]
    fn the_line_of_an_added_item_shows_a_direction_mark_as_text() {
        use crate::domain::ids::AdditionId;
        use crate::domain::list::ItemText;

        // An item text refuses control characters when it is made, and admits a direction mark.
        let added = Added {
            id: AdditionId::new(4).expect("id"),
            item: ItemText::parse("miso \u{202e}etsap").expect("text"),
            reason: AddReason::NewFood,
            product: None,
        };
        assert_eq!(
            render_added(&added),
            "added 4: miso \\u{202e}etsap (new food to try)\n"
        );
    }

    #[test]
    fn the_reason_prompt_shows_a_control_character_of_the_item_as_text() {
        let mut shown = Vec::new();
        ask_reason("miso\u{1b}[2J\npaste", "1\n".as_bytes(), &mut shown).expect("io");
        let shown = String::from_utf8(shown).expect("utf-8");
        assert!(
            shown.starts_with("Why are you adding miso\\u{1b}[2J\\u{a}paste?\n"),
            "{shown:?}"
        );
        assert!(!shown.contains('\u{1b}'));
    }

    #[test]
    fn the_reason_prompt_takes_a_number_or_the_text_and_asks_again_otherwise() {
        let ask = |answers: &str| {
            let mut shown = Vec::new();
            let reason = ask_reason("miso paste", answers.as_bytes(), &mut shown).expect("io");
            (reason, String::from_utf8(shown).expect("utf-8"))
        };
        let (reason, shown) = ask("3\n");
        assert_eq!(reason, Some(AddReason::Recipe));
        assert_eq!(ask("2\n").0, Some(AddReason::RunningLow));
        assert_eq!(ask("almost running out\n").0, Some(AddReason::RunningLow));
        assert!(shown.contains("Why are you adding miso paste?"));
        assert!(shown.contains("  1  ran out, need to replace"));
        assert!(shown.contains("  2  almost running out"));
        assert!(shown.contains("  5  repeat favorite"));
        assert_eq!(ask("new-food\n").0, Some(AddReason::NewFood));
        assert_eq!(ask("Out-Of-Stock\n").0, Some(AddReason::OutOfStock));
        // A wrong answer is asked again; the end of the input gives no reason.
        let (reason, shown) = ask("because\n0\n9\n5\n");
        assert_eq!(reason, Some(AddReason::RepeatFavorite));
        assert_eq!(shown.matches("1-5> ").count(), 4);
        assert_eq!(ask("because\n").0, None);
    }

    #[test]
    fn a_text_is_cut_to_a_width_and_the_cut_is_marked() {
        assert_eq!(truncate("milk", 5), "milk");
        assert_eq!(truncate("milk", 4), "milk");
        assert_eq!(truncate("milk", 3), "mi\u{2026}");
        assert_eq!(truncate("milk", 1), "\u{2026}");
        assert_eq!(truncate("", 0), "");
    }

    #[test]
    fn a_width_of_zero_gives_the_mark_alone_and_does_not_stop_the_table() {
        assert_eq!(truncate("milk", 0), "\u{2026}");
    }

    #[test]
    fn the_table_of_the_bake_off_has_a_row_for_each_rule_with_its_shares() {
        use crate::domain::bakeoff::Tally;

        let tally = |listed, right| Tally { listed, right };
        let report = Bakeoff {
            orders: 510,
            orders_tested: 60,
            held: 700,
            scores: Rule::ALL
                .iter()
                .map(|rule| crate::domain::bakeoff::RuleScore {
                    rule: *rule,
                    at_lengths: vec![tally(300, 129), tally(600, 180), tally(900, 225)],
                    essentials: tally(1230, 301),
                })
                .collect(),
        };
        let text = render_bakeoff(&report);
        assert!(text.starts_with("Bake-off on the latest 60 of 510 orders."));
        for name in [
            "habit (qm due today)",
            "recency and frequency",
            "chance in closed form (Bayes)",
            "chance from samples (MCMC)",
        ] {
            let row = text
                .lines()
                .find(|line| line.starts_with(name))
                .expect("a row for each rule");
            let numbers: Vec<&str> = row.trim_start_matches(name).split_whitespace().collect();
            // 129 of 300 and of 700; 180 of 600; 225 of 900; 20.5 essentials for an order,
            // 301 of 1230 and of 700.
            assert_eq!(
                numbers,
                [
                    "0.43", "0.18", "0.30", "0.26", "0.25", "0.32", "20.5", "0.24", "0.43"
                ]
            );
        }

        let empty = Bakeoff {
            orders: 1,
            orders_tested: 0,
            held: 0,
            scores: Vec::new(),
        };
        assert!(render_bakeoff(&empty).ends_with("nothing to test.\n"));
    }

    #[test]
    fn a_share_rounds_to_two_decimals_and_has_no_number_for_an_empty_whole() {
        assert_eq!(share(0, 0), "-");
        assert_eq!(share(5, 0), "-");
        assert_eq!(share(0, 7), "0.00");
        assert_eq!(share(7, 7), "1.00");
        assert_eq!(share(1, 8), "0.13");
        assert_eq!(share(1, 3), "0.33");
        assert_eq!(share(2, 3), "0.67");
        assert_eq!(share(usize::MAX, 3), "-");
    }

    #[test]
    fn the_bake_off_takes_a_number_of_orders_and_a_seed() {
        let cli = Cli::try_parse_from(["qm", "bakeoff"]).expect("parse");
        assert!(matches!(
            cli.command,
            Command::Bakeoff {
                orders: 60,
                seed: 1
            }
        ));
        let cli =
            Cli::try_parse_from(["qm", "bakeoff", "--orders", "30", "--seed", "9"]).expect("parse");
        assert!(matches!(
            cli.command,
            Command::Bakeoff {
                orders: 30,
                seed: 9
            }
        ));
        assert!(Cli::try_parse_from(["qm", "bakeoff", "--orders", "many"]).is_err());
    }
}
