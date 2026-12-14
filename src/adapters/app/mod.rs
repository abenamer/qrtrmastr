//! The inbound adapter of the desktop window (ADR 0033). The window is a thin shell: each
//! thing that it shows or does is one method of [`App`], which calls a use case and gives
//! back a view. A view is a wire type: the JSON that a screen reads, under the names and in
//! the order of its fields. The shell package adds no rule and no statement of its own, so
//! each behaviour of the window is tested here, without a window.
//!
//! The fetch from Gmail (ADR 0034) is the one thing of the window that opens a connection
//! and holds a secret. The page gives the client secret one time and never gets it back,
//! and no method takes a host or a path from the page.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::adapters::config::ImportConfig;
use crate::adapters::mail::PlatformMail;
use crate::adapters::mail::gmail::{
    self, ClientFile, Credentials, Endpoints, GmailApi, GmailError, TokenFile,
};
use crate::adapters::mail::takeout::TakeoutExport;
use crate::adapters::receipts::registry::Registry;
use crate::adapters::receipts::seamless::MealParsers;
use crate::adapters::receipts::weee::WeeeReceipts;
use crate::adapters::recipe_page::RecipeSite;
use crate::adapters::sqlite::SqliteStore;
use crate::application::basket::{FillBasket, WhatWeBuy};
use crate::application::comparison::PairReceipts;
use crate::application::eaten::{EatenOptions, WhatWeEat};
use crate::application::import::{ImportError, ImportMail};
use crate::application::leave_out::{AskWhy, WhyState};
use crate::application::list::ManageList;
use crate::application::meals::ParseMeals;
use crate::application::migrate::Migrate;
use crate::application::order_list::ReadyToOrder;
use crate::application::parse::ParsePending;
use crate::application::ports::{Catalog, Comparisons, NewPairAnswer, OrderLists, Usage};
use crate::application::ports::{
    KeptRecipes, MailSource, MailStream, PageError, ProductLabel, RawMessageStore, RecipePages,
    ShopChoices, StoreError,
};
use crate::application::recipe_kept::{RecipeError, Recipes};
use crate::application::recommend::{Due, HabitOptions, HabitReport, HabitRow, ReminderRow};
use crate::domain::basket::is_the_thing;
use crate::domain::close::{self, WordWeights};
use crate::domain::eaten::{Eaten, OptionCount};
use crate::domain::ids::{AdditionId, OrderListId, ProductId};
use crate::domain::leave_out::{Answer, DaysAway, DaysAwayError};
use crate::domain::list::{Addition, ItemText, ItemTextError};
use crate::domain::meal::MealName;
use crate::domain::order_list::{
    NamedProduct, NewOrderList, OpenDifferences, OrderLine, OrderLineError, StoredOrderList,
};
use crate::domain::recipe::RecipeBook;
use crate::domain::recipe_page::{
    DishName, Doubt, KeptRecipe, PageAddress, PageRecipe, doubts, item_of,
};
use crate::domain::recommend::{Thresholds, days_between};
use crate::domain::states::{
    AddReason, Grocer, LeaveOutReason, ListOrigin, NotBoughtAnswer, PairAnswer, PairSource,
    Platform, SetAside, SoldBy, SyncKind,
};
use crate::domain::usage::SyncLine;

/// Why the window cannot open its data or answer a screen. The text of each variant is
/// what the window shows; it holds no value of a receipt.
#[derive(Debug, Error)]
pub enum AppError {
    /// The folder of the database file cannot be made.
    #[error("cannot make the folder of the database: {0}")]
    Folder(#[source] std::io::Error),
    /// The store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The export could not be read: no file, no mail in it, or a broken archive.
    #[error(transparent)]
    Import(#[from] ImportError),
    /// A page is read already. One page is read at a time.
    #[error("a page is read already; wait until it ends")]
    Reading,
    /// An import or a fetch runs already. One runs at a time.
    #[error("an import or a fetch runs already; wait until it ends")]
    Busy,
    /// A text is no name of a shop: it is empty or too long.
    #[error("that is no name of a shop")]
    NoShopName,
    /// A text is no item for the next order: it is empty, too long, or holds a line break
    /// or a control character.
    #[error("that is no item: {0}")]
    NoItem(#[from] ItemTextError),
    /// A text is no reason for an addition. It is a fault of the page: the page offers the
    /// reasons that the program gives it.
    #[error("that is no reason for an addition")]
    NoReason,
    /// No addition has this number: it was taken off already, or an order was delivered
    /// since it was added.
    #[error("that addition is no longer on the list")]
    NoAddition,
    /// The number that the screen gave back is no number of a product.
    #[error("that is no product of the list")]
    NoProduct,
    /// The text that the screen gave back is none of the reasons for a product that is
    /// left out.
    #[error("that is no reason to leave a product out")]
    NoLeaveOutReason,
    /// A text is no day, as `2026-12-20` is one.
    #[error("that is no day")]
    NoDay,
    /// The page named a grocer that the program does not know.
    #[error("that is no grocer")]
    NoGrocer,
    /// An order list holds the screen "Next order": the person said "I'm ready to order".
    #[error(
        "the next order is marked as ordered; use \"Change what I ordered\" or \"Start another order\" first"
    )]
    Ordered,
    /// No order list holds the screen, so there is none to change or to set aside.
    #[error("no order is marked as ordered")]
    NothingOrdered,
    /// The person ticked no row.
    #[error("no item is ticked")]
    NothingTicked,
    /// A row that the page named is not on the screen "Next order" of this day.
    #[error("a ticked row is no longer on the screen; open the screen again")]
    NoRow,
    /// The number that the screen gave back is no order list that the question is about.
    #[error("that order is no longer on the screen; open the screen again")]
    NoOrderList,
    /// The text that the screen gave back is none of the answers for a line that was not
    /// bought, or the list has no such line.
    #[error("that is no answer for an item that was not on the receipt")]
    NoAnswer,
    /// A row of the screen is no line of an order list.
    #[error("a row cannot be stored: {0}")]
    NoLine(#[from] OrderLineError),
    /// The two days are not days away: the last one is before the first.
    #[error("those are no days away: {0}")]
    NoDaysAway(#[from] DaysAwayError),
    /// A recipe could not be read from a page, kept, or read back.
    #[error(transparent)]
    Recipe(#[from] RecipeError),
    /// The person asked to keep a recipe for a dish, and no recipe was read for that dish
    /// since the window opened or since another page was read.
    #[error("read the recipe of a page for this dish first")]
    NothingRead,
    /// The person did not mark the box that says that they use the fetch from Gmail at
    /// their own risk. The program takes no OAuth client without it.
    #[error("mark the box first: you use the fetch from Gmail at your own risk")]
    NotUnderstood,
    /// No OAuth client is stored, or the stored one does not say that the person uses the
    /// option at their own risk.
    #[error("no OAuth client is stored; give the client ID and the client secret first")]
    NoClient,
    /// No sign-in to Google is in the data folder of the program.
    #[error("no sign-in to Google is stored in the data folder of the program")]
    NoSignIn,
    /// The OAuth client has not the form of one, a file of the option cannot be used, or
    /// Google did not answer a call as the program needs. The text holds no secret.
    #[error(transparent)]
    Gmail(#[from] GmailError),
}

/// The warning of the fetch from Gmail, in the words of the maintainer (ADR 0034). The page
/// shows it before anything else of the option; a test fails when the page does not hold it
/// word for word.
pub const GMAIL_WARNING: &str = "DO NOT USE THIS OPTION IF YOU HAVE NEVER USED GOOGLE CLOUD TO ACCESS YOUR GMAIL BEFORE. THIS IS FOR EXPERIENCED DEVELOPERS ONLY.";

/// The statement of the risk of the fetch from Gmail (ADR 0034). The page shows it below the
/// warning; a test fails when the page does not hold it word for word. When a change makes
/// the program store or send more, the same change corrects this text.
pub const GMAIL_RISK: &str = "This gives the program permission to read your Gmail. You make and control that permission in your own Google account. The program asks Gmail for the mail of the senders of receipts, of the grocers FreshDirect and Weee and of restaurant platforms, and stores only the items that it finds, but the permission is for all your mail. The client secret and the sign-in are kept in plain files on this computer. They are not encrypted. Each program that you run can read them, and so can each person who can open your files or a copy of them, such as a backup. A person or a program that has these files can read all your Gmail, until you end the permission in your Google account. No person reviews this setup for you or helps you with it. You use it at your own risk. If you are not sure, use the export.";

/// The most messages that one fetch reads, as `qm fetch` without `--max`.
const FETCH_MAX: usize = 500;

/// What the window works on: the database file.
pub struct App {
    store: SqliteStore,
    /// How many messages the import that runs has read. The window asks for it while it
    /// waits.
    read: Arc<AtomicUsize>,
    /// Whether an import or a fetch runs.
    importing: AtomicBool,
    /// The data folder: the folder of the database file. The files of the fetch from Gmail
    /// are in it.
    folder: PathBuf,
    /// From which moment the last fetch of this run of the program asked Gmail for mail:
    /// `None` before the first fetch, `Some(None)` for a fetch of all the mail. A fetch
    /// after an answer about a shop reads from the same moment (see [`App::gmail_fetch_again`]).
    fetched_from: Mutex<Option<Option<jiff::Timestamp>>>,
    /// When the window of this run of the program was opened; `None` when no window said
    /// so. The opening before it is the one that the screen counts the days from.
    opened_at: Mutex<Option<jiff::Timestamp>>,
    /// The grocer whose tab is open on the screens "Next order" and "What we eat at home"
    /// (ADR 0041). Each method of the two screens works on this grocer. FreshDirect until
    /// the page says another one with [`App::show_grocer`].
    grocer: Mutex<Grocer>,
    /// The addresses of Google. No method changes them for the page.
    google: Endpoints,
    /// Whether a call to Google must be HTTPS. False in a test only.
    https_only: bool,
    /// Where the recipe of a page is read from.
    pages: PageReader,
    /// The recipe that was read last, with its dish and its address, until it is kept or
    /// another page is read. The page asks to keep it by the name of the dish, and gives
    /// no recipe back.
    read_last: Mutex<Option<(DishName, PageAddress, PageRecipe)>>,
    /// Whether a page is read now. One page is read at a time, so that the recipe that the
    /// screen shows is the one that the program holds.
    reading: AtomicBool,
}

/// Where the recipe of a page is read from: a site of the web, or, in a test, a function
/// that answers with no connection.
#[derive(Debug, Clone)]
pub enum PageReader {
    /// The reader of the program.
    Site(RecipeSite),
    /// For a test.
    Fixed(fn(&PageAddress) -> Result<PageRecipe, PageError>),
}

impl RecipePages for PageReader {
    async fn recipe(&self, address: &PageAddress) -> Result<PageRecipe, PageError> {
        match self {
            Self::Site(site) => site.recipe(address).await,
            Self::Fixed(answer) => {
                // A page of the web is not there at once: the answer of a test waits one
                // turn too, so that a test can ask for two pages at one time.
                tokio::task::yield_now().await;
                answer(address)
            }
        }
    }
}

/// The screen "Recipes" (ADR 0036): the dishes that are ordered most, each with words to
/// search with and the recipe that the person kept for it.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct RecipesView {
    /// The dishes, the one on the most orders first.
    pub dishes: Vec<RecipeDishView>,
}

/// One dish of the screen "Recipes".
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct RecipeDishView {
    /// The name of the dish.
    pub name: String,
    /// On how many orders it is.
    pub orders: usize,
    /// At how many restaurants.
    pub places: usize,
    /// The median price of one ordered, `$30.97`; `null` when no line has a price.
    pub price: Option<String>,
    /// The day of the latest order, `2026-10-03`.
    pub last: String,
    /// Words to search for a recipe with. The window names no site.
    pub search: Vec<String>,
    /// The recipe that the person kept for the dish; `null` when there is none.
    pub kept: Option<KeptView>,
}

/// A recipe that was read from a page, before the person keeps it.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct ReadView {
    /// The title of the recipe.
    pub title: String,
    /// How much it makes; `null` when the page says none.
    pub makes: Option<String>,
    /// Each ingredient line, as the page has it.
    pub lines: Vec<String>,
    /// What looks wrong about the recipe for this dish, in sentences; empty when nothing
    /// does.
    pub doubts: Vec<String>,
}

/// A recipe that the person kept for a dish.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct KeptView {
    /// The title of the recipe.
    pub title: String,
    /// The address of its page.
    pub address: String,
    /// How much it makes; `null` when the page says none.
    pub makes: Option<String>,
    /// Each ingredient line, as the page has it.
    pub lines: Vec<String>,
    /// The things to buy for the recipe, in its order, after the home swaps. The things of
    /// the pantry are not among them.
    pub to_buy: Vec<ThingView>,
    /// The things of a pantry that the recipe needs, which a household has in most weeks.
    pub pantry: Vec<String>,
    /// What the things to buy cost at the prices last paid; `null` when no thing has a
    /// price yet.
    pub at_home: Option<HomeCostView>,
    /// What the dish costs ordered; `null` when no order has the dish with a price.
    pub ordered: Option<OrderedView>,
}

/// One thing to buy for a kept recipe.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct ThingView {
    /// The plain name of the thing, after a home swap: `uncooked pizza dough`.
    pub thing: String,
    /// The line of the recipe, which says how much of it: `1 pound uncooked pizza dough`.
    pub line: String,
    /// What the recipe says, when a home swap changed it into the thing; else `null`.
    pub recipe_says: Option<String>,
    /// What the button adds to the next order: the line of the recipe, so that the
    /// addition says how much. The name of the thing when a home swap changed the thing,
    /// or when the line is none that the next order takes: too long, or not found. `null`
    /// when the name is none that the next order takes either: the thing has no button.
    pub add: Option<String>,
    /// The line of the next order that is this thing: an essential, or an addition of the
    /// person. `null` when the next order does not have the thing yet.
    pub in_next_order: Option<String>,
    /// The number of the addition, when the line of the next order is the addition that
    /// the tick of this thing makes: the person can take it off the order again here.
    /// `null` for another addition, for an essential and for no line.
    pub addition: Option<i64>,
    /// Whether the line of the next order is an essential: a reminder of what the
    /// household buys often, and nothing that the person chose.
    pub essential: bool,
    /// The product of that kind that the household bought last; `null` when the thing is
    /// new to the orders.
    pub bought: Option<BoughtView>,
}

/// The product that the household bought last for a thing.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct BoughtView {
    /// The name of the product with its size, as the latest receipt printed it.
    pub product: String,
    /// The day of the latest order with it, `2026-03-10`.
    pub last: String,
    /// The price last paid: of one for a product sold by the piece, of the line for one
    /// sold by weight. `$3.99`.
    pub price: String,
}

/// What the things to buy cost at the prices last paid. It is the sum of whole packs, and
/// the pantry is not in it: no price of one meal.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct HomeCostView {
    /// The sum, `$12.40`.
    pub sum: String,
    /// How many things have a product with a price.
    pub priced: usize,
    /// How many things the recipe needs bought.
    pub things: usize,
}

/// What the household pays when it orders the dish.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct OrderedView {
    /// The name of the dish on the orders.
    pub dish: String,
    /// The median price of one, `$9.21`.
    pub price: String,
    /// On how many orders the dish is.
    pub orders: usize,
}

/// The screen "What we eat at home": each product of the grocery orders.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct GroceriesView {
    /// The tabs of the screen, one for each grocer. The products are of the grocer whose
    /// tab is open.
    pub grocers: Vec<GrocerTabView>,
    /// The name of the grocer whose tab is open.
    pub grocer: String,
    /// How many grocery orders of that grocer are stored with a line.
    pub orders: usize,
    /// Each product, the one on the most orders first.
    pub products: Vec<GroceryView>,
    /// The reasons that an addition can have, for the question after a tick.
    pub reasons: Vec<ReasonView>,
}

/// One product of the grocery orders.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct GroceryView {
    /// The name of the product with its size, as the latest receipt printed it.
    pub name: String,
    /// On how many orders it is.
    pub orders: usize,
    /// The day of the latest order with it, `2026-03-10`.
    pub last: String,
    /// The price last paid: of one for a product sold by the piece, of the line for one
    /// sold by weight. `$3.99`.
    pub price: String,
    /// Whether the name is a text that the next order takes as an addition: the row has
    /// a tick box then.
    pub addable: bool,
    /// The number of the addition of the next order that has the words of the name;
    /// `null` when the person did not add the product. The tick of the row is this.
    pub addition: Option<i64>,
    /// The reason of that addition, as a person says it; `null` with no addition.
    pub reason: Option<String>,
}

/// The lines of the next order that a thing of a recipe is compared with.
struct NextOrderLines {
    /// What the person added, as the list shows it, each with its number.
    additions: Vec<(i64, String)>,
    /// The essentials, each with its size.
    essentials: Vec<String>,
}

/// The line of the next order that is a thing of a recipe.
#[derive(Debug, PartialEq, Eq)]
struct InOrder {
    /// The line, as the next order shows it.
    line: String,
    /// The number of the addition, when the line is the addition that the tick of the
    /// thing makes: the same words. Taking the tick off takes this addition off.
    addition: Option<i64>,
    /// Whether the line is an essential: a reminder of what the household buys often.
    essential: bool,
}

impl NextOrderLines {
    /// The line of the next order that is the thing `want`, whose tick adds `add`.
    ///
    /// First the addition with the words of the tick: the person made it for this thing,
    /// and can take it off again here. Then another addition that is the thing: the item
    /// rule of a recipe line (ADR 0036) reads the thing in it, or it is of the kind. The
    /// person made that one for a reason of their own, so it has no number here and the
    /// recipe cannot take it off. Then an essential of the kind.
    fn line_for(&self, want: &str, add: Option<&str>) -> Option<InOrder> {
        // The store keeps an addition with one space between its words.
        let add = add.and_then(|add| ItemText::parse(add).ok());
        let same = self.additions.iter().find(|(_, addition)| {
            add.as_ref()
                .is_some_and(|add| add.as_str() == addition.as_str())
        });
        if let Some((id, addition)) = same {
            return Some(InOrder {
                line: addition.clone(),
                addition: Some(*id),
                essential: false,
            });
        }
        let other = self.additions.iter().find(|(_, addition)| {
            item_of(addition).as_deref() == Some(want) || is_the_thing(want, addition)
        });
        if let Some((_, addition)) = other {
            return Some(InOrder {
                line: addition.clone(),
                addition: None,
                essential: false,
            });
        }
        self.essentials
            .iter()
            .find(|essential| is_the_thing(want, essential))
            .map(|essential| InOrder {
                line: essential.clone(),
                addition: None,
                essential: true,
            })
    }
}

fn doubt_text(doubt: &Doubt, dish: &str, title: &str) -> String {
    match doubt {
        Doubt::AnotherDish => {
            format!("The recipe is \"{title}\", and the meal is \"{dish}\".")
        }
        Doubt::FewLines(1) => "It has only 1 ingredient.".to_owned(),
        Doubt::FewLines(lines) => format!("It has only {lines} ingredients."),
        Doubt::ManyLines(lines) => format!("It has {lines} ingredients."),
        Doubt::LinesWithoutItem(without, of) => {
            format!("In {without} of its {of} lines the program found nothing to buy.")
        }
    }
}

/// What the screen knows of the fetch from Gmail. It never holds the client secret or the
/// sign-in.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct GmailView {
    /// Whether an OAuth client is stored that the person gave at their own risk.
    pub client_stored: bool,
    /// The client ID of the stored client. It is no secret: it is a part of the address
    /// that a person opens to sign in.
    pub client_id: Option<String>,
    /// Whether a sign-in to Google is in the data folder.
    pub signed_in: bool,
}

/// What an import did, for the screen "Get your receipts".
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct ImportView {
    /// How many messages the export has, of every sender.
    pub read: usize,
    /// How many of them are new mail of a shop that the program knows.
    pub new_messages: usize,
    /// How many mails of such a shop the program had already.
    pub already_known: usize,
    /// How many grocery receipts became an order in this run.
    pub grocery_orders: usize,
    /// How many grocery receipts the program could not read.
    pub grocery_unread: usize,
    /// How many restaurant receipts became an order in this run.
    pub restaurant_orders: usize,
    /// How many restaurant receipts the program could not read.
    pub restaurant_unread: usize,
    /// How many receipts of Square are of a shop that waits for the answer whether it
    /// sells food.
    pub waiting_for_a_shop: usize,
    /// Whether a fetch read as many messages as one fetch reads at most. Gmail gives the
    /// newest mail first, so older mail of the senders was then possibly not read, and a
    /// later fetch does not go back to it. Always false for an import of an export.
    pub limit_reached: bool,
}

/// The shops of Square, for the question which of them sell food.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct ShopsView {
    /// The shops that wait for an answer, by name.
    pub waiting: Vec<String>,
    /// The shops that sell food, by name.
    pub food: Vec<String>,
    /// How many shops sell no food. The program does not keep their names.
    pub no_food: u64,
}

/// The platforms whose shops are of many kinds: the user says which sell food (ADR 0026).
const SHOPS_OF: Platform = Platform::Square;

/// A source that counts each message that it hands on.
struct Counted<S> {
    inner: S,
    read: Arc<AtomicUsize>,
}

impl<S: MailSource> MailSource for Counted<S> {
    fn messages(&self) -> MailStream {
        let mut inner = self.inner.messages();
        let read = Arc::clone(&self.read);
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        tokio::spawn(async move {
            while let Some(message) = inner.recv().await {
                read.fetch_add(1, Ordering::Relaxed);
                if tx.send(message).await.is_err() {
                    // The import stopped; nobody reads on.
                    break;
                }
            }
        });
        rx
    }
}

/// Says that no import runs when the import ends, also when it ends with an error.
struct Importing<'a>(&'a AtomicBool);

impl Drop for Importing<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// How many extras and how many reminders the screen "Next order" lists, as `qm due` does
/// without `--top` and `--remember`.
const EXTRAS: usize = 10;
const REMINDERS: usize = 5;

/// The name of a grocer as a screen shows it.
fn grocer_label(grocer: Grocer) -> &'static str {
    match grocer {
        Grocer::Freshdirect => "FreshDirect",
        Grocer::Weee => "Weee",
    }
}

/// One tab of the screens "Next order" and "What we eat at home": a grocer (ADR 0041).
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct GrocerTabView {
    /// The key of the grocer, which the page gives back to open the tab: `weee`.
    pub key: String,
    /// The name of the grocer on the tab.
    pub label: String,
    /// Whether this is the tab that the view is of.
    pub open: bool,
    /// Whether an order list of the grocer waits for its receipt: the tab says so.
    pub waiting: bool,
}

/// The screen "Next order": what the next grocery order most likely holds, by the habit
/// rule of `qm due` (ADR 0009, ADR 0011).
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct NextOrderView {
    /// The tabs of the screen, one for each grocer. The lists and each other part of the
    /// view are of the grocer whose tab is open.
    pub grocers: Vec<GrocerTabView>,
    /// The name of the grocer whose tab is open, for the sentences of the screen.
    pub grocer: String,
    /// The day that the lists are of, `2026-12-02`.
    pub as_of: String,
    /// How many grocery orders are stored.
    pub orders: usize,
    /// Over how many of the latest orders `in_recent` of a row is counted; 0 when no row
    /// is listed.
    pub recent_orders: usize,
    /// In at least a quarter of the latest orders: the core of the next order.
    pub essentials: Vec<OrderRowView>,
    /// The next most habitual products.
    pub extras: Vec<OrderRowView>,
    /// Bought before and gone from the latest orders. The list changes each day.
    pub remember: Vec<RememberRowView>,
    /// What the person added by hand since the latest order.
    pub additions: Vec<AdditionView>,
    /// Habitual products that are left out because the last purchase was a stock.
    pub stocked: Vec<StockedView>,
    /// The reasons that an addition can have, for the form.
    pub reasons: Vec<ReasonView>,
    /// The order list that holds the screen (ADR 0039); `null` when the person can change
    /// the ticks. While it is there, the screen shows "Ordered" and changes no tick.
    pub order_list: Option<OrderListView>,
    /// The order lists that wait for their receipts, the oldest first, each with its
    /// sentence and its lines for the modal "See the list" (ADR 0040).
    pub waiting_orders: Vec<WaitingOrderView>,
    /// The order list with no receipt that the screen asks about, "Did you place the
    /// order?" (R16 of ADR 0039); `null` when it asks about none.
    pub placed_question: Option<PlacedQuestionView>,
    /// The compared order lists with lines that the receipt does not have, the oldest
    /// first, until the person puts them away.
    pub differences: Vec<DifferencesView>,
    /// What the screen says when the receipts were not read today (ADR 0039); `null` when
    /// a sync ended today.
    pub sync: Option<SyncLineView>,
    /// The reasons to leave a suggested product out, for the question "Why?" (ADR 0038).
    pub leave_out_reasons: Vec<ReasonView>,
    /// The days away that hold the day of the screen, or the next ones; `null` when the
    /// person gave none that are not over.
    pub away: Option<AwayView>,
    /// The reason that the program gives a tick that is taken off, with no question: the
    /// household is away today. The person can change it on the row. `null` when the
    /// screen asks.
    pub covering: Option<ReasonView>,
}

/// The order list that holds the screen "Next order".
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct OrderListView {
    /// The day on which the person said "I'm ready to order", `2026-12-10`.
    pub saved_on: String,
    /// The lines for a copy, one for each row that was ticked: `3 x Whole Milk (1/2 gallon)`.
    pub lines: Vec<String>,
}

impl OrderListView {
    fn of(list: &StoredOrderList) -> Self {
        Self {
            saved_on: list.saved_on.to_string(),
            lines: list.lines.iter().map(copied_line).collect(),
        }
    }
}

/// One order list that waits for its receipt, as the screen names it and opens it.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct WaitingOrderView {
    /// The number of the list, which the page gives back for "This order never happened".
    pub list: i64,
    /// `Your order on 12/25/2026 at 3 PM`: the title of the modal.
    pub title: String,
    /// `Your order on 12/25/2026 at 3 PM is waiting for a receipt`.
    pub sentence: String,
    /// The lines of the list, `3 x Whole Milk (1/2 gallon)`, in the order in which the
    /// list had them when it was stored.
    pub lines: Vec<String>,
}

/// One line of a compared order list in the modal "See the list".
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct SeenLineView {
    /// The line, `3 x Whole Milk (1/2 gallon)`.
    pub text: String,
    /// Whether the receipt does not have the line.
    pub not_on_receipt: bool,
}

/// The order list that the screen asks about: it has no receipt after a sync.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct PlacedQuestionView {
    /// The number of the list, which the page gives back with the answer.
    pub list: i64,
    /// The day on which the person said "I'm ready to order", `2026-12-03`.
    pub saved_on: String,
}

/// The lines of one compared order list that the receipt does not have.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct DifferencesView {
    /// The number of the list, which the page gives back.
    pub list: i64,
    /// The day on which the person said "I'm ready to order", `2026-12-03`.
    pub saved_on: String,
    /// `Your order on 12/3/2026 at 9:15 AM`: the title of the modal "See the list".
    pub title: String,
    /// Each line of the list in its stored order, for the modal, with a mark on a line
    /// that the receipt does not have.
    pub all_lines: Vec<SeenLineView>,
    /// The lines, in the order of the list.
    pub lines: Vec<NotBoughtView>,
    /// The purchases of the receipt that were on no line and that no line was bought by:
    /// the list of "I bought something else" (ADR 0042, R13).
    pub unlisted: Vec<PurchaseView>,
}

/// A purchase of a receipt that was on no line of its order list.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PurchaseView {
    /// The number of the product, which the page gives back.
    pub product: i64,
    /// The name of the product with its size: `Soy Milk (1/2 gallon)`.
    pub name: String,
}

impl PurchaseView {
    fn of(product: &NamedProduct) -> Self {
        Self {
            product: product.id.get(),
            name: match &product.size {
                Some(size) => format!("{} ({size})", product.name),
                None => product.name.clone(),
            },
        }
    }
}

/// What the rule of the close products gives one compared order list (ADR 0042): the
/// purchases on no line with their names, and the question of each line that has one.
#[derive(Debug, Default)]
struct CloseProducts {
    /// Each purchase on no line of the receipt.
    unlisted: Vec<NamedProduct>,
    /// The number of a line and the purchase that the program asks about.
    questions: Vec<(i64, ProductId)>,
}

/// One line that was on the order list and not on the receipt.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct NotBoughtView {
    /// The number of the line in its list, which the page gives back.
    pub line_no: i64,
    /// The text of the line.
    pub text: String,
    /// The answer of the person; `null` when none was given.
    pub answer: Option<ReasonView>,
    /// The purchase of "Did you buy A instead?" (ADR 0042, R1); `null` when no purchase on
    /// no line is close, or the line has an answer or a purchase.
    pub question: Option<PurchaseView>,
    /// The purchase that the person said the line was bought by; `null` for none. The
    /// control "change" asks about it again (R10).
    pub bought_instead: Option<PurchaseView>,
    /// Whether the line has a product. Only such a line takes a purchase of the list of "I
    /// bought something else".
    pub can_pick: bool,
    /// Where the item is in the next order: `essential` when its product is an essential,
    /// `added` when an addition has it; `null` when the person can add it.
    pub in_next_order: Option<String>,
}

/// The item of an addition for a line that was not bought: the text of the line, cut to the
/// length that an addition holds. `None` when the text is no item.
fn item_of_line(text: &str) -> Option<ItemText> {
    let cut: String = text
        .chars()
        .take(crate::domain::list::ITEM_TEXT_MAX)
        .collect();
    ItemText::parse(&cut).ok()
}

/// The answer for a line that was not bought, as the screen says it.
fn answer_view(answer: NotBoughtAnswer) -> ReasonView {
    ReasonView {
        value: answer.as_str().to_owned(),
        phrase: match answer {
            NotBoughtAnswer::Forgot => "I forgot",
            NotBoughtAnswer::ShopDidNotHaveIt => "The shop didn't have it",
        }
        .to_owned(),
    }
}

impl DifferencesView {
    fn of(
        open: &OpenDifferences,
        list: Option<&StoredOrderList>,
        report: &HabitReport,
        close: &CloseProducts,
    ) -> Self {
        let purchase = |id: ProductId| {
            close
                .unlisted
                .iter()
                .find(|product| product.id == id)
                .map(PurchaseView::of)
        };
        Self {
            unlisted: close
                .unlisted
                .iter()
                .filter(|product| {
                    !open
                        .lines
                        .iter()
                        .any(|line| line.bought_instead == Some(product.id))
                })
                .map(PurchaseView::of)
                .collect(),
            list: open.list.get(),
            saved_on: open.saved_on.to_string(),
            title: list.map(order_title).unwrap_or_default(),
            all_lines: list
                .map(|list| {
                    (1_i64..)
                        .zip(&list.lines)
                        .map(|(line_no, line)| SeenLineView {
                            text: copied_line(line),
                            not_on_receipt: open
                                .lines
                                .iter()
                                .any(|not| not.line_no == line_no && not.bought_instead.is_none()),
                        })
                        .collect()
                })
                .unwrap_or_default(),
            lines: open
                .lines
                .iter()
                .map(|line| {
                    let essential = line.product.is_some_and(|product| {
                        report
                            .essentials
                            .iter()
                            .any(|row| row.product.id == product)
                    });
                    // The same words as "Add to next order" makes, or the same product.
                    let item = item_of_line(&line.text);
                    let added = report.additions.iter().any(|addition| {
                        item.as_ref() == Some(&addition.item)
                            || (line.product.is_some() && addition.product == line.product)
                    });
                    NotBoughtView {
                        line_no: line.line_no,
                        text: line.text.clone(),
                        answer: line.answer.map(answer_view),
                        question: close
                            .questions
                            .iter()
                            .find(|(line_no, _)| *line_no == line.line_no)
                            .and_then(|(_, id)| purchase(*id)),
                        bought_instead: line.bought_instead.and_then(purchase),
                        can_pick: line.product.is_some(),
                        in_next_order: if essential {
                            Some("essential".to_owned())
                        } else if added {
                            Some("added".to_owned())
                        } else {
                            None
                        },
                    }
                })
                .collect(),
        }
    }
}

/// A line of an order list as the person copies it: `3 x Whole Milk (1/2 gallon)`.
fn copied_line(line: &OrderLine) -> String {
    line_of(line.quantity(), line.text())
}

/// A quantity and a text as one line of "Your order" and of the copied list. A row of the
/// screen and the line that "I'm ready to order" stores for it read the same.
fn line_of(quantity: &str, text: &str) -> String {
    format!("{} x {}", quantity.trim(), text.trim())
}

/// The title of an order list, `Your order on 12/25/2026 at 3 PM`, from the time at which it
/// was stored, in the time zone of the computer.
fn order_title(list: &StoredOrderList) -> String {
    let local = list
        .saved_at
        .to_zoned_datetime(jiff::tz::TimeZone::system());
    title_at(local.datetime())
}

/// The title for a day and a time: the month, the day and the year, and the hour of a clock
/// of 12 hours, with the minutes when they are not zero.
fn title_at(stored: jiff::civil::DateTime) -> String {
    let hour = match stored.hour() % 12 {
        0 => 12,
        hour => hour,
    };
    let half = if stored.hour() < 12 { "AM" } else { "PM" };
    let time = match stored.minute() {
        0 => format!("{hour} {half}"),
        minute => format!("{hour}:{minute:02} {half}"),
    };
    format!(
        "Your order on {}/{}/{} at {time}",
        stored.month(),
        stored.day(),
        stored.year()
    )
}

/// The sentence of the screen for an order list that waits.
fn waiting_sentence(grocer: Grocer, stored: jiff::civil::DateTime) -> String {
    // "Your order on ..." of the title, with the grocer: "Your Weee order on ...".
    let title = title_at(stored);
    let rest = title.strip_prefix("Your order").unwrap_or(&title);
    format!(
        "Your {} order{rest} is waiting for a receipt",
        grocer_label(grocer)
    )
}

/// One row that the person ticked, as the page names it for "I'm ready to order". The
/// program takes the text of the line from its own lists, and none from the page.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct TickedRow {
    /// The list of the screen: `essentials`, `extras`, `remember` or `additions`.
    pub list: String,
    /// The number of the product of the row; for an addition, the number of the addition.
    pub key: i64,
}

/// How long ago the window was opened and the receipts were read. The screen shows the
/// days; no log has the times.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct SyncLineView {
    /// How many days ago the window was opened before this time; `null` for the first time.
    pub opened_days_ago: Option<i64>,
    /// How many days ago the receipts were last read; `null` when no sync ended yet.
    pub read_days_ago: Option<i64>,
    /// Whether "Read new receipts" can start the fetch from Gmail: an OAuth client and a
    /// sign-in are stored. If not, the screen shows the steps of the Takeout export.
    pub can_fetch: bool,
}

/// The days on which the household is away. The screen shows them; no log has them.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct AwayView {
    /// The first day away, `2026-12-20`.
    pub first: String,
    /// The last day away; `null` until the person says that they are back.
    pub last: Option<String>,
    /// Whether the day of the screen is one of the days.
    pub today: bool,
}

/// What the person answered for a product whose tick is off.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct LeftOutView {
    /// The stored text of the reason; `null` when the person gave none.
    pub value: Option<String>,
    /// The answer as the screen says it: `We still have it`, or `no reason given`.
    pub phrase: String,
}

/// One product of the essentials or the extras.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct OrderRowView {
    /// The number of the product, which the page gives back when the person takes the
    /// tick off or puts it back.
    pub product: i64,
    /// The name of the product, without its size.
    pub name: String,
    /// The size as the receipt printed it; `null` when it printed none.
    pub size: Option<String>,
    /// In how many of the latest orders the product is.
    pub in_recent: usize,
    /// The day of the last purchase, `2026-11-23`.
    pub last_bought: String,
    /// The usual quantity: `3`, or `2.63 lb` for a product that is sold by weight.
    pub quantity: String,
    /// The line of the row in "Your order" (ADR 0043): `3 x Whole Milk (1/2 gallon)`, as an
    /// order list has it after "I'm ready to order".
    pub line: String,
    /// The answer of the person who took the tick off; `null` while the tick is on.
    pub left_out: Option<LeftOutView>,
    /// The number of the product of the row above, when the person said that the two were
    /// bought one for the other (ADR 0042, R14); `null` for any other row. The page shows
    /// such a row as the second one of a pair.
    pub pair_of: Option<i64>,
    /// Whether the tick of this row is off and another product of its pair has its tick
    /// in the same list: the page asks no "Why?" then (R15).
    pub pair_ordered: bool,
}

/// Puts the second product of each pair with a "Yes" directly below the first one, in the
/// list of the habit rule that has the first one (ADR 0042, R14). `partners` are the rows
/// of the products that no list has. A product is put in one time, below the first row of
/// a pair of it, and it leaves the reminders.
fn with_pair_rows(
    report: &mut HabitReport,
    pairs: &[(ProductId, ProductId)],
    partners: &[HabitRow],
) {
    let mut placed: Vec<ProductId> = Vec::new();
    for list in [&mut report.essentials, &mut report.extras] {
        let mut rows = Vec::with_capacity(list.len());
        for row in list.drain(..) {
            let id = row.product.id;
            rows.push(row);
            for partner in partners {
                let other = partner.product.id;
                if is_pair(pairs, id, other) && !placed.contains(&other) {
                    placed.push(other);
                    rows.push(partner.clone());
                }
            }
        }
        *list = rows;
    }
    report
        .remember
        .retain(|row| !placed.contains(&row.product.id));
}

/// Whether the person said "Yes" for the two products, in one direction or the other.
fn is_pair(pairs: &[(ProductId, ProductId)], one: ProductId, other: ProductId) -> bool {
    pairs.contains(&(one, other)) || pairs.contains(&(other, one))
}

/// Marks the rows of one list of the next order that are pairs: a row below the row of its
/// pair, and, where the program keeps the ticks, a row with no tick while a row of its pair
/// has one. The page keeps the ticks of the extras, so no row of them is marked as a row
/// whose pair is in the order.
fn mark_pairs(rows: &mut [OrderRowView], pairs: &[(ProductId, ProductId)], program_ticks: bool) {
    let pair = |one: i64, other: i64| match (ProductId::new(one), ProductId::new(other)) {
        (Ok(one), Ok(other)) => is_pair(pairs, one, other),
        _ => false,
    };
    let ticked: Vec<i64> = rows
        .iter()
        .filter(|row| row.left_out.is_none())
        .map(|row| row.product)
        .collect();
    // The first row of a pair can have more than one second row below it.
    let mut first: Option<i64> = None;
    for row in rows {
        row.pair_of = first.filter(|first| pair(*first, row.product));
        row.pair_ordered = program_ticks
            && row.left_out.is_some()
            && ticked.iter().any(|other| pair(*other, row.product));
        if row.pair_of.is_none() {
            first = Some(row.product);
        }
    }
}

/// One product of "Remember this?".
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct RememberRowView {
    /// The number of the product, which the page gives back for "I'm ready to order".
    pub product: i64,
    /// The name of the product, without its size.
    pub name: String,
    /// The size as the receipt printed it; `null` when it printed none.
    pub size: Option<String>,
    /// In how many orders of the whole history the product is.
    pub orders: usize,
    /// The day of the last purchase, `2023-10-14`.
    pub last_bought: String,
    /// The line of the row in "Your order" (ADR 0043): `1 x Whole Milk (1/2 gallon)`.
    pub line: String,
}

/// One item that the person added by hand.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct AdditionView {
    /// The number of the addition, which takes it off the list.
    pub id: i64,
    /// What the person typed.
    pub item: String,
    /// Why, as a person says it: `almost running out`.
    pub reason: String,
    /// The day it was added, `2026-12-02`.
    pub added_on: String,
    /// The line of the item in "Your order" (ADR 0043): `1 x miso`.
    pub line: String,
}

/// One habitual product that is left out as stocked.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct StockedView {
    /// The name of the product, without its size.
    pub name: String,
    /// The size as the receipt printed it; `null` when it printed none.
    pub size: Option<String>,
    /// The day until which the stock is expected to last, `2027-02-10`.
    pub until: String,
}

/// One reason that an addition can have.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct ReasonView {
    /// The stored text of the reason, which the page gives back: `running-low`.
    pub value: String,
    /// The reason as a person says it: `almost running out`.
    pub phrase: String,
}

/// The name of a product with its size, as a line of the copied list has it.
fn full_name(label: &ProductLabel) -> String {
    match &label.size_text {
        Some(size) => format!("{} ({size})", label.display_name),
        None => label.display_name.clone(),
    }
}

/// The usual quantity of a row as the screen shows it: `3`, or `2.63 lb`.
fn quantity_text(row: &HabitRow) -> String {
    // Without zeros at its end: 1.56 and not 1.560.
    let amount = row.recommendation.typical_quantity.as_decimal().normalize();
    match row.product.sold_by {
        SoldBy::Each => amount.to_string(),
        SoldBy::Weight => format!("{amount} lb"),
    }
}

/// The line of an order list for one ticked row, from the lists of the program.
fn order_line(report: &HabitReport, ticked: &TickedRow) -> Result<OrderLine, AppError> {
    let origin: ListOrigin = ticked.list.parse().map_err(|_| AppError::NoRow)?;
    let of_row = |rows: &[HabitRow]| -> Result<OrderLine, AppError> {
        let row = rows
            .iter()
            .find(|row| row.product.id.get() == ticked.key)
            .ok_or(AppError::NoRow)?;
        Ok(OrderLine::new(
            &full_name(&row.product),
            &quantity_text(row),
            Some(row.product.id),
            origin,
        )?)
    };
    match origin {
        ListOrigin::Essentials => of_row(&report.essentials),
        ListOrigin::Extras => of_row(&report.extras),
        ListOrigin::Remember => {
            let row = report
                .remember
                .iter()
                .find(|row| row.product.id.get() == ticked.key)
                .ok_or(AppError::NoRow)?;
            Ok(OrderLine::new(
                &full_name(&row.product),
                "1",
                Some(row.product.id),
                origin,
            )?)
        }
        ListOrigin::Additions => {
            let addition = report
                .additions
                .iter()
                .find(|addition| addition.id.get() == ticked.key)
                .ok_or(AppError::NoRow)?;
            Ok(OrderLine::new(
                addition.item.as_str(),
                "1",
                addition.product,
                origin,
            )?)
        }
    }
}

fn reason_view(reason: LeaveOutReason) -> ReasonView {
    ReasonView {
        value: reason.as_str().to_owned(),
        phrase: reason.phrase().to_owned(),
    }
}

impl OrderRowView {
    fn of(row: &HabitRow, why: &WhyState) -> Self {
        let ProductLabel {
            id,
            display_name,
            size_text,
            sold_by,
            ..
        } = &row.product;
        // Without zeros at its end: 1.56 and not 1.560.
        let amount = row.recommendation.typical_quantity.as_decimal().normalize();
        Self {
            pair_of: None,
            pair_ordered: false,
            line: line_of(&quantity_text(row), &full_name(&row.product)),
            product: id.get(),
            left_out: why.answer(*id).map(|answer| match answer {
                Answer::NoReasonGiven => LeftOutView {
                    value: None,
                    phrase: "no reason given".to_owned(),
                },
                Answer::Reason(reason) => LeftOutView {
                    value: Some(reason.as_str().to_owned()),
                    phrase: reason.phrase().to_owned(),
                },
            }),
            name: display_name.clone(),
            size: size_text.clone(),
            in_recent: row.recommendation.in_recent,
            last_bought: row.recommendation.last_bought.to_string(),
            quantity: match sold_by {
                SoldBy::Each => amount.to_string(),
                SoldBy::Weight => format!("{amount} lb"),
            },
        }
    }
}

impl RememberRowView {
    fn of(row: &ReminderRow) -> Self {
        Self {
            product: row.product.id.get(),
            name: row.product.display_name.clone(),
            size: row.product.size_text.clone(),
            orders: row.reminder.orders_with_product,
            last_bought: row.reminder.last_bought.to_string(),
            line: line_of("1", &full_name(&row.product)),
        }
    }
}

impl AdditionView {
    fn of(addition: &Addition) -> Self {
        Self {
            id: addition.id.get(),
            item: addition.item.as_str().to_owned(),
            reason: addition.reason.phrase().to_owned(),
            added_on: addition.added_on.to_string(),
            line: line_of("1", addition.item.as_str()),
        }
    }
}

impl NextOrderView {
    /// The view with the tabs of the screen; the open one names the grocer of the view.
    fn with_tabs(mut self, grocers: Vec<GrocerTabView>) -> Self {
        self.grocer = grocers
            .iter()
            .find(|tab| tab.open)
            .map(|tab| tab.label.clone())
            .unwrap_or_default();
        self.grocers = grocers;
        self
    }

    fn of(
        report: &HabitReport,
        why: &WhyState,
        sync: Option<SyncLineView>,
        order_list: Option<OrderListView>,
        waiting_orders: Vec<WaitingOrderView>,
        placed_question: Option<PlacedQuestionView>,
        differences: Vec<DifferencesView>,
    ) -> Self {
        let rows = |rows: &[HabitRow]| rows.iter().map(|row| OrderRowView::of(row, why)).collect();
        Self {
            grocers: Vec::new(),
            grocer: String::new(),
            as_of: report.as_of.to_string(),
            orders: report.orders,
            recent_orders: report
                .essentials
                .iter()
                .chain(&report.extras)
                .map(|row| row.recommendation.recent_orders)
                .next()
                .unwrap_or(0),
            essentials: rows(&report.essentials),
            extras: rows(&report.extras),
            remember: report.remember.iter().map(RememberRowView::of).collect(),
            additions: report.additions.iter().map(AdditionView::of).collect(),
            stocked: report
                .stocked
                .iter()
                .filter_map(|row| {
                    Some(StockedView {
                        name: row.product.display_name.clone(),
                        size: row.product.size_text.clone(),
                        until: row.recommendation.stocked_until?.to_string(),
                    })
                })
                .collect(),
            reasons: AddReason::ALL
                .iter()
                .map(|reason| ReasonView {
                    value: reason.as_str().to_owned(),
                    phrase: reason.phrase().to_owned(),
                })
                .collect(),
            order_list,
            waiting_orders,
            placed_question,
            differences,
            sync,
            leave_out_reasons: LeaveOutReason::ALL
                .iter()
                .copied()
                .map(reason_view)
                .collect(),
            away: why.away.map(|stored| AwayView {
                first: stored.days.first().to_string(),
                last: stored.days.last().map(|day| day.to_string()),
                today: stored.days.holds(why.as_of),
            }),
            covering: why.covering().map(reason_view),
        }
    }
}

/// The screen "What we eat out".
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct EatenView {
    /// How many dishes the orders have in all, drinks too.
    pub all_dishes: usize,
    /// How many of them are on five orders or more.
    pub on_five_orders_or_more: usize,
    /// How many drinks the list leaves out.
    pub drinks_left_out: usize,
    /// The dishes, the one on the most orders first.
    pub dishes: Vec<DishView>,
}

/// One dish of the screen "What we eat out".
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct DishView {
    /// The name of the dish.
    pub name: String,
    /// On how many orders it is.
    pub orders: usize,
    /// At how many restaurants.
    pub places: usize,
    /// The day of the latest order, `2026-10-03`.
    pub last: String,
    /// The median price of one, `$30.97`; `null` when no line has a price that divides.
    pub price: Option<String>,
    /// The options that it has on a half of its orders or more.
    pub usually: Vec<String>,
    /// The options that it has on a fifth of its orders or more.
    pub sometimes: Vec<String>,
    /// The title of the recipe that is kept for the dish; `null` when none is kept.
    pub recipe: Option<String>,
}

fn texts(options: &[OptionCount]) -> Vec<String> {
    options.iter().map(|option| option.text.clone()).collect()
}

impl DishView {
    fn of(dish: &Eaten, kept: &[KeptRecipe]) -> Self {
        // The orders print one dish in more than one way of capitals.
        let name = dish.name.to_lowercase();
        let kept = kept
            .iter()
            .find(|kept| kept.dish.as_str().to_lowercase() == name)
            .map(|kept| kept.title.clone());
        Self {
            name: dish.name.clone(),
            orders: dish.orders,
            places: dish.places,
            last: dish.last.to_string(),
            price: dish.price_of_one.map(|price| price.to_string()),
            usually: texts(&dish.usually),
            sometimes: texts(&dish.sometimes),
            recipe: kept,
        }
    }
}

impl App {
    /// Opens the database file at `database` for the window. The file and its folder are
    /// made when they are not there, and the pending migrations are applied: a person who
    /// starts the program for the first time gets an empty database and no question.
    ///
    /// # Errors
    ///
    /// - [`AppError::Folder`] when the folder of the file cannot be made.
    /// - [`AppError::Store`] when the file cannot be opened or made, is no database, or a
    ///   migration cannot be applied.
    pub async fn open(database: &Path) -> Result<Self, AppError> {
        if let Some(folder) = database.parent() {
            std::fs::create_dir_all(folder).map_err(AppError::Folder)?;
        }
        let store = SqliteStore::open(database).await?;
        Migrate::new(store.clone()).run().await?;
        Ok(Self {
            store,
            read: Arc::new(AtomicUsize::new(0)),
            importing: AtomicBool::new(false),
            folder: database
                .parent()
                .map_or_else(|| PathBuf::from("."), Path::to_path_buf),
            fetched_from: Mutex::new(None),
            opened_at: Mutex::new(None),
            grocer: Mutex::new(Grocer::FIRST),
            google: Endpoints::default(),
            https_only: true,
            pages: PageReader::Site(RecipeSite::new()),
            read_last: Mutex::new(None),
            reading: AtomicBool::new(false),
        })
    }

    /// For a test: the same program with a local server in the place of Google, over plain
    /// HTTP. The shell does not call it, so the window talks to the hosts of Google only.
    #[must_use]
    pub fn with_google_at(mut self, endpoints: Endpoints) -> Self {
        self.google = endpoints;
        self.https_only = false;
        self
    }

    /// For a test: the same program with a function in the place of the recipe pages of the
    /// web. The shell does not call it.
    #[must_use]
    pub fn with_recipe_pages(
        mut self,
        answer: fn(&PageAddress) -> Result<PageRecipe, PageError>,
    ) -> Self {
        self.pages = PageReader::Fixed(answer);
        self
    }

    /// Says that an import or a fetch runs now, until the value that it gives is dropped.
    fn begin(&self) -> Result<Importing<'_>, AppError> {
        if self.importing.swap(true, Ordering::AcqRel) {
            return Err(AppError::Busy);
        }
        self.read.store(0, Ordering::Relaxed);
        Ok(Importing(&self.importing))
    }

    /// Reads the mail of a Google Takeout export at `path`, a mailbox file, an archive or a
    /// folder of them, and reads the receipts in it: what `qm import` does, with the
    /// senders that the program knows. A mail that the store has is skipped, so a second
    /// import of the same export adds nothing, and an import after an answer about a shop
    /// reads the receipts of that shop.
    ///
    /// # Errors
    ///
    /// - [`AppError::Busy`] when an import runs already.
    /// - [`AppError::Import`] when the export cannot be read. The messages read before the
    ///   error stay stored.
    /// - [`AppError::Store`] when the store fails.
    pub async fn import_takeout(&self, path: &Path) -> Result<ImportView, AppError> {
        let _importing = self.begin()?;
        self.import_from(TakeoutExport::new(path), SyncKind::Takeout)
            .await
    }

    /// Stores the new mail of a source and reads the receipts in it: what an import and a
    /// fetch share. The caller holds the value of [`App::begin`].
    async fn import_from(
        &self,
        source: impl MailSource,
        kind: SyncKind,
    ) -> Result<ImportView, AppError> {
        let source = Counted {
            inner: source,
            read: Arc::clone(&self.read),
        };
        let reader = PlatformMail::new(ImportConfig::default().sender_platforms());
        // The pages of the receipts stay in memory from the import to the parse run and
        // are not stored (ADR 0021).
        let import = ImportMail::new(source, reader, self.store.clone())
            .keeping_pages_of(&[
                Platform::Freshdirect,
                Platform::Weee,
                Platform::Seamless,
                Platform::Grubhub,
                Platform::Toast,
                Platform::Square,
            ])
            .keeping_unsorted_pages_of(&[Platform::Seamless, Platform::Grubhub])
            .run()
            .await?;
        let groceries = ParsePending::new(self.store.clone(), Registry::default())
            .run(Platform::Freshdirect, &import.pages)
            .await?;
        // The receipts of Weee have a parser of their own (ADR 0041).
        let weee = ParsePending::new(self.store.clone(), WeeeReceipts)
            .run(Platform::Weee, &import.pages)
            .await?;
        let mut view = ImportView {
            read: import.read,
            new_messages: import.inserted,
            already_known: import.already_known,
            grocery_orders: groceries
                .parsed
                .saturating_add(groceries.partial)
                .saturating_add(weee.parsed)
                .saturating_add(weee.partial),
            grocery_unread: groceries
                .failed
                .saturating_add(groceries.unsupported)
                .saturating_add(weee.failed)
                .saturating_add(weee.unsupported),
            restaurant_orders: 0,
            restaurant_unread: 0,
            waiting_for_a_shop: 0,
            limit_reached: false,
        };
        let meals = ParseMeals::new(self.store.clone(), MealParsers);
        for platform in [
            Platform::Seamless,
            Platform::Grubhub,
            Platform::Toast,
            Platform::Square,
        ] {
            let report = meals.run(platform, &import.pages).await?;
            view.restaurant_orders = view
                .restaurant_orders
                .saturating_add(report.parsed)
                .saturating_add(report.partial);
            view.restaurant_unread = view
                .restaurant_unread
                .saturating_add(report.failed)
                .saturating_add(report.unsupported);
            view.waiting_for_a_shop = view
                .waiting_for_a_shop
                .saturating_add(report.waiting_for_a_choice);
        }
        // Each grocery order with no pairing gets the order list that waits for it, and the
        // two are compared (ADR 0039). The receipts are stored already, so a pairing that
        // fails does not make the import fail: the next import tries the same orders again.
        PairReceipts::new(self.store.clone()).run().await.ok();
        // The receipts are read up to now: the screen "Next order" counts the days from
        // this time (ADR 0039). The receipts are stored already, so a time that cannot be
        // stored does not make the import fail: the screen then counts from an older sync.
        self.store.record_sync(kind, Self::now()).await.ok();
        Ok(view)
    }

    /// The sign-in of the data folder; `None` when no file is there or the file holds an
    /// empty token, which is no sign-in.
    fn sign_in(&self) -> Result<Option<SecretString>, AppError> {
        match TokenFile::in_dir(&self.folder).load() {
            Ok(refresh) if refresh.expose_secret().is_empty() => Ok(None),
            Ok(refresh) => Ok(Some(refresh)),
            Err(GmailError::NoToken(_)) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// What the screen shows of the fetch from Gmail: whether an OAuth client and a sign-in
    /// are stored. It opens no connection.
    ///
    /// # Errors
    ///
    /// [`AppError::Gmail`] when the file of the OAuth client or of the sign-in is there and
    /// cannot be used.
    pub fn gmail(&self) -> Result<GmailView, AppError> {
        let client = ClientFile::in_dir(&self.folder).load()?;
        let signed_in = self.sign_in()?.is_some();
        Ok(GmailView {
            client_stored: client.is_some(),
            client_id: client.map(|client| client.client_id),
            signed_in,
        })
    }

    /// Stores the OAuth client that a person gave in the form, and gives the view again.
    /// `understood` is the box of the form: the program, and not only the page, refuses a
    /// client until the person marked it. The client secret is stored and never given back.
    ///
    /// # Errors
    ///
    /// - [`AppError::NotUnderstood`] when `understood` is false. Nothing is stored.
    /// - [`AppError::Gmail`] when one of the two texts has not the form of an OAuth client
    ///   of Google, and nothing is stored; or when the file cannot be written.
    pub fn gmail_save_client(
        &self,
        client_id: &str,
        client_secret: &str,
        understood: bool,
    ) -> Result<GmailView, AppError> {
        if !understood {
            return Err(AppError::NotUnderstood);
        }
        let client = Credentials::parse(client_id, client_secret)?;
        ClientFile::in_dir(&self.folder).save(&client)?;
        self.gmail()
    }

    /// Reads the new receipts from Gmail: what `qm fetch` does, with the senders that the
    /// program knows, for the mail received since a week before the newest stored message,
    /// at most 500 messages. It asks Google for nothing before an OAuth client that the
    /// person gave at their own risk and a sign-in are both found.
    ///
    /// # Errors
    ///
    /// - [`AppError::NoClient`] when no such OAuth client is stored.
    /// - [`AppError::NoSignIn`] when no sign-in is in the data folder.
    /// - [`AppError::Busy`] when an import or a fetch runs already.
    /// - [`AppError::Gmail`] when a file of the option cannot be used, the sign-in is no
    ///   longer valid, or Google does not answer the token refresh as needed.
    /// - [`AppError::Import`] when Gmail cannot be read. The messages read before the error
    ///   stay stored.
    /// - [`AppError::Store`] when the store fails.
    pub async fn gmail_fetch(&self) -> Result<ImportView, AppError> {
        self.fetch(false).await
    }

    /// Reads from Gmail again, from the moment from which the last fetch of this run of the
    /// program read: for the receipts of a shop that got the answer "food" after that
    /// fetch. A plain fetch would start a week before the newest stored message, which the
    /// last fetch moved, and would not get to them. Before a first fetch it is a plain
    /// fetch.
    ///
    /// # Errors
    ///
    /// As [`App::gmail_fetch`].
    pub async fn gmail_fetch_again(&self) -> Result<ImportView, AppError> {
        self.fetch(true).await
    }

    async fn fetch(&self, again: bool) -> Result<ImportView, AppError> {
        let client = ClientFile::in_dir(&self.folder)
            .load()?
            .ok_or(AppError::NoClient)?;
        let refresh = self.sign_in()?.ok_or(AppError::NoSignIn)?;
        let _importing = self.begin()?;
        let last = *self
            .fetched_from
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let after = match last {
            Some(after) if again => after,
            // A week of overlap costs a few known messages and covers a late delivery.
            // The time of a message is the Date header that its sender wrote: one in the
            // future must not move the search past today.
            Some(_) | None => self
                .store
                .newest_received_at()
                .await?
                .map(|newest| {
                    newest
                        .min(jiff::Timestamp::now())
                        .saturating_sub(jiff::SignedDuration::from_hours(7 * 24))
                })
                .transpose()
                .map_err(|_| GmailError::Answer {
                    what: "the message list",
                    reason: "the day of the newest stored message is out of range",
                })?,
        };
        let senders: Vec<String> = ImportConfig::default().fetched_senders();
        let agent = gmail::agent(self.https_only);
        // The HTTP client blocks; keep it off the executor (REAS-RUST-007).
        let access = {
            let (agent, google) = (agent.clone(), self.google.clone());
            tokio::task::spawn_blocking(move || {
                gmail::access_token(&agent, &google, &client, &refresh)
            })
            .await
            .map_err(|_| GmailError::Transport {
                what: "the token refresh",
                reason: "the call was stopped",
            })??
        };
        let source = GmailApi::new(
            agent,
            &self.google,
            access,
            gmail::search_query(&senders, after),
            FETCH_MAX,
        );
        let mut view = self.import_from(source, SyncKind::Gmail).await?;
        view.limit_reached = view.read >= FETCH_MAX;
        // Only a fetch that read is one to read again from: a fetch that failed moves
        // nothing.
        *self
            .fetched_from
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(after);
        Ok(view)
    }

    /// How many messages the import or the fetch that runs has read so far, or the last
    /// one read.
    pub fn import_progress(&self) -> usize {
        self.read.load(Ordering::Relaxed)
    }

    /// The shops of Square that the receipts name: those that wait for an answer, those
    /// that sell food, and how many sell none.
    ///
    /// # Errors
    ///
    /// [`AppError::Store`] when the store fails or holds a name that the domain refuses.
    pub async fn shops(&self) -> Result<ShopsView, AppError> {
        let known = self.store.known_shops(SHOPS_OF).await?;
        let names = |shops: &[MealName]| shops.iter().map(|s| s.as_str().to_owned()).collect();
        Ok(ShopsView {
            waiting: names(&known.waiting),
            food: names(&known.food),
            no_food: known.no_food,
        })
    }

    /// Stores the answer whether the shop `name` sells food, and gives the shops again. An
    /// answer of "no food" removes the name and the orders of the shop from the store.
    ///
    /// # Errors
    ///
    /// - [`AppError::NoShopName`] when `name` is empty or too long for a name.
    /// - [`AppError::Store`] when the store fails.
    pub async fn choose_shop(&self, name: &str, food: bool) -> Result<ShopsView, AppError> {
        let shop = MealName::parse(name).map_err(|_| AppError::NoShopName)?;
        self.store.choose(SHOPS_OF, &shop, food).await?;
        self.shops().await
    }

    /// The day of the clock of the computer: the day of the screen "Next order" and of an
    /// addition that a person makes now.
    pub fn today() -> jiff::civil::Date {
        jiff::ZonedDateTime::now().date()
    }

    /// The screen "Next order" as of a day: the essentials, 10 extras, 5 reminders, the
    /// additions and the stocked products, as `qm due` gives them. The reminders are a
    /// shuffle that the day fixes, so the list is the same all day and another the next.
    ///
    /// # Errors
    ///
    /// [`AppError::Store`] when the store fails or holds a row that the domain refuses.
    pub async fn next_order(&self, as_of: jiff::civil::Date) -> Result<NextOrderView, AppError> {
        self.next_order_of(self.grocer(), as_of, Self::now()).await
    }

    /// The screen "Next order" as of a day, with the time of the clock given: the question
    /// about an order list with no receipt counts its 24 hours from `now`. The window uses
    /// [`App::next_order`], which reads the clock.
    ///
    /// # Errors
    ///
    /// [`AppError::Store`] when the store fails or holds a row that the domain refuses.
    pub async fn next_order_at(
        &self,
        as_of: jiff::civil::Date,
        now: jiff::Timestamp,
    ) -> Result<NextOrderView, AppError> {
        self.next_order_of(self.grocer(), as_of, now).await
    }

    /// The screen "Next order" of one grocer. The grocer is read one time by the method
    /// that the page called and given to each part, so that a tab that is opened while a
    /// command runs does not mix two grocers in one answer.
    async fn next_order_of(
        &self,
        grocer: Grocer,
        as_of: jiff::civil::Date,
        now: jiff::Timestamp,
    ) -> Result<NextOrderView, AppError> {
        let report = self.habit_report(grocer, as_of).await?;
        let why = AskWhy::new(self.store.clone())
            .for_grocer(grocer)
            .state(as_of)
            .await?;
        let sync = self.sync_line(as_of).await?;
        let lists = ReadyToOrder::new(self.store.clone()).for_grocer(grocer);
        let holding = lists.holding().await?;
        let waiting = lists
            .waiting()
            .await?
            .iter()
            .map(|list| {
                let local = list
                    .saved_at
                    .to_zoned_datetime(jiff::tz::TimeZone::system());
                WaitingOrderView {
                    list: list.id.get(),
                    title: order_title(list),
                    sentence: waiting_sentence(list.grocer, local.datetime()),
                    lines: list.lines.iter().map(copied_line).collect(),
                }
            })
            .collect();
        // The oldest order list with no receipt after a sync: the person is asked about it.
        let last_sync = self.store.last_sync().await?;
        let placed_question = lists
            .waiting()
            .await?
            .iter()
            .find(|list| list.asks_if_placed(now, last_sync))
            .map(|list| PlacedQuestionView {
                list: list.id.get(),
                saved_on: list.saved_on.to_string(),
            });
        let mut differences = Vec::new();
        for open in self.store.open_differences(grocer).await? {
            // The whole list, for the modal "See the list" (ADR 0040).
            let list = self.store.order_list(open.list).await?;
            let close = self.close_products(grocer, &open).await?;
            differences.push(DifferencesView::of(&open, list.as_ref(), &report, &close));
        }
        let mut view = NextOrderView::of(
            &report,
            &why,
            sync,
            holding.as_ref().map(OrderListView::of),
            waiting,
            placed_question,
            differences,
        );
        let pairs = self.yes_pairs(grocer).await?;
        mark_pairs(&mut view.essentials, &pairs, true);
        mark_pairs(&mut view.extras, &pairs, false);
        Ok(view.with_tabs(self.tabs(grocer).await?))
    }

    /// The grocer whose tab is open.
    fn grocer(&self) -> Grocer {
        *self.grocer.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Opens the tab of a grocer (ADR 0041, R13 and R14): each method of the screens "Next
    /// order" and "What we eat at home" works on that grocer from now on. `grocer` is the
    /// key of a tab as the views give it: `freshdirect` or `weee`.
    ///
    /// # Errors
    ///
    /// [`AppError::NoGrocer`] when the text is no grocer; the open tab does not change.
    pub fn show_grocer(&self, grocer: &str) -> Result<(), AppError> {
        let grocer: Grocer = grocer.parse().map_err(|_| AppError::NoGrocer)?;
        *self.grocer.lock().unwrap_or_else(PoisonError::into_inner) = grocer;
        Ok(())
    }

    /// The tabs of the two screens: one for each grocer, with the mark of an order list
    /// that waits for its receipt.
    async fn tabs(&self, open: Grocer) -> Result<Vec<GrocerTabView>, AppError> {
        let mut tabs = Vec::new();
        for grocer in Grocer::ALL {
            // The same lists as the sentences of the screen: one that the person set
            // aside to change it does not wait.
            let waiting = !ReadyToOrder::new(self.store.clone())
                .for_grocer(*grocer)
                .waiting()
                .await?
                .is_empty();
            tabs.push(GrocerTabView {
                key: grocer.as_str().to_owned(),
                label: grocer_label(*grocer).to_owned(),
                open: *grocer == open,
                waiting,
            });
        }
        Ok(tabs)
    }

    /// The lists of the next order as of a day, by the habit rule.
    async fn habit_report(
        &self,
        grocer: Grocer,
        as_of: jiff::civil::Date,
    ) -> Result<HabitReport, AppError> {
        let options = HabitOptions {
            extras: EXTRAS,
            remember: REMINDERS,
            // The day as a number: the days since the first day of year 1, that day counted.
            seed: days_between(jiff::civil::date(1, 1, 1), as_of)
                .saturating_add(1)
                .unsigned_abs(),
        };
        // The habit rule does not read the settings of the gap rule.
        let due = Due::new(self.store.clone(), Thresholds::default()).for_grocer(grocer);
        let mut report = due.run_habit(options, as_of).await?;
        // The second product of a pair with a "Yes" is a row below the first (ADR 0042, R14).
        let pairs = self.yes_pairs(grocer).await?;
        if !pairs.is_empty() {
            let listed: Vec<ProductId> = report
                .essentials
                .iter()
                .chain(&report.extras)
                .map(|row| row.product.id)
                .collect();
            let wanted: Vec<ProductId> = pairs
                .iter()
                .flat_map(|(one, other)| [(*one, *other), (*other, *one)])
                .filter(|(first, second)| listed.contains(first) && !listed.contains(second))
                .map(|(_, second)| second)
                .collect();
            // Another size of a product of a list is in the row of that product already.
            let partners: Vec<HabitRow> = due
                .habit_rows_of(&wanted, as_of)
                .await?
                .into_iter()
                .filter(|partner| {
                    !report
                        .essentials
                        .iter()
                        .chain(&report.extras)
                        .any(|row| row.product.display_name == partner.product.display_name)
                })
                .collect();
            with_pair_rows(&mut report, &pairs, &partners);
        }
        Ok(report)
    }

    /// The pairs of products of a grocer whose latest answer is "Yes" (ADR 0042).
    async fn yes_pairs(&self, grocer: Grocer) -> Result<Vec<(ProductId, ProductId)>, AppError> {
        Ok(self
            .store
            .pair_answers(grocer)
            .await?
            .into_iter()
            .filter(|verdict| verdict.answer == PairAnswer::Yes)
            .map(|verdict| (verdict.one, verdict.other))
            .collect())
    }

    /// Refuses a change of the next order while an order list holds the screen (R3 of
    /// ADR 0039).
    async fn not_ordered(&self, grocer: Grocer) -> Result<(), AppError> {
        match ReadyToOrder::new(self.store.clone())
            .for_grocer(grocer)
            .holding()
            .await?
        {
            Some(_) => Err(AppError::Ordered),
            None => Ok(()),
        }
    }

    /// "I'm ready to order" (ADR 0039): stores the rows that the person ticked as an order
    /// list of `today`, and gives the screen again, which the list now holds. The page names
    /// each row by its list and its number; the text of a line is the one of the program.
    ///
    /// # Errors
    ///
    /// - [`AppError::Ordered`] when an order list holds the screen already.
    /// - [`AppError::NothingTicked`] when `ticked` is empty.
    /// - [`AppError::NoRow`] when a row is not in the lists of `today`. Nothing is stored.
    /// - [`AppError::NoLine`] when a row is no line of an order list. Nothing is stored.
    /// - [`AppError::Store`] when the store fails.
    pub async fn ready_to_order(
        &self,
        ticked: &[TickedRow],
        today: jiff::civil::Date,
    ) -> Result<NextOrderView, AppError> {
        let grocer = self.grocer();
        let report = self.habit_report(grocer, today).await?;
        // A row that the page names two times is one line.
        let mut rows: Vec<&TickedRow> = Vec::with_capacity(ticked.len());
        for row in ticked {
            if !rows.contains(&row) {
                rows.push(row);
            }
        }
        let lines = rows
            .into_iter()
            .map(|row| order_line(&report, row))
            .collect::<Result<Vec<_>, _>>()?;
        let list = NewOrderList::new(grocer, today, lines).map_err(|_| AppError::NothingTicked)?;
        ReadyToOrder::new(self.store.clone())
            .for_grocer(grocer)
            .save(&list)
            .await?
            .ok_or(AppError::Ordered)?;
        self.next_order_of(grocer, today, Self::now()).await
    }

    /// "Yes, it's still coming": the order of a list with no receipt was placed. The list
    /// keeps waiting, and the screen asks again only after a later sync (R17).
    ///
    /// # Errors
    ///
    /// - [`AppError::NoOrderList`] when `list` is no order list that waits.
    /// - [`AppError::Store`] when the store fails.
    pub async fn order_is_still_coming(
        &self,
        list: i64,
        today: jiff::civil::Date,
    ) -> Result<NextOrderView, AppError> {
        let grocer = self.grocer();
        let list = OrderListId::new(list).map_err(|_| AppError::NoOrderList)?;
        if !self.store.say_still_coming(list, Self::now()).await? {
            return Err(AppError::NoOrderList);
        }
        self.next_order_of(grocer, today, Self::now()).await
    }

    /// "No, I didn't order": the list is marked as not ordered, gets no receipt after
    /// that, and no longer holds the screen (R18). The list is kept.
    ///
    /// # Errors
    ///
    /// - [`AppError::NoOrderList`] when `list` is no order list that waits.
    /// - [`AppError::Store`] when the store fails.
    pub async fn order_was_not_placed(
        &self,
        list: i64,
        today: jiff::civil::Date,
    ) -> Result<NextOrderView, AppError> {
        let grocer = self.grocer();
        let id = OrderListId::new(list).map_err(|_| AppError::NoOrderList)?;
        let stored = self
            .store
            .order_list(id)
            .await?
            .ok_or(AppError::NoOrderList)?;
        let not_ordered = stored
            .state
            .not_ordered()
            .map_err(|_| AppError::NoOrderList)?;
        if !self.store.move_order_list(id, not_ordered).await? {
            return Err(AppError::NoOrderList);
        }
        self.next_order_of(grocer, today, Self::now()).await
    }

    /// The person answered for a line that was on an order list and not on its receipt:
    /// `forgot` or `shop-did-not-have-it`. An earlier answer of the line is kept.
    ///
    /// # Errors
    ///
    /// - [`AppError::NoOrderList`] when `list` is no number of an order list.
    /// - [`AppError::NoAnswer`] when `answer` is no answer, or the list has no such line
    ///   that was not bought. Nothing is stored.
    /// - [`AppError::Store`] when the store fails.
    pub async fn answer_not_bought(
        &self,
        list: i64,
        line_no: i64,
        answer: &str,
        today: jiff::civil::Date,
    ) -> Result<NextOrderView, AppError> {
        let grocer = self.grocer();
        let list = OrderListId::new(list).map_err(|_| AppError::NoOrderList)?;
        let answer: NotBoughtAnswer = answer.parse().map_err(|_| AppError::NoAnswer)?;
        if !self.store.answer_not_bought(list, line_no, answer).await? {
            return Err(AppError::NoAnswer);
        }
        self.next_order_of(grocer, today, Self::now()).await
    }

    /// The answer to "Did you buy A instead?" for a line that the receipt does not have
    /// (ADR 0042, R5 and R6): `yes` or `no`, for the purchase `product` of the same
    /// receipt. The answer is the answer of the pair of the two products.
    ///
    /// # Errors
    ///
    /// - [`AppError::NoOrderList`] when `list` is no number of an order list.
    /// - [`AppError::NoAnswer`] when `answer` is no answer, `product` is no purchase on no
    ///   line of that receipt, or the list has no such line. Nothing is stored.
    /// - [`AppError::Store`] when the store fails.
    pub async fn answer_bought_instead(
        &self,
        list: i64,
        line_no: i64,
        product: i64,
        answer: &str,
        today: jiff::civil::Date,
    ) -> Result<NextOrderView, AppError> {
        let answer: PairAnswer = answer.parse().map_err(|_| AppError::NoAnswer)?;
        self.answer_pair(list, line_no, product, answer, PairSource::Question, today)
            .await
    }

    /// A purchase of the list of "I bought something else" for a line that the receipt
    /// does not have (ADR 0042, R13): the same as a "Yes" for that purchase.
    ///
    /// # Errors
    ///
    /// The errors of [`App::answer_bought_instead`].
    pub async fn pick_bought_instead(
        &self,
        list: i64,
        line_no: i64,
        product: i64,
        today: jiff::civil::Date,
    ) -> Result<NextOrderView, AppError> {
        self.answer_pair(
            list,
            line_no,
            product,
            PairAnswer::Yes,
            PairSource::Picked,
            today,
        )
        .await
    }

    async fn answer_pair(
        &self,
        list: i64,
        line_no: i64,
        product: i64,
        answer: PairAnswer,
        source: PairSource,
        today: jiff::civil::Date,
    ) -> Result<NextOrderView, AppError> {
        let grocer = self.grocer();
        let list = OrderListId::new(list).map_err(|_| AppError::NoOrderList)?;
        let bought = ProductId::new(product).map_err(|_| AppError::NoAnswer)?;
        // The score of the two names goes into the store with the answer (R7).
        let wanted = self
            .store
            .open_differences(grocer)
            .await?
            .iter()
            .filter(|differences| differences.list == list)
            .flat_map(|differences| &differences.lines)
            .find(|line| line.line_no == line_no)
            .and_then(|line| line.product)
            .ok_or(AppError::NoAnswer)?;
        let names = self.store.named_products(&[wanted, bought]).await?;
        let (Some(one), Some(other)) = (
            names.iter().find(|named| named.id == wanted),
            names.iter().find(|named| named.id == bought),
        ) else {
            return Err(AppError::NoAnswer);
        };
        let closeness = self
            .word_weights(grocer)
            .await?
            .closeness(&one.name, &other.name);
        let stored = self
            .store
            .answer_pair(&NewPairAnswer {
                list,
                line_no,
                bought,
                answer,
                closeness,
                source,
            })
            .await?;
        if !stored {
            return Err(AppError::NoAnswer);
        }
        self.next_order_of(grocer, today, Self::now()).await
    }

    /// The weights of the words of the names of the products of a grocer (ADR 0042, R2).
    async fn word_weights(&self, grocer: Grocer) -> Result<WordWeights, AppError> {
        let labels = self.store.product_labels(grocer).await?;
        Ok(WordWeights::of_names(
            labels.iter().map(|label| label.display_name.as_str()),
        ))
    }

    /// The purchases on no line of one compared list, and the question of each line that
    /// has a product and neither an answer nor a purchase (ADR 0042, R1 to R4, R6, R9).
    async fn close_products(
        &self,
        grocer: Grocer,
        open: &OpenDifferences,
    ) -> Result<CloseProducts, AppError> {
        let unlisted = self.store.unlisted_of(open.list).await?;
        let asked: Vec<(i64, ProductId)> = open
            .lines
            .iter()
            .filter(|line| line.answer.is_none() && line.bought_instead.is_none())
            .filter_map(|line| Some((line.line_no, line.product?)))
            .collect();
        if unlisted.is_empty() || asked.is_empty() {
            return Ok(CloseProducts {
                unlisted,
                questions: Vec::new(),
            });
        }
        let free: Vec<NamedProduct> = unlisted
            .iter()
            .filter(|product| {
                !open
                    .lines
                    .iter()
                    .any(|line| line.bought_instead == Some(product.id))
            })
            .cloned()
            .collect();
        let ids: Vec<ProductId> = asked.iter().map(|(_, id)| *id).collect();
        let names = self.store.named_products(&ids).await?;
        // A line whose product the store does not name gets no question.
        let lines: Vec<(i64, NamedProduct)> = asked
            .iter()
            .filter_map(|(line_no, id)| {
                let named = names.iter().find(|named| named.id == *id)?;
                Some((*line_no, named.clone()))
            })
            .collect();
        let wanted: Vec<NamedProduct> = lines.iter().map(|(_, named)| named.clone()).collect();
        // A "No" is for the pair, whichever of the two products was on the list.
        let refused: Vec<(ProductId, ProductId)> = self
            .store
            .pair_answers(grocer)
            .await?
            .into_iter()
            .filter(|verdict| verdict.answer == PairAnswer::No)
            .flat_map(|verdict| [(verdict.one, verdict.other), (verdict.other, verdict.one)])
            .collect();
        let weights = self.word_weights(grocer).await?;
        let questions = close::questions(&wanted, &free, &weights, &refused)
            .into_iter()
            .zip(&lines)
            .filter_map(|(question, (line_no, _))| Some((*line_no, question?.bought)))
            .collect();
        Ok(CloseProducts {
            unlisted,
            questions,
        })
    }

    /// "Add to next order" for a line that was not bought: the text of the line becomes an
    /// addition. The program adds nothing by itself (R26).
    ///
    /// # Errors
    ///
    /// - [`AppError::NoOrderList`] when the list has no such line on the screen.
    /// - [`AppError::Ordered`] when an order list holds the screen.
    /// - [`AppError::NoItem`] when the text of the line is no item of an addition.
    /// - [`AppError::Store`] when the store fails.
    pub async fn add_not_bought_to_next_order(
        &self,
        list: i64,
        line_no: i64,
        today: jiff::civil::Date,
    ) -> Result<NextOrderView, AppError> {
        let grocer = self.grocer();
        let open = self.store.open_differences(grocer).await?;
        let text = open
            .iter()
            .filter(|differences| differences.list.get() == list)
            .flat_map(|differences| &differences.lines)
            // A line that was bought as another item is not added.
            .find(|line| line.line_no == line_no && line.bought_instead.is_none())
            .and_then(|line| item_of_line(&line.text))
            .ok_or(AppError::NoOrderList)?;
        // The item ran out or never came: the reason of an addition that says so.
        self.add_to_next_order(text.as_str(), AddReason::OutOfStock.as_str(), today)
            .await
    }

    /// "Done with this order": the lines of a compared list that were not bought are put
    /// away, and the screen shows them no more. The answers are kept.
    ///
    /// # Errors
    ///
    /// - [`AppError::NoOrderList`] when `list` has no lines on the screen.
    /// - [`AppError::Store`] when the store fails.
    pub async fn done_with_order(
        &self,
        list: i64,
        today: jiff::civil::Date,
    ) -> Result<NextOrderView, AppError> {
        let grocer = self.grocer();
        let list = OrderListId::new(list).map_err(|_| AppError::NoOrderList)?;
        if !self.store.finish_differences(list).await? {
            return Err(AppError::NoOrderList);
        }
        self.next_order_of(grocer, today, Self::now()).await
    }

    /// "Change what I ordered": the order is not placed yet. The order list no longer holds
    /// the screen, and the next list that the person stores takes its place. The list is
    /// kept.
    ///
    /// # Errors
    ///
    /// - [`AppError::NothingOrdered`] when no order list holds the screen.
    /// - [`AppError::Store`] when the store fails.
    pub async fn change_what_i_ordered(
        &self,
        today: jiff::civil::Date,
    ) -> Result<NextOrderView, AppError> {
        self.set_aside(SetAside::Changing, today).await
    }

    /// "Start another order": the order list keeps waiting for its receipt and no longer
    /// holds the screen, which is for a new list.
    ///
    /// # Errors
    ///
    /// - [`AppError::NothingOrdered`] when no order list holds the screen.
    /// - [`AppError::Store`] when the store fails.
    pub async fn start_another_order(
        &self,
        today: jiff::civil::Date,
    ) -> Result<NextOrderView, AppError> {
        self.set_aside(SetAside::Another, today).await
    }

    async fn set_aside(
        &self,
        why: SetAside,
        today: jiff::civil::Date,
    ) -> Result<NextOrderView, AppError> {
        let grocer = self.grocer();
        if !ReadyToOrder::new(self.store.clone())
            .for_grocer(grocer)
            .set_aside(why)
            .await?
        {
            return Err(AppError::NothingOrdered);
        }
        self.next_order_of(grocer, today, Self::now()).await
    }

    /// The time of the clock of the computer, for [`App::window_opened`].
    pub fn now() -> jiff::Timestamp {
        jiff::Timestamp::now()
    }

    /// The window was opened at `now` (ADR 0039). The time is stored, and the screen "Next
    /// order" counts the days from the opening before this one. The shell calls it one
    /// time, when the window opens.
    ///
    /// # Errors
    ///
    /// [`AppError::Store`] when the store fails.
    pub async fn window_opened(&self, now: jiff::Timestamp) -> Result<(), AppError> {
        self.store.record_opening(now).await?;
        *self
            .opened_at
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(now);
        Ok(())
    }

    /// What the screen says about the last opening and the last sync as of `today`; `None`
    /// when a sync ended today. A time is a day in the time zone of the computer.
    async fn sync_line(&self, today: jiff::civil::Date) -> Result<Option<SyncLineView>, AppError> {
        let local_day =
            |time: jiff::Timestamp| time.to_zoned_datetime(jiff::tz::TimeZone::system()).date();
        let this_opening = *self
            .opened_at
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let before = this_opening.unwrap_or_else(Self::now);
        let opened = self.store.last_opening_before(before).await?;
        let read = self.store.last_sync().await?;
        let Some(line) = SyncLine::of(opened.map(local_day), read.map(local_day), today) else {
            return Ok(None);
        };
        // A view of Gmail that cannot be read is no reason to fail the screen: the control
        // then shows the steps of the export.
        let can_fetch = self
            .gmail()
            .is_ok_and(|gmail| gmail.client_stored && gmail.signed_in);
        Ok(Some(SyncLineView {
            opened_days_ago: line.opened_days_ago,
            read_days_ago: line.read_days_ago,
            can_fetch,
        }))
    }

    /// The person took the tick off a suggested product of the next order (ADR 0038). The
    /// event is stored at once, and the screen is given again: the row has "no reason
    /// given" until the person chooses a reason, or the reason that covers the order.
    ///
    /// # Errors
    ///
    /// - [`AppError::NoProduct`] when `product` is no number of a product.
    /// - [`AppError::Store`] when the store fails, such as for a product that it does not
    ///   hold.
    pub async fn leave_out_of_next_order(
        &self,
        product: i64,
        today: jiff::civil::Date,
    ) -> Result<NextOrderView, AppError> {
        let grocer = self.grocer();
        let product = ProductId::new(product).map_err(|_| AppError::NoProduct)?;
        self.not_ordered(grocer).await?;
        AskWhy::new(self.store.clone())
            .for_grocer(grocer)
            .tick_off(product, today)
            .await?;
        self.next_order_of(grocer, today, Self::now()).await
    }

    /// The person chose a reason for a product that they left out. `reason` is the stored
    /// text of a reason, which the screen got from the program.
    ///
    /// # Errors
    ///
    /// - [`AppError::NoProduct`] when `product` is no number of a product.
    /// - [`AppError::NoLeaveOutReason`] when `reason` is no reason. Nothing is stored.
    /// - [`AppError::Store`] when the store fails.
    pub async fn say_why_left_out(
        &self,
        product: i64,
        reason: &str,
        today: jiff::civil::Date,
    ) -> Result<NextOrderView, AppError> {
        let grocer = self.grocer();
        let product = ProductId::new(product).map_err(|_| AppError::NoProduct)?;
        let reason: LeaveOutReason = reason.parse().map_err(|_| AppError::NoLeaveOutReason)?;
        AskWhy::new(self.store.clone())
            .for_grocer(grocer)
            .say_why(product, reason, today)
            .await?;
        self.next_order_of(grocer, today, Self::now()).await
    }

    /// The person put the tick back on a product: its answers for the next order no longer
    /// count, and each stays in the store.
    ///
    /// # Errors
    ///
    /// - [`AppError::NoProduct`] when `product` is no number of a product.
    /// - [`AppError::Store`] when the store fails.
    pub async fn put_back_on_next_order(
        &self,
        product: i64,
        today: jiff::civil::Date,
    ) -> Result<NextOrderView, AppError> {
        let grocer = self.grocer();
        let product = ProductId::new(product).map_err(|_| AppError::NoProduct)?;
        self.not_ordered(grocer).await?;
        AskWhy::new(self.store.clone())
            .for_grocer(grocer)
            .tick_back(product, today)
            .await?;
        self.next_order_of(grocer, today, Self::now()).await
    }

    /// The person gave the days on which the household is away: `first` and `last` as
    /// `2026-12-20`, and no `last` for "until I say that I am back". Days away that are
    /// not over yet are changed.
    ///
    /// # Errors
    ///
    /// - [`AppError::NoDay`] when a text is no day. Nothing is stored.
    /// - [`AppError::NoDaysAway`] when the last day is before the first. Nothing is stored.
    /// - [`AppError::Store`] when the store fails.
    pub async fn set_days_away(
        &self,
        first: &str,
        last: Option<&str>,
        today: jiff::civil::Date,
    ) -> Result<NextOrderView, AppError> {
        let grocer = self.grocer();
        let day = |text: &str| {
            text.parse::<jiff::civil::Date>()
                .map_err(|_| AppError::NoDay)
        };
        let days = DaysAway::new(day(first)?, last.map(day).transpose()?)?;
        AskWhy::new(self.store.clone())
            .for_grocer(grocer)
            .go_away(days, today)
            .await?;
        self.next_order_of(grocer, today, Self::now()).await
    }

    /// The person said that they are back: the days away end on the day before `today`.
    /// With no days away that hold `today`, nothing changes.
    ///
    /// # Errors
    ///
    /// [`AppError::Store`] when the store fails.
    pub async fn back_from_away(
        &self,
        today: jiff::civil::Date,
    ) -> Result<NextOrderView, AppError> {
        let grocer = self.grocer();
        AskWhy::new(self.store.clone())
            .for_grocer(grocer)
            .come_back(today)
            .await?;
        self.next_order_of(grocer, today, Self::now()).await
    }

    /// Adds an item to the next order by hand, with its reason (ADR 0011), and gives the
    /// screen again. `reason` is the stored text of a reason, which the screen got from
    /// the program. `today` is the day of the addition and of the screen.
    ///
    /// # Errors
    ///
    /// - [`AppError::NoItem`] when `item` is empty, too long, or holds a line break or a
    ///   control character. Nothing is added.
    /// - [`AppError::NoReason`] when `reason` is no reason. Nothing is added.
    /// - [`AppError::Store`] when the store fails.
    pub async fn add_to_next_order(
        &self,
        item: &str,
        reason: &str,
        today: jiff::civil::Date,
    ) -> Result<NextOrderView, AppError> {
        let grocer = self.grocer();
        let item = ItemText::parse(item)?;
        let reason: AddReason = reason.parse().map_err(|_| AppError::NoReason)?;
        self.not_ordered(grocer).await?;
        ManageList::new(self.store.clone())
            .for_grocer(grocer)
            .add(item, reason, today)
            .await?;
        self.next_order_of(grocer, today, Self::now()).await
    }

    /// Takes an addition off the next order, and gives the screen again as of `today`.
    ///
    /// # Errors
    ///
    /// - [`AppError::NoAddition`] when no addition has the number `id`.
    /// - [`AppError::Store`] when the store fails.
    pub async fn drop_from_next_order(
        &self,
        id: i64,
        today: jiff::civil::Date,
    ) -> Result<NextOrderView, AppError> {
        let grocer = self.grocer();
        let id = AdditionId::new(id).map_err(|_| AppError::NoAddition)?;
        self.not_ordered(grocer).await?;
        if !ManageList::new(self.store.clone())
            .for_grocer(grocer)
            .drop(id)
            .await?
        {
            return Err(AppError::NoAddition);
        }
        self.next_order_of(grocer, today, Self::now()).await
    }

    /// A kept recipe as the screen shows it, with its basket (ADR 0030, ADR 0031): the
    /// things to buy after the home swaps, each with the product that the household bought
    /// last, the pantry, and what the things cost at home and the dish ordered.
    async fn kept_view(
        &self,
        kept: &KeptRecipe,
        next_order: &NextOrderLines,
    ) -> Result<KeptView, AppError> {
        let recipe = kept.as_recipe();
        let baskets = FillBasket::new(self.store.clone())
            // A kept recipe needs no other recipe: the book has nothing to give.
            .baskets(&[&recipe], &RecipeBook::default())
            .await?;
        let basket = baskets.into_iter().next();
        let thing = |line: &crate::domain::basket::Line| {
            // The line of the recipe that the thing is from: its item is what the recipe
            // says, which a home swap can change into the thing to buy.
            let says = line.recipe_says.as_deref().unwrap_or(&line.want);
            let of_the_recipe = recipe
                .ingredients
                .iter()
                .find(|ingredient| ingredient.item == says)
                .map(|ingredient| ingredient.amount.clone())
                .unwrap_or_default();
            // The addition says how much when the line is about the thing to buy and is
            // one that the next order takes; else it is the name of the thing.
            let add = [of_the_recipe.as_str(), line.want.as_str()]
                .into_iter()
                .filter(|_| line.recipe_says.is_none())
                .chain([line.want.as_str()])
                .find(|text| ItemText::parse(text).is_ok())
                .map(str::to_owned);
            let in_order = next_order.line_for(&line.want, add.as_deref());
            ThingView {
                thing: line.want.clone(),
                line: of_the_recipe,
                recipe_says: line.recipe_says.clone(),
                addition: in_order.as_ref().and_then(|line| line.addition),
                essential: in_order.as_ref().is_some_and(|line| line.essential),
                in_next_order: in_order.map(|line| line.line),
                add,
                bought: line.bought.as_ref().map(|bought| BoughtView {
                    product: bought.shown.clone(),
                    last: bought.last.to_string(),
                    price: bought.price.to_string(),
                }),
            }
        };
        Ok(KeptView {
            title: kept.title.clone(),
            address: kept.address.as_str().to_owned(),
            makes: kept.makes.clone(),
            lines: kept.lines.iter().map(|line| line.text.clone()).collect(),
            to_buy: basket
                .iter()
                .flat_map(|basket| basket.to_buy.iter().map(thing))
                .collect(),
            pantry: basket
                .as_ref()
                .map(|basket| basket.pantry.clone())
                .unwrap_or_default(),
            at_home: basket
                .as_ref()
                .map(|basket| basket.at_home)
                .filter(|cost| cost.priced > 0)
                .map(|cost| HomeCostView {
                    sum: cost.sum.to_string(),
                    priced: cost.priced,
                    things: cost.things,
                }),
            ordered: basket
                .and_then(|basket| basket.ordered)
                .map(|ordered| OrderedView {
                    dish: ordered.dish,
                    price: ordered.price_of_one.to_string(),
                    orders: ordered.orders,
                }),
        })
    }

    /// The lines of the next order that a thing of a recipe is compared with: the
    /// essentials, each with its size, and what the person added. The extras and the
    /// reminders are proposals, and are not in the order until the person adds them.
    async fn lines_of_the_next_order(
        &self,
        today: jiff::civil::Date,
    ) -> Result<NextOrderLines, AppError> {
        let order = self
            .next_order_of(Grocer::FIRST, today, Self::now())
            .await?;
        Ok(NextOrderLines {
            additions: order
                .additions
                .into_iter()
                .map(|addition| (addition.id, addition.item))
                .collect(),
            essentials: order
                .essentials
                .into_iter()
                .map(|row| match row.size {
                    Some(size) => format!("{} ({size})", row.name),
                    None => row.name,
                })
                .collect(),
        })
    }

    /// The screen "Recipes": the `top` dishes that are ordered most, without the drinks,
    /// each with words to search with and its kept recipe. `today` is the day of the next
    /// order that the things of a recipe are compared with.
    ///
    /// # Errors
    ///
    /// [`AppError::Store`] when the store fails or holds a row that the domain refuses.
    pub async fn recipes(
        &self,
        top: usize,
        today: jiff::civil::Date,
    ) -> Result<RecipesView, AppError> {
        let next_order = self.lines_of_the_next_order(today).await?;
        let report = WhatWeEat::new(self.store.clone())
            .report(EatenOptions { top, drinks: false })
            .await?;
        let kept = self.store.all_kept().await?;
        let mut dishes = Vec::with_capacity(report.dishes.len());
        for dish in &report.dishes {
            let name = dish.name.to_lowercase();
            let mut search = vec![format!("{name} recipe")];
            if let Some(option) = dish.usually.first() {
                search.push(format!("{name} {} recipe", option.text.to_lowercase()));
            }
            // The orders print one dish in more than one way of capitals, and the screen
            // shows the way that is printed most: the recipe is found whatever the capitals.
            let kept = match kept
                .iter()
                .find(|kept| kept.dish.as_str().to_lowercase() == name)
            {
                Some(kept) => Some(self.kept_view(kept, &next_order).await?),
                None => None,
            };
            dishes.push(RecipeDishView {
                name: dish.name.clone(),
                orders: dish.orders,
                places: dish.places,
                price: dish.price_of_one.map(|price| price.to_string()),
                last: dish.last.to_string(),
                search,
                kept,
            });
        }
        Ok(RecipesView { dishes })
    }

    /// Reads the recipe of the page at an address that the person pasted for a dish, and
    /// gives it with what looks wrong about it. Nothing is stored: the program holds the
    /// recipe until the person keeps it or reads another page.
    ///
    /// # Errors
    ///
    /// - [`AppError::Recipe`] when `dish` is no name of a dish, the text is no address of a
    ///   page that the program reads, or the page cannot be read or holds no recipe.
    /// - [`AppError::Reading`] when a page is read already. No page is asked for.
    pub async fn read_recipe(&self, dish: &str, address: &str) -> Result<ReadView, AppError> {
        let dish = DishName::parse(dish).map_err(RecipeError::from)?;
        if self.reading.swap(true, Ordering::AcqRel) {
            return Err(AppError::Reading);
        }
        // The same guard as for an import: the flag falls when the read ends, also with an
        // error.
        let _reading = Importing(&self.reading);
        let (address, recipe) = Recipes::new(self.pages.clone(), self.store.clone())
            .read(address)
            .await?;
        let view = ReadView {
            title: recipe.title.clone(),
            makes: recipe.makes.clone(),
            lines: recipe.lines.iter().map(|line| line.text.clone()).collect(),
            doubts: doubts(&dish, &recipe)
                .iter()
                .map(|doubt| doubt_text(doubt, dish.as_str(), &recipe.title))
                .collect(),
        };
        *self
            .read_last
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some((dish, address, recipe));
        Ok(view)
    }

    /// Keeps the recipe that was read last for this dish, on the day `today`, and gives it
    /// as the screen shows a kept recipe. A recipe that the dish had is replaced.
    ///
    /// # Errors
    ///
    /// - [`AppError::NothingRead`] when no recipe was read for this dish. Nothing is stored.
    /// - [`AppError::Recipe`] when `dish` is no name of a dish, or the store fails.
    /// - [`AppError::Store`] when the store fails while the basket of the recipe is read;
    ///   the recipe is kept then.
    pub async fn keep_recipe(
        &self,
        dish: &str,
        today: jiff::civil::Date,
    ) -> Result<KeptView, AppError> {
        let wanted = DishName::parse(dish).map_err(RecipeError::from)?;
        let read = {
            let mut read_last = self
                .read_last
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            match read_last.take() {
                Some((of, address, recipe)) if of == wanted => (address, recipe),
                other => {
                    *read_last = other;
                    return Err(AppError::NothingRead);
                }
            }
        };
        let kept = Recipes::new(self.pages.clone(), self.store.clone())
            .keep(dish, read.0.clone(), read.1.clone(), today)
            .await;
        match kept {
            Ok((kept, _first)) => {
                let next_order = self.lines_of_the_next_order(today).await?;
                self.kept_view(&kept, &next_order).await
            }
            Err(error) => {
                // Nothing was kept: the recipe waits for another try, unless a page was
                // read in between.
                self.read_last
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .get_or_insert((wanted, read.0, read.1));
                Err(error.into())
            }
        }
    }

    /// The screen "What we eat at home": each product of the grocery orders, the one on
    /// the most orders first. A product that the person added to the next order by its
    /// name has the number and the reason of that addition. `today` is the day of the
    /// next order.
    ///
    /// # Errors
    ///
    /// [`AppError::Store`] when the store fails or holds a row that the domain refuses.
    pub async fn groceries(&self, today: jiff::civil::Date) -> Result<GroceriesView, AppError> {
        let grocer = self.grocer();
        let list = WhatWeBuy::new(self.store.clone())
            .for_grocer(grocer)
            .list()
            .await?;
        let order = self.next_order_of(grocer, today, Self::now()).await?;
        Ok(GroceriesView {
            grocers: order.grocers,
            grocer: order.grocer,
            orders: list.orders,
            products: list
                .products
                .into_iter()
                .map(|product| {
                    // The store keeps an addition with one space between its words.
                    let item = ItemText::parse(&product.shown).ok();
                    let added = item.as_ref().and_then(|item| {
                        // The newest addition of two with the same words, as the screen
                        // takes after a tick.
                        order
                            .additions
                            .iter()
                            .rev()
                            .find(|addition| addition.item == item.as_str())
                    });
                    GroceryView {
                        addable: item.is_some(),
                        addition: added.map(|addition| addition.id),
                        reason: added.map(|addition| addition.reason.clone()),
                        name: product.shown,
                        orders: product.orders,
                        last: product.last.to_string(),
                        price: product.price.to_string(),
                    }
                })
                .collect(),
            reasons: order.reasons,
        })
    }

    /// The screen "What we eat out": the `top` dishes that are ordered most, without the
    /// drinks unless `drinks` is set.
    ///
    /// # Errors
    ///
    /// [`AppError::Store`] when the store fails or holds a line that the domain refuses.
    pub async fn eaten(&self, top: usize, drinks: bool) -> Result<EatenView, AppError> {
        let report = WhatWeEat::new(self.store.clone())
            .report(EatenOptions { top, drinks })
            .await?;
        let kept = self.store.all_kept().await?;
        Ok(EatenView {
            all_dishes: report.all_dishes,
            on_five_orders_or_more: report.on_five_orders_or_more,
            drinks_left_out: report.drinks_left_out,
            dishes: report
                .dishes
                .iter()
                .map(|dish| DishView::of(dish, &kept))
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use jiff::civil::date;
    use rust_decimal::Decimal;

    use super::*;
    use crate::domain::ids::ProductId;
    use crate::domain::money::{Money, Quantity};
    use crate::domain::recommend::{HabitRecommendation, Reminder};

    fn label(id: i64, name: &str, size: Option<&str>, sold_by: SoldBy) -> ProductLabel {
        ProductLabel {
            id: ProductId::new(id).expect("an id"),
            display_name: name.to_owned(),
            size_text: size.map(str::to_owned),
            sold_by,
            department: None,
            latest_raw_name: name.to_owned(),
        }
    }

    fn row(
        product: ProductLabel,
        in_recent: usize,
        recent_orders: usize,
        quantity: &str,
        stocked_until: Option<jiff::civil::Date>,
    ) -> HabitRow {
        HabitRow {
            recommendation: HabitRecommendation {
                product: product.id,
                in_recent,
                recent_orders,
                in_long: 30,
                long_orders: 50,
                last_bought: date(2026, 11, 23),
                typical_quantity: Quantity::new(Decimal::from_str(quantity).expect("a decimal"))
                    .expect("a quantity"),
                last_price: Money::from_cents(499),
                stocked_until,
            },
            product,
        }
    }

    #[test]
    fn a_thing_is_in_the_next_order_by_the_words_of_its_tick_or_by_its_kind() {
        let order = NextOrderLines {
            additions: vec![
                (7, "4 garlic cloves, minced".to_owned()),
                (8, "1 (14-ounce) can coconut milk".to_owned()),
                (9, "oat milk".to_owned()),
            ],
            essentials: vec![
                "Organic Large Brown Eggs (12 Count)".to_owned(),
                "Whole Milk (1 gal)".to_owned(),
            ],
        };
        let found = |want: &str, add: Option<&str>| {
            order
                .line_for(want, add)
                .map(|found| (found.line, found.addition, found.essential))
        };
        // The addition with the words of the tick is the thing, with its number, also
        // where the kind test reads another kind in it: the last word of the line is
        // `clove`. The words of the tick can have more spaces.
        assert_eq!(
            found("garlic", Some("4  garlic cloves,  minced")),
            Some(("4 garlic cloves, minced".to_owned(), Some(7), false))
        );
        // Another addition is the thing by the item rule or by its kind. The person made
        // it for a reason of their own: it has no number, so the recipe cannot take it off.
        assert_eq!(
            found("coconut milk", Some("2 cups coconut milk")),
            Some(("1 (14-ounce) can coconut milk".to_owned(), None, false))
        );
        assert_eq!(
            found("milk", Some("1 cup milk")),
            Some(("oat milk".to_owned(), None, false))
        );
        // An essential is the thing by its kind, after the additions, and is marked.
        assert_eq!(
            found("egg", Some("2 eggs, beaten")),
            Some(("Organic Large Brown Eggs (12 Count)".to_owned(), None, true))
        );
        // A thing that no line is.
        assert_eq!(found("ginger", Some("1 teaspoon ginger")), None);
        assert_eq!(found("ginger", None), None);
    }

    #[test]
    fn the_second_product_of_a_pair_is_a_row_below_the_first_and_asks_no_why_alone() {
        let id = |n| ProductId::new(n).expect("an id");
        let name = |n, text| label(n, text, None, SoldBy::Each);
        let mut report = HabitReport {
            as_of: date(2026, 12, 2),
            orders: 40,
            essentials: vec![row(name(1, "Maple Sausage"), 16, 20, "2", None)],
            extras: vec![
                row(name(2, "Wild Tomatoes"), 7, 20, "1", None),
                row(name(3, "Butter"), 6, 20, "1", None),
            ],
            remember: vec![ReminderRow {
                product: name(5, "Campari Tomatoes"),
                reminder: Reminder {
                    product: id(5),
                    orders_with_product: 2,
                    last_bought: date(2026, 10, 14),
                    last_price: Money::from_cents(399),
                },
            }],
            seed: 9,
            additions: Vec::new(),
            stocked: Vec::new(),
        };
        // Sausage 1 and 4 are a pair, stored the other way round; tomatoes 2 are a pair
        // with 5 and with 8; 6 is the partner of no row of a list.
        let pairs = [
            (id(4), id(1)),
            (id(2), id(5)),
            (id(8), id(2)),
            (id(6), id(7)),
        ];
        let partners = [
            row(name(4, "Organic Maple Sausage"), 1, 20, "1", None),
            row(name(5, "Campari Tomatoes"), 2, 20, "1", None),
            row(name(6, "Paper Towels"), 1, 20, "1", None),
            row(name(8, "Grape Tomatoes"), 1, 20, "1", None),
        ];
        with_pair_rows(&mut report, &pairs, &partners);
        let ids = |rows: &[HabitRow]| rows.iter().map(|r| r.product.id.get()).collect::<Vec<_>>();
        assert_eq!(ids(&report.essentials), [1, 4]);
        assert_eq!(ids(&report.extras), [2, 5, 8, 3]);
        // The product that is a row now is no reminder.
        assert!(report.remember.is_empty());

        // The rows as the screen has them: the second one names the first, and no other
        // row names one.
        let why = WhyState::empty(report.as_of);
        let mut rows: Vec<OrderRowView> = report
            .extras
            .iter()
            .map(|row| OrderRowView::of(row, &why))
            .collect();
        mark_pairs(&mut rows, &pairs, true);
        // Each second row names the first row of its pair, also the one that is not
        // directly below it.
        assert_eq!(
            rows.iter()
                .map(|r| (r.pair_of, r.pair_ordered))
                .collect::<Vec<_>>(),
            [
                (None, false),
                (Some(2), false),
                (Some(2), false),
                (None, false)
            ]
        );
        // The tick of one of the pair is off and another one has its tick: no "Why?". A
        // row of no pair asks as before.
        let off = || {
            Some(LeftOutView {
                value: None,
                phrase: "no reason given".to_owned(),
            })
        };
        rows[1].left_out = off();
        rows[3].left_out = off();
        mark_pairs(&mut rows, &pairs, true);
        assert_eq!(
            rows.iter().map(|r| r.pair_ordered).collect::<Vec<_>>(),
            [false, true, false, false]
        );
        // Where the page keeps the ticks, the program marks no row so.
        mark_pairs(&mut rows, &pairs, false);
        assert!(rows.iter().all(|r| !r.pair_ordered));
        // With each tick of the pair off, each row asks.
        rows[0].left_out = off();
        rows[2].left_out = off();
        mark_pairs(&mut rows, &pairs, true);
        assert!(rows.iter().all(|r| !r.pair_ordered));
    }

    #[test]
    fn the_screen_of_the_next_order_has_each_list_of_the_report_as_a_person_reads_it() {
        let milk = label(1, "Whole Milk", Some("1/2 gallon"), SoldBy::Each);
        let chops = label(2, "Pork Chop", None, SoldBy::Weight);
        let seaweed = label(3, "Seaweed Snack", Some("24 pk"), SoldBy::Each);
        let salsa = label(4, "Chunky Salsa", Some("15.5 oz"), SoldBy::Each);
        let report = HabitReport {
            as_of: date(2026, 12, 2),
            orders: 512,
            // No essentials: the number of the latest orders comes from the extras then.
            essentials: Vec::new(),
            extras: vec![
                row(milk, 16, 20, "3.000", None),
                row(chops, 7, 20, "2.630", None),
            ],
            remember: vec![ReminderRow {
                product: salsa,
                reminder: Reminder {
                    product: ProductId::new(4).expect("an id"),
                    orders_with_product: 22,
                    last_bought: date(2023, 10, 14),
                    last_price: Money::from_cents(399),
                },
            }],
            seed: 9,
            additions: Vec::new(),
            stocked: vec![
                row(seaweed, 5, 20, "1", Some(date(2027, 2, 10))),
                // A row of the stocked list without a day is not a stock, and is left out.
                row(label(5, "No Day", None, SoldBy::Each), 5, 20, "1", None),
            ],
        };
        assert_eq!(
            serde_json::to_value(NextOrderView::of(
                &report,
                &WhyState::empty(report.as_of),
                None,
                None,
                Vec::new(),
                None,
                Vec::new()
            ))
            .expect("json"),
            serde_json::json!({
                "as_of": "2026-12-02",
                "orders": 512,
                "recent_orders": 20,
                "essentials": [],
                "extras": [
                    { "product": 1, "name": "Whole Milk", "size": "1/2 gallon", "in_recent": 16,
                      "line": "3 x Whole Milk (1/2 gallon)",
                      "last_bought": "2026-11-23", "quantity": "3", "left_out": null,
                      "pair_of": null, "pair_ordered": false },
                    { "product": 2, "name": "Pork Chop", "size": null, "in_recent": 7,
                      "line": "2.63 lb x Pork Chop",
                      "last_bought": "2026-11-23", "quantity": "2.63 lb", "left_out": null,
                      "pair_of": null, "pair_ordered": false },
                ],
                "remember": [
                    { "product": 4, "name": "Chunky Salsa", "size": "15.5 oz", "orders": 22,
                      "line": "1 x Chunky Salsa (15.5 oz)",
                      "last_bought": "2023-10-14" },
                ],
                "grocers": [],
                "grocer": "",
                "additions": [],
                "stocked": [
                    { "name": "Seaweed Snack", "size": "24 pk", "until": "2027-02-10" },
                ],
                "reasons": [
                    { "value": "out-of-stock", "phrase": "ran out, need to replace" },
                    { "value": "running-low", "phrase": "almost running out" },
                    { "value": "recipe", "phrase": "making a recipe" },
                    { "value": "new-food", "phrase": "new food to try" },
                    { "value": "repeat-favorite", "phrase": "repeat favorite" },
                ],
                "order_list": null,
                "waiting_orders": [],
                "placed_question": null,
                "differences": [],
                "sync": null,
                "leave_out_reasons": [
                    { "value": "still-have-it", "phrase": "We still have it" },
                    { "value": "bought-elsewhere", "phrase": "Bought it somewhere else" },
                    { "value": "plenty-to-eat", "phrase": "We have plenty to eat right now" },
                    { "value": "away", "phrase": "We're away" },
                    { "value": "out-of-season", "phrase": "Out of season" },
                    { "value": "stopped-buying", "phrase": "We stopped buying it" },
                    { "value": "make-it-ourselves", "phrase": "We make it ourselves" },
                    { "value": "wrong-product", "phrase": "It's the wrong product" },
                    { "value": "not-this-time", "phrase": "Not this time" },
                ],
                "away": null,
                "covering": null,
            })
        );
        // With essentials, their number of the latest orders is the one of the screen.
        let with_essentials = HabitReport {
            essentials: vec![row(label(6, "Eggs", None, SoldBy::Each), 6, 12, "2", None)],
            ..report
        };
        assert_eq!(
            NextOrderView::of(
                &with_essentials,
                &WhyState::empty(with_essentials.as_of),
                None,
                None,
                Vec::new(),
                None,
                Vec::new()
            )
            .recent_orders,
            12
        );
    }

    #[test]
    fn the_sentence_of_a_waiting_order_has_the_day_and_the_hour_of_a_clock_of_12_hours() {
        let at = |hour, minute| jiff::civil::date(2026, 12, 25).at(hour, minute, 0, 0);
        assert_eq!(
            waiting_sentence(Grocer::FIRST, at(15, 0)),
            "Your FreshDirect order on 12/25/2026 at 3 PM is waiting for a receipt"
        );
        assert_eq!(
            waiting_sentence(Grocer::FIRST, at(9, 5)),
            "Your FreshDirect order on 12/25/2026 at 9:05 AM is waiting for a receipt"
        );
        // Midnight and noon are 12, and a day and a month of one digit have one digit.
        assert!(waiting_sentence(Grocer::FIRST, at(0, 0)).contains(" at 12 AM "));
        assert!(waiting_sentence(Grocer::FIRST, at(12, 30)).contains(" at 12:30 PM "));
        assert!(
            waiting_sentence(Grocer::Weee, jiff::civil::date(2027, 1, 2).at(23, 59, 0, 0))
                .starts_with("Your Weee order on 1/2/2027 at 11:59 PM ")
        );
    }

    #[tokio::test]
    async fn the_window_talks_to_the_hosts_of_google_over_https_unless_a_test_says_another() {
        let folder = tempfile::tempdir().expect("a folder");
        let app = App::open(&folder.path().join("qm.sqlite"))
            .await
            .expect("open");
        assert!(app.https_only);
        assert_eq!(app.google, Endpoints::default());
        assert_eq!(app.google.token, "https://oauth2.googleapis.com/token");
        assert_eq!(app.google.api, "https://gmail.googleapis.com");
        assert_eq!(app.folder, folder.path());

        let local = Endpoints {
            authorize: "http://127.0.0.1:1/authorize".to_owned(),
            token: "http://127.0.0.1:1/token".to_owned(),
            api: "http://127.0.0.1:1".to_owned(),
        };
        let app = app.with_google_at(local.clone());
        assert!(!app.https_only);
        assert_eq!(app.google, local);
    }
}
