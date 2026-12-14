//! Stored labels and runtime states as enums (REAS-RUST-001, REAS-STATE-001).
//!
//! `text_enum!` gives a label its stored text, `FromStr`, `Display` and `ALL`, so a check
//! constraint in a migration and the Rust enum list the same values. A lifecycle is one enum
//! with a function per legal transition, never a set of Boolean flags.

use thiserror::Error;

/// A stored text that matches no variant of the enum it was read into.
#[derive(Debug, Error, PartialEq, Eq)]
#[error("{text:?} is not a {name}")]
pub struct UnknownText {
    /// The name of the Rust enum that the text was read into, such as `ParseState`.
    pub name: &'static str,
    /// The text that was read, whole. It matches no stored text of that enum.
    pub text: String,
}

macro_rules! text_enum {
    (
        $(#[$doc:meta])*
        $name:ident { $($(#[$variant_doc:meta])* $variant:ident => $text:literal),+ $(,)? }
    ) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum $name {
            $($(#[$variant_doc])* $variant),+
        }

        impl $name {
            /// Every variant, in declaration order; the list a check constraint must admit.
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            /// The text stored in PostgreSQL.
            pub fn as_str(self) -> &'static str {
                match self {
                    $($name::$variant => $text),+
                }
            }
        }

        impl std::str::FromStr for $name {
            type Err = UnknownText;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                match text {
                    $($text => Ok($name::$variant),)+
                    other => Err(UnknownText { name: stringify!($name), text: other.to_owned() }),
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

text_enum!(
    /// Where a message came from: the grocer, or one of the restaurant platforms whose receipts
    /// the import stores (ADR 0007). A new source adds a value, not a table.
    Platform {
        /// FreshDirect, the grocer. The only platform whose receipts a parser reads.
        Freshdirect => "freshdirect",
        /// Seamless, a restaurant platform. Its mail is stored and not parsed yet.
        Seamless => "seamless",
        /// Grubhub, a restaurant platform. Its mail is stored and not parsed yet.
        Grubhub => "grubhub",
        /// Toast, a restaurant platform. Its mail is stored and not parsed yet.
        Toast => "toast",
        /// Square, a restaurant platform. Its mail is stored and not parsed yet.
        Square => "square",
        /// Clover, a restaurant platform. Its mail is stored and not parsed yet.
        Clover => "clover",
        /// DoorDash, a restaurant platform. Its mail is stored and not parsed yet.
        Doordash => "doordash",
        /// Weee, the second grocer (ADR 0041). A parser of its own reads its order mail.
        Weee => "weee",
    }
);

impl Platform {
    /// The grocer whose mail the platform sends; `None` for a restaurant platform.
    #[must_use]
    pub const fn grocer(self) -> Option<Grocer> {
        match self {
            Self::Freshdirect => Some(Grocer::Freshdirect),
            Self::Weee => Some(Grocer::Weee),
            Self::Seamless
            | Self::Grubhub
            | Self::Toast
            | Self::Square
            | Self::Clover
            | Self::Doordash => None,
        }
    }
}

text_enum!(
    /// Which of a platform's mails this is. `Unknown` is stored, never skipped.
    MessageKind {
        /// The mail that confirms that an order was placed.
        Placed => "placed",
        /// The mail that says that a placed order changed.
        Updated => "updated",
        /// The receipt of an order. The parse step reads this kind only.
        Receipt => "receipt",
        /// Any other mail of the platform, such as an offer: the subject matched no rule.
        Unknown => "unknown",
    }
);

text_enum!(
    /// How a raw message's key was made.
    KeyKind {
        /// The key is the `Message-ID` header of the mail.
        MessageId => "message_id",
        /// The key is the SHA-256 of the raw bytes: the `Message-ID` header is missing, is
        /// empty, or carries a configured name, mail address, address line or phone number.
        Sha256 => "sha256",
    }
);

text_enum!(
    /// The lifecycle of a raw message. `Fetched` is the only start state; the four others are
    /// outcomes of a parse attempt and can be reached again by a reparse.
    ParseState {
        /// The message is stored, and no parser ran over it yet.
        Fetched => "fetched",
        /// The last attempt stored an order, and the order reconciled.
        Parsed => "parsed",
        /// The last attempt stored an order that did not reconcile.
        Partial => "partial",
        /// The last attempt stored no order: the message has no stored HTML body, or the
        /// parser that recognized the layout could not read the receipt, or the amounts of the
        /// receipt cannot be added.
        Failed => "failed",
        /// The last attempt stored no order: no parser recognized the layout.
        Unsupported => "unsupported",
    }
);

text_enum!(
    /// The result of one parser run over one message, as `parse_attempts.outcome` stores it.
    ParseOutcome {
        /// The parser read the receipt, and its amounts reconciled.
        Ok => "ok",
        /// The parser read the receipt, and at least one check of the amounts did not hold.
        Partial => "partial",
        /// No receipt was read: the message has no stored HTML body, or the parser that
        /// recognized the layout returned an error, or the amounts of the receipt that it read
        /// cannot be added.
        Failed => "failed",
        /// No receipt was read: no parser recognized the layout.
        Unsupported => "unsupported",
    }
);

text_enum!(
    /// Whether Gmail recorded a DKIM pass for the sender of the receipt an order came from.
    /// A receipt without one is parsed all the same; its order carries the tag (ADR 0008).
    SenderCheck {
        /// The receipt has a DKIM pass.
        Verified => "verified",
        /// No DKIM pass was recorded for the receipt.
        NonVerified => "non-verified",
    }
);

impl SenderCheck {
    /// The tag of an order, from the `dkim_pass` of the receipt it came from. `false` gives
    /// `NonVerified`: it says that no pass was recorded, not why.
    pub fn from_dkim_pass(passed: bool) -> Self {
        if passed {
            SenderCheck::Verified
        } else {
            SenderCheck::NonVerified
        }
    }
}

text_enum!(
    /// How an alias came to point at its product.
    AliasSource {
        /// The parse step made the alias from a line of a receipt.
        Auto => "auto",
        /// A person pointed the alias at its product. No command writes this value yet.
        Manual => "manual",
    }
);

text_enum!(
    /// Whether a product is priced by the piece or by weight.
    SoldBy {
        /// By the piece: the line that made the product has no weight, and its unit price, when
        /// it has one, is for one piece.
        Each => "each",
        /// By weight: the line that made the product has a weight, or its unit price is for one
        /// pound.
        Weight => "weight",
    }
);

text_enum!(
    /// Why the user adds an item to the next order by hand (ADR 0011). `OutOfStock` is the
    /// user's own stock: none is left at home. `RunningLow`: some is left, not for long.
    AddReason {
        /// None is left at home.
        OutOfStock => "out-of-stock",
        /// Some is left at home, not for long.
        RunningLow => "running-low",
        /// A recipe needs the item.
        Recipe => "recipe",
        /// A food that the user wants to try.
        NewFood => "new-food",
        /// A favorite that the user wants again.
        RepeatFavorite => "repeat-favorite",
    }
);

impl AddReason {
    /// The reason as a person says it, for a prompt and a list.
    pub fn phrase(self) -> &'static str {
        match self {
            AddReason::OutOfStock => "ran out, need to replace",
            AddReason::RunningLow => "almost running out",
            AddReason::Recipe => "making a recipe",
            AddReason::NewFood => "new food to try",
            AddReason::RepeatFavorite => "repeat favorite",
        }
    }
}

text_enum!(
    /// Why a person takes the tick off a product that the program suggested for the next
    /// order (ADR 0038). Each reason says a different thing about the habit of the product.
    LeaveOutReason {
        /// Some is left at home: the last purchase lasted at least until this day.
        StillHaveIt => "still-have-it",
        /// The household ran out and bought the product in a shop whose receipts the program
        /// does not read: the last purchase lasted at most until this day.
        BoughtElsewhere => "bought-elsewhere",
        /// The household has food for some days, such as a cooked dish. About the household,
        /// not about the product.
        PlentyToEat => "plenty-to-eat",
        /// The household is not at home. About the household, not about the product.
        Away => "away",
        /// The time of the year ended the purchases of the product; they come back.
        OutOfSeason => "out-of-season",
        /// The habit ended. Also the answer when another product took its place.
        StoppedBuying => "stopped-buying",
        /// The habit of the shop product ended: the household makes the food from ingredients.
        MakeItOurselves => "make-it-ourselves",
        /// The program has the product wrong: its name, its size or a merge.
        WrongProduct => "wrong-product",
        /// Each case that no other reason names. It says nothing about the habit.
        NotThisTime => "not-this-time",
    }
);

impl LeaveOutReason {
    /// The reason as the screen offers it.
    pub fn phrase(self) -> &'static str {
        match self {
            LeaveOutReason::StillHaveIt => "We still have it",
            LeaveOutReason::BoughtElsewhere => "Bought it somewhere else",
            LeaveOutReason::PlentyToEat => "We have plenty to eat right now",
            LeaveOutReason::Away => "We're away",
            LeaveOutReason::OutOfSeason => "Out of season",
            LeaveOutReason::StoppedBuying => "We stopped buying it",
            LeaveOutReason::MakeItOurselves => "We make it ourselves",
            LeaveOutReason::WrongProduct => "It's the wrong product",
            LeaveOutReason::NotThisTime => "Not this time",
        }
    }
}

text_enum!(
    /// One event of the question "Why?" (ADR 0038). Each event is stored, and none is deleted.
    LeaveOutEventKind {
        /// The person took the tick off the product.
        TickOff => "tick-off",
        /// The person chose a reason.
        Reason => "reason",
        /// The person put the tick back: the earlier events of the product for this order
        /// do not count.
        TickBack => "tick-back",
    }
);

text_enum!(
    /// The lifecycle of an order list (ADR 0039). `Waiting` is the only start state, and each
    /// other state is an end: a list is compared with one receipt at most.
    OrderListState {
        /// The person said "I'm ready to order", and no receipt was compared with the list yet.
        Waiting => "waiting",
        /// A receipt was compared with the list.
        Received => "received",
        /// The person said that the order was not placed. No receipt gets the list.
        NotOrdered => "not-ordered",
        /// The person changed the list before the order was placed; a later list has its place.
        Replaced => "replaced",
    }
);

/// An order list that does not wait was asked to leave the state `Waiting` (REAS-STATE-001).
/// Holds the state that the list is in.
#[derive(Debug, Error, PartialEq, Eq)]
#[error("only an order list that waits can change; this one is {0}")]
pub struct NotWaiting(pub OrderListState);

impl OrderListState {
    fn leave_waiting(self, to: OrderListState) -> Result<OrderListState, NotWaiting> {
        match self {
            OrderListState::Waiting => Ok(to),
            OrderListState::Received | OrderListState::NotOrdered | OrderListState::Replaced => {
                Err(NotWaiting(self))
            }
        }
    }

    /// A receipt was compared with the list.
    ///
    /// # Errors
    ///
    /// [`NotWaiting`] when the list does not wait.
    pub fn receive(self) -> Result<OrderListState, NotWaiting> {
        self.leave_waiting(OrderListState::Received)
    }

    /// The person said that the order was not placed.
    ///
    /// # Errors
    ///
    /// [`NotWaiting`] when the list does not wait.
    pub fn not_ordered(self) -> Result<OrderListState, NotWaiting> {
        self.leave_waiting(OrderListState::NotOrdered)
    }

    /// The person stored a later list in the place of this one.
    ///
    /// # Errors
    ///
    /// [`NotWaiting`] when the list does not wait.
    pub fn replace(self) -> Result<OrderListState, NotWaiting> {
        self.leave_waiting(OrderListState::Replaced)
    }
}

text_enum!(
    /// A shop whose receipts give grocery orders (ADR 0041). Each grocery order, product,
    /// addition and order list belongs to one grocer, and a next order reads the things of
    /// one grocer only. A restaurant platform is no grocer.
    Grocer {
        /// FreshDirect. Each thing of before the second grocer is of FreshDirect.
        Freshdirect => "freshdirect",
        /// Weee, the second grocer.
        Weee => "weee",
    }
);

impl Grocer {
    /// The grocer of each thing of before ADR 0041, and the one that a use case reads when
    /// its caller names no other: the commands, and each screen until it has a tab for each
    /// grocer.
    pub const FIRST: Grocer = Grocer::Freshdirect;
}

text_enum!(
    /// Why an order list that waits no longer holds the screen "Next order" (ADR 0039).
    SetAside {
        /// The person used "Change what I ordered": the order is not placed yet, and the
        /// next list that is stored takes the place of this one.
        Changing => "changing",
        /// The person used "Start another order": this list keeps waiting for its receipt.
        Another => "another",
    }
);

text_enum!(
    /// The list of the screen "Next order" that a line of an order list was ticked in.
    ListOrigin {
        /// A product in at least a quarter of the latest orders.
        Essentials => "essentials",
        /// One of the next most habitual products.
        Extras => "extras",
        /// A product of "Remember this?".
        Remember => "remember",
        /// An item that the person added by hand.
        Additions => "additions",
    }
);

text_enum!(
    /// How a receipt has a line of an order list (ADR 0039). A line that the receipt does not
    /// have has none of these.
    BoughtBy {
        /// The receipt has a purchase of the product of the line.
        Product => "product",
        /// The receipt has a product with the same name and another size.
        AnotherSize => "another-size",
        /// The line has no product, and its words name a line of the receipt.
        Words => "words",
    }
);

text_enum!(
    /// What the person answers for a line that the receipt does not have. The program takes
    /// it that the person wanted the item.
    NotBoughtAnswer {
        /// The person forgot the item when they placed the order.
        Forgot => "forgot",
        /// The shop did not have the item.
        ShopDidNotHaveIt => "shop-did-not-have-it",
    }
);

text_enum!(
    /// What the person answers to "Did you buy A instead?" (ADR 0042). The answer is for the
    /// pair of the two products.
    PairAnswer {
        /// The purchase was bought in place of the product of the line.
        Yes => "yes",
        /// The purchase was not bought in place of it. The pair is not asked about again.
        No => "no",
    }
);

text_enum!(
    /// Where an answer about a pair of products came from.
    PairSource {
        /// The program asked about the pair, and the person answered.
        Question => "question",
        /// The person named the purchase in the list of "I bought something else".
        Picked => "picked",
    }
);

text_enum!(
    /// How the program read new receipts: a sync ended.
    SyncKind {
        /// An import of a Takeout export.
        Takeout => "takeout",
        /// A fetch from Gmail.
        Gmail => "gmail",
    }
);

/// A transition the current state does not permit (REAS-STATE-001).
#[derive(Debug, Error, PartialEq, Eq)]
pub enum TransitionError {
    /// A first parse was asked of a message that already has the outcome of an attempt. Holds
    /// the state the message is in.
    #[error("a first parse needs a fetched message; this one is {0}")]
    NotFetched(ParseState),
    /// A reparse was asked of a message that no parser ran over yet. Holds the state the
    /// message is in, which is `Fetched`.
    #[error("a reparse needs a message that was parsed before; this one is {0}")]
    NeverParsed(ParseState),
}

impl ParseOutcome {
    /// The state a message is in after an attempt with this outcome.
    pub fn into_state(self) -> ParseState {
        match self {
            ParseOutcome::Ok => ParseState::Parsed,
            ParseOutcome::Partial => ParseState::Partial,
            ParseOutcome::Failed => ParseState::Failed,
            ParseOutcome::Unsupported => ParseState::Unsupported,
        }
    }
}

impl ParseState {
    /// The first attempt over a message. Legal from `Fetched` only.
    ///
    /// # Errors
    ///
    /// [`TransitionError::NotFetched`] when the state is `Parsed`, `Partial`, `Failed` or
    /// `Unsupported`.
    pub fn first_parse(self, outcome: ParseOutcome) -> Result<ParseState, TransitionError> {
        match self {
            ParseState::Fetched => Ok(outcome.into_state()),
            ParseState::Parsed
            | ParseState::Partial
            | ParseState::Failed
            | ParseState::Unsupported => Err(TransitionError::NotFetched(self)),
        }
    }

    /// A later attempt with a newer parser. Legal from every outcome state, never from `Fetched`.
    ///
    /// # Errors
    ///
    /// [`TransitionError::NeverParsed`] when the state is `Fetched`.
    pub fn reparse(self, outcome: ParseOutcome) -> Result<ParseState, TransitionError> {
        match self {
            ParseState::Fetched => Err(TransitionError::NeverParsed(self)),
            ParseState::Parsed
            | ParseState::Partial
            | ParseState::Failed
            | ParseState::Unsupported => Ok(outcome.into_state()),
        }
    }

    /// Whether an order may exist for a message in this state.
    pub fn has_order(self) -> bool {
        match self {
            ParseState::Parsed | ParseState::Partial => true,
            ParseState::Fetched | ParseState::Failed | ParseState::Unsupported => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! assert_round_trip {
        ($name:ident) => {
            for variant in $name::ALL {
                let text = variant.as_str();
                assert_eq!(text.parse::<$name>(), Ok(*variant), "{text}");
                assert_eq!(variant.to_string(), text);
            }
            assert_eq!(
                "bogus".parse::<$name>(),
                Err(UnknownText {
                    name: stringify!($name),
                    text: "bogus".to_owned()
                })
            );
        };
    }

    #[test]
    fn every_label_round_trips_through_its_text() {
        assert_round_trip!(Platform);
        assert_round_trip!(MessageKind);
        assert_round_trip!(KeyKind);
        assert_round_trip!(ParseState);
        assert_round_trip!(ParseOutcome);
        assert_round_trip!(AliasSource);
        assert_round_trip!(SenderCheck);
        assert_eq!(SenderCheck::from_dkim_pass(false).as_str(), "non-verified");
        assert_round_trip!(SoldBy);
        assert_round_trip!(AddReason);
    }

    #[test]
    fn a_first_parse_leaves_fetched_and_only_fetched() {
        assert_eq!(
            ParseState::Fetched.first_parse(ParseOutcome::Ok),
            Ok(ParseState::Parsed)
        );
        assert_eq!(
            ParseState::Fetched.first_parse(ParseOutcome::Partial),
            Ok(ParseState::Partial)
        );
        assert_eq!(
            ParseState::Parsed.first_parse(ParseOutcome::Ok),
            Err(TransitionError::NotFetched(ParseState::Parsed))
        );
    }

    #[test]
    fn a_reparse_needs_an_earlier_attempt() {
        assert_eq!(
            ParseState::Failed.reparse(ParseOutcome::Ok),
            Ok(ParseState::Parsed)
        );
        assert_eq!(
            ParseState::Parsed.reparse(ParseOutcome::Unsupported),
            Ok(ParseState::Unsupported)
        );
        assert_eq!(
            ParseState::Fetched.reparse(ParseOutcome::Ok),
            Err(TransitionError::NeverParsed(ParseState::Fetched))
        );
    }

    #[test]
    fn only_parsed_and_partial_messages_carry_an_order() {
        assert!(ParseState::Parsed.has_order());
        assert!(ParseState::Partial.has_order());
        assert!(!ParseState::Fetched.has_order());
        assert!(!ParseState::Failed.has_order());
        assert!(!ParseState::Unsupported.has_order());
    }
}
