//! `qm merge page` and `qm merge apply`: the page on which the user says which receipt names
//! are one item, and the file of choices that the page saves (ADR 0023).
//!
//! The page is a file that the user opens; nothing serves it and it loads nothing from the
//! network. The names of the receipts go into the page as JSON inside a script element, and
//! the script of the page puts each name into the document as text, never as markup.
//!
//! The file of choices comes back from a browser, so it is outside data (REAS-SEC-002): it
//! has a size limit, a closed schema, and each number in it becomes an [`AliasId`] here.

use std::io::Read;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::application::merge::MergeOverview;
use crate::domain::ids::AliasId;
use crate::domain::merge::Wanted;
use crate::domain::states::Grocer;

/// The page, with the place of the data marked.
const TEMPLATE: &str = include_str!("merge_page.html");
/// The text of the template that the data replaces.
const DATA_MARK: &str = "/*DATA*/null";
/// The file of choices has two numbers for each receipt name at most; four megabytes is far
/// above the file of a store with a hundred thousand names.
pub const CHOICES_MAX_BYTES: u64 = 4 * 1024 * 1024;

/// One receipt name of the page.
#[derive(Debug, Serialize)]
struct NameJson<'a> {
    /// The number of the alias, which the file of choices names.
    id: i64,
    /// The number of the product that the alias points at: names with one number are one item.
    item: i64,
    /// The name, with its size, as the receipt printed it.
    name: &'a str,
    /// The normalized size. Two names of different sizes are never merged.
    size: &'a str,
    /// `each` or `weight`.
    by: &'static str,
    /// On how many orders the name is.
    orders: u64,
    /// The first delivery date, `YYYY-MM-DD`; `null` when the name is on no order.
    first: Option<String>,
    /// The last delivery date.
    last: Option<String>,
}

/// One suggestion of the page.
#[derive(Debug, Serialize)]
struct SuggestionJson {
    /// Whether the names hold the same words.
    same_words: bool,
    /// The numbers of the aliases.
    ids: Vec<i64>,
}

/// The data of the page.
#[derive(Debug, Serialize)]
struct PageJson<'a> {
    /// The command that applies the file that the page saves, for its last note.
    apply: &'static str,
    /// The name of the grocer whose names the page shows.
    grocer: &'static str,
    names: Vec<NameJson<'a>>,
    suggestions: Vec<SuggestionJson>,
}

/// JSON as the content of a script element (REAS-SEC-006). Inside a script element the HTML
/// parser looks for `</script` and `<!--`, so no `<`, `>` or `&` stays as it is; the two line
/// separators that JSON allows and a script does not are written as escapes too. Each of the
/// five can only be inside a JSON string, where the escape means the same character.
fn for_script(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    for c in json.chars() {
        match c {
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            other => out.push(other),
        }
    }
    out
}

/// The merge page as one HTML document.
///
/// # Errors
///
/// [`serde_json::Error`] when the data cannot be written as JSON; the types of this module
/// give no such case.
pub fn render_merge_page(
    overview: &MergeOverview,
    grocer: Grocer,
) -> Result<String, serde_json::Error> {
    // The texts are of the program, one pair for each grocer; no text of the page comes
    // from the command line.
    let (name, apply) = match grocer {
        Grocer::Freshdirect => ("FreshDirect", "qm merge apply qm-merges.json"),
        Grocer::Weee => ("Weee", "qm merge --grocer weee apply qm-merges.json"),
    };
    let page = PageJson {
        apply,
        grocer: name,
        names: overview
            .aliases
            .iter()
            .map(|alias| NameJson {
                id: alias.facts.alias.get(),
                item: alias.facts.product.get(),
                name: &alias.printed_name,
                size: &alias.facts.size_norm,
                by: alias.facts.sold_by.as_str(),
                orders: alias.orders,
                first: alias.first.map(|date| date.to_string()),
                last: alias.last.map(|date| date.to_string()),
            })
            .collect(),
        suggestions: overview
            .suggestions
            .iter()
            .map(|suggestion| SuggestionJson {
                same_words: suggestion.same_words,
                ids: suggestion.aliases.iter().map(|id| id.get()).collect(),
            })
            .collect(),
    };
    let data = for_script(&serde_json::to_string(&page)?);
    Ok(TEMPLATE.replacen(DATA_MARK, &data, 1))
}

/// The file that the page saves.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChoicesJson {
    version: u32,
    items: Vec<Vec<i64>>,
    apart: Vec<i64>,
}

/// Why a file of choices cannot be read. No text of the file is in an error.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ChoicesError {
    /// The file could not be read.
    #[error("the file of choices cannot be read: {0}")]
    Read(String),
    /// The file is larger than [`CHOICES_MAX_BYTES`].
    #[error(
        "the file of choices is larger than {CHOICES_MAX_BYTES} bytes; it is not a file of the merge page"
    )]
    TooLarge,
    /// The file is not the JSON that the page saves.
    #[error("the file is not a file of choices of the merge page (line {line}, column {column})")]
    Format {
        /// The line where the reader stopped.
        line: usize,
        /// The column where the reader stopped.
        column: usize,
    },
    /// The file has a version that this program does not know.
    #[error("the file of choices has version {0}; this program reads version 1")]
    Version(u32),
    /// A number of the file is not the number of a receipt name.
    #[error("the file of choices holds {0}, which is not the number of a receipt name")]
    Number(i64),
}

/// Reads a file of choices. At most [`CHOICES_MAX_BYTES`] and one byte are read.
///
/// # Errors
///
/// - [`ChoicesError::Read`] when the reader fails or the bytes are not UTF-8.
/// - [`ChoicesError::TooLarge`] when the file is larger than the limit.
/// - [`ChoicesError::Format`] when the text is not JSON of the closed schema.
/// - [`ChoicesError::Version`] when the version is not 1.
/// - [`ChoicesError::Number`] when a number is zero or negative.
pub fn read_choices(source: impl Read) -> Result<Wanted, ChoicesError> {
    let mut text = String::new();
    source
        .take(CHOICES_MAX_BYTES.saturating_add(1))
        .read_to_string(&mut text)
        .map_err(|e| ChoicesError::Read(e.kind().to_string()))?;
    if u64::try_from(text.len()).unwrap_or(u64::MAX) > CHOICES_MAX_BYTES {
        return Err(ChoicesError::TooLarge);
    }
    let file: ChoicesJson = serde_json::from_str(&text).map_err(|e| ChoicesError::Format {
        line: e.line(),
        column: e.column(),
    })?;
    if file.version != 1 {
        return Err(ChoicesError::Version(file.version));
    }
    let id = |number: i64| AliasId::new(number).map_err(|_| ChoicesError::Number(number));
    Ok(Wanted {
        items: file
            .items
            .into_iter()
            .map(|item| item.into_iter().map(id).collect())
            .collect::<Result<_, _>>()?,
        apart: file.apart.into_iter().map(id).collect::<Result<_, _>>()?,
    })
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;
    use crate::application::ports::AliasOverview;
    use crate::domain::ids::ProductId;
    use crate::domain::merge::{AliasFacts, Suggestion};
    use crate::domain::states::SoldBy;

    fn overview(name: &str) -> MergeOverview {
        let alias = |id: i64, printed: &str| AliasOverview {
            facts: AliasFacts {
                alias: AliasId::new(id).unwrap(),
                product: ProductId::new(id).unwrap(),
                home: ProductId::new(id).unwrap(),
                name_norm: "oat milk".to_owned(),
                size_norm: "1 qt".to_owned(),
                sold_by: SoldBy::Each,
            },
            printed_name: printed.to_owned(),
            orders: 3,
            first: Some(date(2026, 1, 2)),
            last: None,
        };
        MergeOverview {
            aliases: vec![alias(1, name), alias(2, "Milk, Oat - (1 qt)")],
            suggestions: vec![Suggestion {
                same_words: true,
                aliases: vec![AliasId::new(1).unwrap(), AliasId::new(2).unwrap()],
            }],
        }
    }

    #[test]
    fn the_page_holds_the_names_and_the_suggestions_as_data() {
        let page = render_merge_page(&overview("Oat Milk - (1 qt)"), Grocer::FIRST).unwrap();
        assert!(!page.contains(DATA_MARK));
        assert!(page.contains(
            r#"{"id":1,"item":1,"name":"Oat Milk - (1 qt)","size":"1 qt","by":"each","orders":3,"first":"2026-01-02","last":null}"#
        ));
        assert!(page.contains(r#""suggestions":[{"same_words":true,"ids":[1,2]}]"#));
        // The page loads nothing: no address of another place is in it.
        assert!(!page.contains("http://") && !page.contains("https://"));
    }

    #[test]
    fn a_name_cannot_end_the_script_or_start_markup() {
        let hostile = "</script><img src=x onerror=alert(1)> & <!-- \u{2028}\u{2029} \"q\" \\";
        let page = render_merge_page(&overview(hostile), Grocer::FIRST).unwrap();
        // The control: the template has one script element, and so has the page.
        assert_eq!(TEMPLATE.matches("</script>").count(), 1);
        assert_eq!(page.matches("</script>").count(), 1);
        assert!(!page.contains("<img"));
        assert!(!page.contains("<!--"));
        assert!(!page.contains('\u{2028}') && !page.contains('\u{2029}'));
        assert!(page.contains(
            r#"\u003c/script\u003e\u003cimg src=x onerror=alert(1)\u003e \u0026 \u003c!-- \u2028\u2029 \"q\" \\"#
        ));
        // The data is still the JSON of the name: the escapes mean the same characters.
        let (_, after) = page.split_once("const DATA = ").unwrap();
        let (json, _) = after.split_once(";\n").unwrap();
        let data: serde_json::Value = serde_json::from_str(json).unwrap();
        assert_eq!(data["names"][0]["name"], hostile);
    }

    #[test]
    fn a_file_of_choices_becomes_the_wanted_items() {
        let wanted =
            read_choices(r#"{"version":1,"items":[[3,1],[7,8,9]],"apart":[4]}"#.as_bytes())
                .unwrap();
        let ids = |values: &[i64]| -> Vec<AliasId> {
            values.iter().map(|v| AliasId::new(*v).unwrap()).collect()
        };
        assert_eq!(wanted.items, vec![ids(&[3, 1]), ids(&[7, 8, 9])]);
        assert_eq!(wanted.apart, ids(&[4]));
    }

    #[test]
    fn a_file_that_is_not_of_the_page_is_refused() {
        let read = |text: &str| read_choices(text.as_bytes());
        assert_eq!(
            read(r#"{"version":2,"items":[],"apart":[]}"#),
            Err(ChoicesError::Version(2))
        );
        assert_eq!(
            read(r#"{"version":1,"items":[[1,0]],"apart":[]}"#),
            Err(ChoicesError::Number(0))
        );
        assert_eq!(
            read(r#"{"version":1,"items":[],"apart":[-5]}"#),
            Err(ChoicesError::Number(-5))
        );
        // A key that the page does not write, an absent key, and a text that is no JSON.
        for text in [
            r#"{"version":1,"items":[],"apart":[],"more":1}"#,
            r#"{"version":1,"items":[]}"#,
            "not json",
            r#"{"version":1,"items":[["1"]],"apart":[]}"#,
        ] {
            assert!(
                matches!(read(text), Err(ChoicesError::Format { .. })),
                "{text}"
            );
        }
        assert!(matches!(
            read_choices(&[0xff, 0xfe][..]),
            Err(ChoicesError::Read(_))
        ));
    }

    #[test]
    fn a_file_above_the_size_limit_is_refused_and_one_at_the_limit_is_read() {
        let limit = usize::try_from(CHOICES_MAX_BYTES).unwrap();
        let body = r#"{"version":1,"items":[],"apart":[]}"#;
        let at_the_limit = format!("{body}{}", " ".repeat(limit - body.len()));
        assert!(read_choices(at_the_limit.as_bytes()).is_ok());
        let above = format!("{at_the_limit} ");
        assert_eq!(read_choices(above.as_bytes()), Err(ChoicesError::TooLarge));
    }

    #[test]
    fn the_page_of_a_grocer_names_it_and_the_command_that_applies_its_file() {
        let of_weee = render_merge_page(&overview("Jasmine Rice 5lb"), Grocer::Weee).unwrap();
        assert!(of_weee.contains(r#""grocer":"Weee""#));
        assert!(of_weee.contains(r#""apply":"qm merge --grocer weee apply qm-merges.json""#));
        let of_freshdirect =
            render_merge_page(&overview("Oat Milk - (1 qt)"), Grocer::Freshdirect).unwrap();
        assert!(of_freshdirect.contains(r#""grocer":"FreshDirect""#));
        assert!(of_freshdirect.contains(r#""apply":"qm merge apply qm-merges.json""#));
        assert!(!of_freshdirect.contains("--grocer"));
    }
}
