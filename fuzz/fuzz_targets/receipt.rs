//! Fuzz target for the receipt parsers (REAS-TEST-003): `Registry::parse`, which reads the
//! HTML body of a receipt of FreshDirect, `WeeeReceipts`, which reads the one of Weee, and
//! the checks of the domain that read their results; and
//! `page_outline`, which reads the same page for `qm outline`.

#![no_main]

use libfuzzer_sys::fuzz_target;
use qrtrmastr::adapters::receipts::outline::{LINES_MAX, page_outline};
use qrtrmastr::adapters::receipts::registry::Registry;
use qrtrmastr::adapters::receipts::seamless;
use qrtrmastr::adapters::receipts::square;
use qrtrmastr::adapters::receipts::toast;
use qrtrmastr::adapters::receipts::weee::WeeeReceipts;
use qrtrmastr::application::ports::MealAttempt;
use qrtrmastr::domain::meal::NAME_MAX_BYTES;
use qrtrmastr::application::ports::{ParseAttempt, ReceiptParsing};
use qrtrmastr::domain::identity::{normalize, normalize_for};
use qrtrmastr::domain::ids::OrderNumber;
use qrtrmastr::domain::states::Grocer;
use qrtrmastr::domain::money::MoneyError;
use qrtrmastr::domain::outline::{CELL_MAX_CHARS, KEPT_WORDS};
use qrtrmastr::domain::receipt::reconcile;

thread_local! {
    // The registry holds its parsers behind a pointer that is not shared between threads.
    static REGISTRY: Registry = Registry::default();
}

/// Property of an outline: it holds no digit and no letter of the page. A character is `a`,
/// `A`, `9`, `?`, a space or a sign of ASCII, or it is in a kept word. A word is a kept word,
/// or the start of one at the end of a cell that was cut, or is made of `a` and `A` only.
fn check_outline(html: &str) {
    let is_kept = |word: &str| KEPT_WORDS.contains(&word.to_lowercase().as_str());
    let outline = page_outline(html);
    assert!(outline.len() <= LINES_MAX);
    for line in &outline {
        for cell in &line.cells {
            let length = cell.text.chars().count();
            assert!(length <= CELL_MAX_CHARS);
            assert!(
                cell.text
                    .chars()
                    .all(|c| c.is_ascii_alphabetic() || c == '9' || c == '?' || c == ' '
                        || c.is_ascii_punctuation()),
                "a character of the page is in the outline"
            );
            let words: Vec<&str> = cell
                .text
                .split(|c: char| !c.is_ascii_alphabetic())
                .filter(|word| !word.is_empty())
                .collect();
            for (place, word) in words.iter().enumerate() {
                let masked = word.chars().all(|c| c == 'a' || c == 'A');
                let cut = length == CELL_MAX_CHARS
                    && place + 1 == words.len()
                    && cell.text.ends_with(word)
                    && KEPT_WORDS
                        .iter()
                        .any(|kept| kept.starts_with(&word.to_lowercase()));
                assert!(masked || is_kept(word) || cut, "a word of the page is in the outline");
            }
            // The pattern holds kept words, `a`, `9`, four signs and spaces.
            for word in cell.pattern.split(|c: char| !c.is_ascii_alphabetic()) {
                assert!(word.is_empty() || word == "a" || is_kept(word));
            }
            assert!(
                cell.pattern
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || "9$:#% ".contains(c)),
                "a sign of the page is in the pattern"
            );
        }
    }
}

/// Properties of the parser of a restaurant receipt: one page gives one result; a failure
/// says what failed; a receipt has dishes, numbered from 1 without a gap, each with a name
/// that the store holds, and its sum is a result or the typed error of a sum out of range.
fn check_meal(html: &str, parse_page: fn(&str) -> MealAttempt) {
    let attempt = parse_page(html);
    assert_eq!(attempt, parse_page(html));
    match attempt {
        MealAttempt::Unsupported => {}
        MealAttempt::Failed { error, .. } => assert!(!error.is_empty()),
        MealAttempt::Parsed { receipt, .. } => {
            assert!(!receipt.dishes.is_empty());
            for (expected, dish) in (1..).zip(&receipt.dishes) {
                assert_eq!(dish.line_no, expected);
                for text in [Some(dish.name.as_str()), dish.detail.as_deref()]
                    .into_iter()
                    .flatten()
                {
                    assert!(!text.is_empty() && text.len() <= NAME_MAX_BYTES);
                    assert!(!text.chars().any(char::is_control), "dish {expected}");
                }
            }
            assert!(!receipt.restaurant.as_str().chars().any(char::is_control));
            match receipt.dishes_sum_to_subtotal() {
                Ok(_) | Err(MoneyError::Overflow) => {}
                Err(error) => panic!("the amounts of a parsed receipt: {error}"),
            }
        }
    }
}

/// Properties of the parser of the order mail of Weee, which reads the same page.
fn check_weee(html: &str) {
    let attempt = WeeeReceipts.parse(html);
    // Property: one text gives one result.
    assert_eq!(attempt, WeeeReceipts.parse(html));
    match attempt {
        ParseAttempt::Unsupported => {}
        // Property: a failure says what failed.
        ParseAttempt::Failed { error, .. } => assert!(!error.is_empty()),
        ParseAttempt::Parsed { receipt, .. } => {
            // Property: the number of the order has the form of Weee.
            assert!(OrderNumber::parse_for(Grocer::Weee, receipt.order_number.as_str()).is_ok());
            // Property: a receipt has item lines, numbered from 1 without a gap, each with a
            // name, a quantity above zero and a price that is not below zero.
            assert!(!receipt.lines.is_empty());
            for (expected, line) in (1..).zip(&receipt.lines) {
                assert_eq!(line.line_no, expected);
                assert!(!line.raw_name.is_empty(), "line {expected}");
                assert!(!line.raw_name.contains('\0'), "line {expected}");
                assert!(!line.final_price.is_negative(), "line {expected}");
                // The name is split into a name and a size without a stop.
                let _ = normalize_for(Grocer::Weee, &line.raw_name).fits_an_alias();
            }
            // Property: a discount is an amount above zero or none.
            assert!(receipt.totals.discount.is_none_or(|off| !off.is_negative()));
            match reconcile(&receipt) {
                Ok(reconciliation) => {
                    let _ = reconciliation.reconciled();
                }
                Err(MoneyError::Overflow) => {}
                Err(error) => panic!("the amounts of a parsed receipt of Weee: {error}"),
            }
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let html = String::from_utf8_lossy(data);
    check_outline(&html);
    check_meal(&html, seamless::parse_page);
    check_meal(&html, toast::parse_page);
    check_meal(&html, square::parse_page);
    let attempt = REGISTRY.with(|registry| registry.parse(&html));
    // Property: one text gives one result.
    assert_eq!(attempt, REGISTRY.with(|registry| registry.parse(&html)));
    match attempt {
        ParseAttempt::Unsupported => {}
        // Property: a failure says what failed.
        ParseAttempt::Failed { error, .. } => assert!(!error.is_empty()),
        ParseAttempt::Parsed { receipt, .. } => {
            // Property: a receipt has item lines, numbered from 1 without a gap.
            assert!(!receipt.lines.is_empty());
            for (expected, line) in (1..).zip(&receipt.lines) {
                assert_eq!(line.line_no, expected);
                // The quantity that is billed and the kind of sale are read without a stop.
                let _ = line.billed_qty();
                let _ = line.sold_by();
                // Property: the name of a line is a key that the store of aliases holds:
                // not longer than the limit, and without a NUL character. A line that the
                // store refuses stops every later run of the parse step.
                assert!(normalize(&line.raw_name).fits_an_alias(), "line {expected}");
                for text in [
                    Some(line.raw_name.as_str()),
                    line.department.as_deref(),
                    line.product_url_path.as_deref(),
                ]
                .into_iter()
                .flatten()
                {
                    assert!(!text.contains('\0'), "line {expected}");
                }
            }
            // Property: the checks of the domain give a result for any receipt that the
            // parser gives, or the typed error of a sum outside the range: no sum stops the
            // program. A parser gives amounts in one currency, so two currencies are a
            // defect.
            match reconcile(&receipt) {
                Ok(reconciliation) => {
                    let _ = reconciliation.reconciled();
                }
                Err(MoneyError::Overflow) => {}
                Err(error) => panic!("the amounts of a parsed receipt: {error}"),
            }
        }
    }
    check_weee(&html);
});
