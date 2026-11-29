//! The outline of a mail page: its text with each letter and each digit masked, so that a
//! person can see the layout of a receipt and not what the receipt says.
//!
//! The store keeps no text of a mail (ADR 0021), and a mail holds the name, the address and
//! the phone number of the user. A new parser still needs the layout. The outline keeps the
//! length of each word, the capitals, the spaces and the signs, and it keeps a word only when
//! the word is in [`KEPT_WORDS`], words that a receipt of any shop prints, chosen before any
//! mail was read, and only in a cell that holds no other word: the label of a line.
//!
//! The limits: a cell that holds nothing but a kept word stays readable also when it is a
//! name (a person named Fee, alone in a cell). The lengths of the words, the capitals and the
//! signs of ASCII stay, so a person who knows the address can know it again in its shape,
//! and nobody can read it from the shape. Do not put an outline where others read it.

use std::collections::BTreeSet;

/// The words that stay readable in an outline, in lower case. Each is a word of receipts in
/// general. Do not add a word that is often a name, a street or a town: `price` is not here
/// for that reason.
pub const KEPT_WORDS: &[&str] = &[
    "amount", "charged", "credit", "delivery", "discount", "fee", "fees", "item", "items", "order",
    "paid", "payment", "pickup", "promo", "qty", "quantity", "receipt", "sales", "service",
    "subtotal", "summary", "tax", "taxes", "tip", "total",
];

/// The longest masked text of one cell, in characters. A longer cell is cut.
pub const CELL_MAX_CHARS: usize = 60;

/// One cell of a page, masked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Masked {
    /// The text with `a` for a small letter, `A` for a capital, `9` for a digit, `?` for a
    /// sign that is not of ASCII, and the kept words of a label as they are. Cut after [`CELL_MAX_CHARS`] characters.
    pub text: String,
    /// The same text made coarse, so that two cells of one kind are equal: one `a` for each
    /// run of masked words, one `9` for each run of digits. `Pad Thai $12.50` and
    /// `Green Curry $9.00` both give `a $9`.
    pub pattern: String,
}

fn mask_char(c: char) -> char {
    if c.is_numeric() {
        '9'
    } else if c.is_uppercase() {
        'A'
    } else if c.is_alphabetic() {
        'a'
    } else if c.is_ascii_punctuation() {
        c
    } else {
        // A sign outside ASCII can say something: a picture of a pepper, an accent that
        // stands alone, a letter in a circle.
        '?'
    }
}

/// Masks one cell of a page. Runs of white space become one space.
///
/// A kept word stays only in a cell whose words are all kept words, such as `Delivery fee`
/// or `Tip`: such a cell is a label of the receipt. In a cell with any other word each word
/// is masked, so `12 Service Rd` and a person named Fee keep nothing.
pub fn mask(cell: &str) -> Masked {
    let mut words: Vec<&str> = Vec::new();
    let mut rest = cell;
    while let Some(start) = rest.find(char::is_alphabetic) {
        let (_, from) = rest.split_at(start);
        let end = from
            .find(|c: char| !c.is_alphabetic())
            .unwrap_or(from.len());
        let (word, after) = from.split_at(end);
        words.push(word);
        rest = after;
    }
    // A kept word is of ASCII letters: a letter of another script that has the same small
    // letter (the Kelvin sign for K) makes no kept word.
    let is_kept =
        |word: &str| word.is_ascii() && KEPT_WORDS.contains(&word.to_ascii_lowercase().as_str());
    let label = !words.is_empty() && words.iter().all(|word| is_kept(word));

    let mut text = String::new();
    let mut tokens: Vec<String> = Vec::new();
    let mut word = String::new();
    let flush = |word: &mut String, text: &mut String, tokens: &mut Vec<String>| {
        if word.is_empty() {
            return;
        }
        if label {
            text.push_str(word);
            tokens.push(word.to_lowercase());
        } else {
            text.extend(word.chars().map(mask_char));
            tokens.push("a".to_owned());
        }
        word.clear();
    };
    let mut last_was_space = true;
    for c in cell.chars() {
        if c.is_alphabetic() {
            word.push(c);
            last_was_space = false;
            continue;
        }
        flush(&mut word, &mut text, &mut tokens);
        if c.is_whitespace() {
            if !last_was_space {
                text.push(' ');
                tokens.push(" ".to_owned());
            }
            last_was_space = true;
        } else {
            let masked = mask_char(c);
            text.push(masked);
            tokens.push(masked.to_string());
            last_was_space = false;
        }
    }
    flush(&mut word, &mut text, &mut tokens);

    // The pattern: a run of masked words is one `a`, a run of digits is one `9`.
    let mut pattern = String::new();
    let mut last: Option<&str> = None;
    let mut pending_space = false;
    for token in &tokens {
        let token = token.as_str();
        if token == " " {
            pending_space = true;
            continue;
        }
        // A point or a comma after a digit is a part of the number. A sign that is not one
        // of the four that a receipt uses for its structure counts as a masked word: a
        // comma or a hyphen in the name of a dish makes no new layout.
        let token = match token {
            "." | "," if last == Some("9") => continue,
            "a" | "9" | "$" | ":" | "#" | "%" => token,
            other if other.chars().all(char::is_alphabetic) => other,
            _ => "a",
        };
        if (token == "a" || token == "9") && last == Some(token) {
            pending_space = false;
            continue;
        }
        // Two words of the pattern never stand without a space: `Tip-` is `tip a` and not
        // one word.
        let glued = token.starts_with(|c: char| c.is_ascii_alphabetic())
            && pattern.ends_with(|c: char| c.is_ascii_alphabetic());
        if (pending_space || glued) && !pattern.is_empty() {
            pattern.push(' ');
        }
        pending_space = false;
        pattern.push_str(token);
        last = Some(token);
    }
    Masked {
        text: text.trim_end().chars().take(CELL_MAX_CHARS).collect(),
        pattern,
    }
}

/// What makes two pages one layout: the patterns of their lines, without their order and
/// their number. A receipt of two dishes and a receipt of five have one layout.
pub fn layout_of(line_patterns: impl IntoIterator<Item = String>) -> BTreeSet<String> {
    line_patterns.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_keeps_no_letter_and_no_digit_but_the_kept_words() {
        let masked = mask("Pat Example, 12 Main St, Apt 4B");
        assert_eq!(masked.text, "Aaa Aaaaaaa, 99 Aaaa Aa, Aaa 9A");
        assert_eq!(masked.pattern, "a 9 a 9a");
        // The control: a kept word stays in a label, in the capitals of the mail.
        let masked = mask("Delivery Fee   $3.99");
        assert_eq!(masked.text, "Delivery Fee $9.99");
        assert_eq!(masked.pattern, "delivery fee $9");
        // A kept word inside a longer word is not kept.
        assert_eq!(mask("Totally Taxing").text, "Aaaaaaa Aaaaaa");
        // A kept word beside another word is not kept: a street, a name, a part of a name.
        assert_eq!(mask("1200 Service Rd").text, "9999 Aaaaaaa Aa");
        assert_eq!(mask("Thanks, Pat Fee!").text, "Aaaaaa, Aaa Aaa!");
        assert_eq!(mask("O'Fee").text, "A'Aaa");
        assert_eq!(mask("Tip-Top Diner").text, "Aaa-Aaa Aaaaa");
        assert_eq!(mask("Tip-Top Diner").pattern, "a");
        // A label of kept words only, with an amount, stays.
        assert_eq!(mask("Sales tax: $1.20").text, "Sales tax: $9.99");
        assert_eq!(mask("Sales tax: $1.20").pattern, "sales tax: $9");
    }

    #[test]
    fn two_cells_of_one_kind_have_one_pattern() {
        assert_eq!(mask("Pad Thai $12.50").pattern, "a $9");
        assert_eq!(mask("Green Curry with Tofu $9.00").pattern, "a $9");
        assert_ne!(mask("2x Pad Thai").pattern, mask("Pad Thai").pattern);
        // A sign in a name makes no new pattern, and a number with a comma is one number.
        assert_eq!(
            mask("Pad Thai, Extra-Spicy (Tofu) $1,200.50").pattern,
            "a $9"
        );
        // A sign after a label is a word of its own in the pattern.
        assert_eq!(mask("Tip-").pattern, "tip a");
        assert_eq!(mask("Tip-Tax").pattern, "tip a tax");
        // The four signs of the structure of a receipt stay.
        assert_eq!(mask("Order #12: 5%").pattern, "order #9: 9%");
    }

    #[test]
    fn a_long_cell_is_cut_at_the_limit() {
        let at_the_limit = "b".repeat(CELL_MAX_CHARS);
        assert_eq!(mask(&at_the_limit).text.chars().count(), CELL_MAX_CHARS);
        let above = "b".repeat(CELL_MAX_CHARS + 1);
        assert_eq!(mask(&above).text.chars().count(), CELL_MAX_CHARS);
        let below = "b".repeat(CELL_MAX_CHARS - 1);
        assert_eq!(mask(&below).text.chars().count(), CELL_MAX_CHARS - 1);
    }

    #[test]
    fn letters_and_digits_of_other_scripts_are_masked_too() {
        let masked = mask("Ünïté ٣ 東京");
        assert_eq!(masked.text, "Aaaaa 9 aa");
        // A sign that is not of ASCII is a question mark: a picture, an accent that stands
        // alone after its letter, a letter in parentheses, a bullet.
        assert_eq!(
            mask("\u{1f336} Thai \u{2022} Jose\u{301} \u{249c}").text,
            "? Aaaa ? Aaaa? ?"
        );
        assert_eq!(mask("Tip \u{1f336}").text, "Tip ?");
    }

    #[test]
    fn no_character_gives_a_letter_a_digit_or_a_sign_of_its_own() {
        // Each character that there is, alone, after a letter, and after a kept word.
        let text_ok =
            |c: char| matches!(c, 'a' | 'A' | '9' | '?' | ' ') || c.is_ascii_punctuation();
        let pattern_ok = |c: char| c == 'a' || "9$:#% ".contains(c);
        for c in (0..=u32::from(char::MAX)).filter_map(char::from_u32) {
            for cell in [format!("{c}"), format!("b{c}"), format!("{c}b")] {
                let masked = mask(&cell);
                assert!(masked.text.chars().all(text_ok), "{:?}", c.escape_unicode());
                assert!(
                    masked.pattern.chars().all(pattern_ok),
                    "{:?}",
                    c.escape_unicode()
                );
            }
            // After a kept word the text has the word and the pattern its small letters.
            let masked = mask(&format!("Tip{c}"));
            if !c.is_alphabetic() {
                assert!(masked.text.starts_with("Tip"), "{:?}", c.escape_unicode());
                let rest: String = masked.pattern.chars().skip(3).collect();
                assert!(
                    masked.pattern.starts_with("tip"),
                    "{:?}",
                    c.escape_unicode()
                );
                assert!(rest.chars().all(pattern_ok), "{:?}", c.escape_unicode());
            } else {
                assert!(masked.text.chars().all(text_ok), "{:?}", c.escape_unicode());
            }
        }
    }

    #[test]
    fn a_layout_is_the_set_of_its_line_patterns() {
        let two = layout_of(["a $9", "a $9", "total $9"].map(str::to_owned));
        let five = layout_of(["a $9", "total $9", "a $9"].map(str::to_owned));
        assert_eq!(two, five);
        assert_ne!(two, layout_of(["a $9".to_owned()]));
    }

    #[test]
    fn no_kept_word_is_a_capital_or_has_a_sign() {
        for word in KEPT_WORDS {
            assert!(word.chars().all(|c| c.is_ascii_lowercase()), "{word}");
        }
    }
}
