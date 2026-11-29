//! The outline of the page of a mail: one line for each row of text, each cell masked
//! (`domain::outline`). It is what a person reads to write the parser of a new platform, in
//! place of the mail.

use scraper::{ElementRef, Html, Node};

use crate::domain::outline::{Masked, mask};

/// The most lines of one page. A page of a receipt has far fewer; the limit bounds the
/// work for a page that is no receipt.
pub const LINES_MAX: usize = 400;

/// Elements whose text is no text of the page.
const NOT_SHOWN: &[&str] = &["head", "script", "style", "title"];
/// Elements that are a line of their own when the text is in no table row.
const BLOCKS: &[&str] = &[
    "body", "div", "h1", "h2", "h3", "h4", "h5", "h6", "li", "p", "td", "th",
];

/// One line of an outline: the cells of a table row, or the text of one block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineLine {
    /// The cells, masked, in the order of the page.
    pub cells: Vec<Masked>,
}

impl OutlineLine {
    /// The masked cells with ` | ` between them.
    pub fn text(&self) -> String {
        let cells: Vec<&str> = self.cells.iter().map(|c| c.text.as_str()).collect();
        cells.join(" | ")
    }

    /// The patterns of the cells with ` | ` between them.
    pub fn pattern(&self) -> String {
        let cells: Vec<&str> = self.cells.iter().map(|c| c.pattern.as_str()).collect();
        cells.join(" | ")
    }
}

/// The outline of an HTML page: the lines of [`page_lines`], each cell masked. No letter and
/// no digit of the page is in the result, apart from the kept words of `domain::outline`.
pub fn page_outline(html: &str) -> Vec<OutlineLine> {
    page_lines(html)
        .iter()
        .map(|cells| OutlineLine {
            cells: cells.iter().map(|text| mask(text)).collect(),
        })
        .collect()
}

/// The text of an HTML page as lines of cells: at most [`LINES_MAX`] lines. A text in a table
/// row is a cell of the line of that row; a text outside a table is a line of its block. The
/// texts of one cell are joined with a space. The cells are text of the mail as it came: a
/// parser reads them, and nothing prints or stores them as they are.
pub fn page_lines(html: &str) -> Vec<Vec<String>> {
    let document = Html::parse_document(html);
    // Each text of the page with the row and the cell that it is in.
    let mut lines: Vec<(_, Vec<(_, String)>)> = Vec::new();
    for node in document.tree.nodes() {
        let Node::Text(text) = node.value() else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }
        let mut row = None;
        let mut cell = None;
        let mut block = None;
        let mut shown = true;
        for ancestor in node.ancestors().filter_map(ElementRef::wrap) {
            let name = ancestor.value().name();
            if NOT_SHOWN.contains(&name) {
                shown = false;
                break;
            }
            if block.is_none() && BLOCKS.contains(&name) {
                block = Some(ancestor.id());
            }
            if cell.is_none() && matches!(name, "td" | "th") {
                cell = Some(ancestor.id());
            }
            if name == "tr" {
                row = Some(ancestor.id());
                break;
            }
        }
        if !shown {
            continue;
        }
        // Outside a table the block is the line and its one cell.
        let (row, cell) = match row {
            Some(row) => (Some(row), cell.or(block)),
            None => (block, block),
        };
        match lines.last_mut() {
            Some((last_row, cells)) if *last_row == row => match cells.last_mut() {
                Some((last_cell, joined)) if *last_cell == cell => {
                    joined.push(' ');
                    joined.push_str(text);
                }
                _ => cells.push((cell, text.to_string())),
            },
            _ => {
                if lines.len() >= LINES_MAX {
                    break;
                }
                lines.push((row, vec![(cell, text.to_string())]));
            }
        }
    }
    lines
        .into_iter()
        .map(|(_, cells)| cells.into_iter().map(|(_, text)| text).collect())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(html: &str) -> Vec<String> {
        page_outline(html).iter().map(OutlineLine::text).collect()
    }

    #[test]
    fn a_table_row_is_one_line_and_a_block_outside_a_table_is_one_line() {
        let html = "<html><head><title>Secret</title><style>p{}</style></head><body>\
            <p>Thanks, <b>Pat</b>!</p>\
            <table><tr><td>2x</td><td>Pad <i>Thai</i></td><td>$25.00</td></tr>\
            <tr><td>Subtotal</td><td>$25.00</td></tr></table>\
            <div>12 Main St</div><script>var a = 1;</script></body></html>";
        assert_eq!(
            texts(html),
            [
                "Aaaaaa, Aaa !",
                "9a | Aaa Aaaa | $99.99",
                "Subtotal | $99.99",
                "99 Aaaa Aa",
            ]
        );
        let patterns: Vec<String> = page_outline(html)
            .iter()
            .map(OutlineLine::pattern)
            .collect();
        assert_eq!(patterns[1], "9a | a | $9");
        assert_eq!(patterns[2], "subtotal | $9");
    }

    #[test]
    fn a_row_inside_a_cell_is_a_line_of_its_own() {
        let html = "<table><tr><td>Outer<table><tr><td>Inner 1</td></tr></table></td>\
            <td>After</td></tr></table>";
        assert_eq!(texts(html), ["Aaaaa", "Aaaaa 9", "Aaaaa"]);
    }

    #[test]
    fn a_page_has_at_most_the_limit_of_lines_and_a_text_that_is_no_html_is_one_line() {
        let many = "<p>x</p>".repeat(LINES_MAX + 5);
        assert_eq!(page_outline(&many).len(), LINES_MAX);
        let at_the_limit = "<p>x</p>".repeat(LINES_MAX);
        assert_eq!(page_outline(&at_the_limit).len(), LINES_MAX);
        assert_eq!(texts("Total 5"), ["Total 9"]);
        assert!(page_outline("").is_empty());
    }
}
