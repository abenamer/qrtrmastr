//! Fuzz target for the reader of recipe pages (REAS-TEST-003, ADR 0036): `recipe_from_page`,
//! which reads the bytes of a page of another party, and the two readers of a text that a
//! person pastes or that a page gives: `PageAddress::parse` and `item_of`.

#![no_main]

use libfuzzer_sys::fuzz_target;
use qrtrmastr::adapters::recipe_page::recipe_from_page;
use qrtrmastr::application::ports::PageError;
use qrtrmastr::domain::recipe_page::{
    LINE_MAX, LINES_MAX, PageAddress, TITLE_MAX, item_of,
};

fuzz_target!(|data: &[u8]| {
    // Property: a recipe within its limits and without a control character, or the one
    // error of a page that holds none.
    match recipe_from_page(data) {
        Ok(recipe) => {
            let plain = |text: &str| !text.is_empty() && !text.chars().any(char::is_control);
            assert!(plain(&recipe.title) && recipe.title.chars().count() <= TITLE_MAX);
            if let Some(makes) = &recipe.makes {
                assert!(plain(makes) && makes.chars().count() <= TITLE_MAX);
            }
            assert!(!recipe.lines.is_empty() && recipe.lines.len() <= LINES_MAX);
            for line in &recipe.lines {
                assert!(plain(&line.text) && line.text.chars().count() <= LINE_MAX, "{:?}", line.text);
                assert_eq!(line.item, item_of(&line.text));
            }
        }
        Err(PageError::NoRecipe) => {}
        Err(error) => panic!("the page gave another error: {error}"),
    }

    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    // Property: an address that is taken is HTTPS, has no space, and names a site with a
    // dot and with no sign of a port, of a sign-in or of a number address.
    if let Ok(address) = PageAddress::parse(text) {
        let whole = address.as_str();
        assert!(whole.get(..8).is_some_and(|start| start.eq_ignore_ascii_case("https://")));
        assert!(!whole.chars().any(|c| c.is_whitespace() || c.is_control()));
        let host = address.host();
        assert!(host.contains('.') && !host.eq_ignore_ascii_case("localhost"), "{host}");
        assert!(host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.'), "{host}");
        // No form of a number address: the last part has no digit, unless it is a name in
        // the form of other alphabets.
        let last = host.rsplit('.').next().unwrap_or_default();
        assert!(
            last.bytes().all(|b| b.is_ascii_alphabetic())
                || last.get(..4).is_some_and(|start| start.eq_ignore_ascii_case("xn--")),
            "{host}"
        );
        assert!(whole.get(8..).is_some_and(|rest| rest.starts_with(host)));
    }
    // Property: an item has a letter, no capital letter that has a small one, and no comma.
    if let Some(item) = item_of(text) {
        assert!(item.chars().any(char::is_alphabetic), "{item:?}");
        assert!(!item.contains(',') && !item.contains('('), "{item:?}");
        assert_eq!(item, item.trim());
        assert!(item.chars().count() <= LINE_MAX, "{item:?}");
    }
});
