//! The reader of recipe pages (ADR 0036): it gets one page that the person named, over
//! HTTPS, and reads the recipe from the `application/ld+json` blocks of the page, which
//! many recipe sites write in the vocabulary of schema.org. It runs nothing of the page and
//! reads nothing else of it. A page is outside data: its bytes are another party's.
//!
//! The page is not built into a tree. A tree of a page of another party can cost a time
//! that grows with the square of its depth; the reader looks for the blocks in one pass.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};
use std::time::Duration;

use crate::application::ports::{PageError, RecipePages};
use crate::domain::recipe_page::{
    IngredientLine, LINE_MAX, LINES_MAX, PageAddress, PageRecipe, TITLE_MAX,
};

/// The most bytes of a page that the reader takes: 4 mebibytes.
pub const PAGE_MAX: u64 = 4 * 1024 * 1024;
const CALL_TIMEOUT: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// The most values of the JSON of a page that the reader looks at for a recipe.
const VALUES_MAX: usize = 20_000;

/// The addresses that the name of a site leads to; none when the name is not found.
type Lookup = fn(&str) -> Vec<IpAddr>;

/// The recipe pages of the open web, read over HTTPS with the limits of this module.
#[derive(Debug, Clone)]
pub struct RecipeSite {
    agent: ureq::Agent,
    lookup: Lookup,
}

impl Default for RecipeSite {
    fn default() -> Self {
        Self::new()
    }
}

/// The lookup of the operating system. It has no time limit of its own.
fn system_lookup(host: &str) -> Vec<IpAddr> {
    (host, 443)
        .to_socket_addrs()
        .map(|sockets| sockets.map(|socket| socket.ip()).collect())
        .unwrap_or_default()
}

impl RecipeSite {
    /// A reader that follows no redirect, uses no proxy, sends no cookie and no sign-in,
    /// and waits at most 30 seconds for a page.
    pub fn new() -> Self {
        Self {
            agent: agent(true),
            lookup: system_lookup,
        }
    }

    /// Gets the bytes of a page, at most [`PAGE_MAX`].
    fn get(&self, url: &str) -> Result<Vec<u8>, PageError> {
        // The text of the error of the client is not used: it can name an address.
        let failed = |error: &ureq::Error| {
            PageError::Unreachable(if matches!(error, ureq::Error::Timeout(_)) {
                "the site took too long"
            } else if matches!(error, ureq::Error::HostNotFound) {
                "no site has this name"
            } else {
                "the connection failed"
            })
        };
        let mut response = self.agent.get(url).call().map_err(|error| failed(&error))?;
        let status = response.status().as_u16();
        if (300..400).contains(&status) {
            return Err(PageError::Moved);
        }
        if !(200..300).contains(&status) {
            return Err(PageError::Unreachable("the site answered with an error"));
        }
        response
            .body_mut()
            .with_config()
            .limit(PAGE_MAX)
            .read_to_vec()
            .map_err(|error| {
                if matches!(error, ureq::Error::BodyExceedsLimit(_)) {
                    PageError::TooLarge
                } else {
                    failed(&error)
                }
            })
    }

    /// Looks the name up, refuses a name that is not of the open web, gets the page and
    /// reads its recipe. It blocks: the caller runs it off the executor.
    fn read(&self, url: &str, host: &str) -> Result<PageRecipe, PageError> {
        public_only(&(self.lookup)(host))?;
        recipe_from_page(&self.get(url)?)
    }
}

/// The HTTP client with the limits of this module. `https_only` is false in tests only. It
/// takes no proxy from the environment: a proxy would look the name up itself, and would
/// get the address of the page.
fn agent(https_only: bool) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(https_only)
        .http_status_as_error(false)
        .max_redirects(0)
        .proxy(None)
        .timeout_global(Some(CALL_TIMEOUT))
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .build()
        .into()
}

/// Whether an IPv4 address is one of the open web: not of this computer, not of a private,
/// a shared or a link-local network, and not a kept or a test range.
fn is_public_v4(v4: Ipv4Addr) -> bool {
    let [a, b, c, _] = v4.octets();
    !(v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_multicast()
        // 0.0.0.0/8, "this network".
        || a == 0
        // 100.64.0.0/10, the shared addresses of a carrier and of some private networks.
        || (a == 100 && (64..=127).contains(&b))
        // 192.0.0.0/24, 198.18.0.0/15 for tests of networks, and 240.0.0.0/4, kept.
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (18..=19).contains(&b))
        || a >= 240)
}

/// Whether an address is one of the open web. Of IPv6 only the global range `2000::/3` is,
/// without the ranges in it that carry an IPv4 address or are for documents.
fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => is_public_v6(v6),
    }
}

fn is_public_v6(v6: Ipv6Addr) -> bool {
    if let Some(v4) = v6.to_ipv4_mapped() {
        return is_public_v4(v4);
    }
    let [first, second, ..] = v6.segments();
    (first & 0xe000) == 0x2000
        // 2002::/16 carries an IPv4 address, 2001::/32 is a tunnel, 2001:db8::/32 is for
        // documents.
        && first != 0x2002
        && !(first == 0x2001 && (second == 0 || second == 0x0db8))
}

/// Refuses a name that leads to no address, or to one address that is not of the open
/// web. The check is made before the page is asked for; the HTTP client looks the name up
/// again, so a site that answers the two lookups with two addresses is not caught here.
fn public_only(addresses: &[IpAddr]) -> Result<(), PageError> {
    if addresses.is_empty() {
        return Err(PageError::Unreachable("no site has this name"));
    }
    if addresses.iter().copied().all(is_public) {
        Ok(())
    } else {
        Err(PageError::NotPublic)
    }
}

impl RecipePages for RecipeSite {
    async fn recipe(&self, address: &PageAddress) -> Result<PageRecipe, PageError> {
        let site = self.clone();
        let (url, host) = (address.as_str().to_owned(), address.host().to_owned());
        // The name lookup, the HTTP client and the reading of the page block; keep them
        // off the executor (REAS-RUST-007).
        tokio::task::spawn_blocking(move || site.read(&url, &host))
            .await
            .map_err(|_| PageError::Unreachable("the reading was stopped"))?
    }
}

/// Characters that are not seen and can change how a text is shown: a mark of direction,
/// a joiner, a space of no width.
fn is_hidden(c: char) -> bool {
    matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

/// A text of a page without its control characters and its hidden characters, with one
/// space between its words.
fn clean(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || c.is_control())
        .map(|word| word.chars().filter(|c| !is_hidden(*c)).collect::<String>())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_recipe(value: &serde_json::Value) -> bool {
    match value.get("@type") {
        Some(serde_json::Value::String(kind)) => kind == "Recipe",
        Some(serde_json::Value::Array(kinds)) => kinds.iter().any(|kind| kind == "Recipe"),
        _ => false,
    }
}

/// The recipe of one JSON value of the type `Recipe`; `None` when it has no title, no
/// ingredient, or a text that is longer than a recipe has.
fn recipe_of(value: &serde_json::Value) -> Option<PageRecipe> {
    let title = clean(value.get("name")?.as_str()?);
    let makes = match value.get("recipeYield") {
        Some(serde_json::Value::String(text)) => Some(clean(text)),
        Some(serde_json::Value::Number(number)) => Some(number.to_string()),
        Some(serde_json::Value::Array(values)) => {
            values.iter().find_map(|value| value.as_str()).map(clean)
        }
        _ => None,
    }
    // A text with no letter and no digit says nothing: a row of dashes is no yield.
    .filter(|text| text.chars().any(char::is_alphanumeric));
    let lines: Vec<String> = value
        .get("recipeIngredient")?
        .as_array()?
        .iter()
        .filter_map(|line| line.as_str())
        .map(clean)
        // A line with no letter and no digit, such as a row of dashes, is no ingredient.
        .filter(|line| line.chars().any(char::is_alphanumeric))
        .collect();
    let too_long = |text: &str, most: usize| text.chars().count() > most;
    if !title.chars().any(char::is_alphanumeric)
        || too_long(&title, TITLE_MAX)
        || makes
            .as_deref()
            .is_some_and(|text| too_long(text, TITLE_MAX))
        || lines.is_empty()
        || lines.len() > LINES_MAX
        || lines.iter().any(|line| too_long(line, LINE_MAX))
    {
        return None;
    }
    Some(PageRecipe {
        title,
        makes,
        lines: lines.into_iter().map(IngredientLine::of).collect(),
    })
}

const SCRIPT_OPEN: &str = "<script";
const SCRIPT_CLOSE: &str = "</script";
const LD_JSON: &str = "application/ld+json";

/// The texts of the `application/ld+json` script blocks of a page, in the order of the
/// page, found in one pass over its text. A block starts after the `>` of a `<script` tag
/// that names the type, and ends before the next `</script`. The text of a script block is
/// not HTML, so nothing in it is decoded.
fn ld_json_blocks(html: &str) -> Vec<&str> {
    // The same bytes in small ASCII letters: the places are the places of `html`.
    let lowered = html.to_ascii_lowercase();
    let mut blocks = Vec::new();
    let mut from = 0usize;
    while let Some(open) = lowered.get(from..).and_then(|rest| rest.find(SCRIPT_OPEN)) {
        let tag = from.saturating_add(open).saturating_add(SCRIPT_OPEN.len());
        let Some(tag_end) = lowered.get(tag..).and_then(|rest| rest.find('>')) else {
            break;
        };
        let content = tag.saturating_add(tag_end).saturating_add(1);
        let close = lowered
            .get(content..)
            .and_then(|rest| rest.find(SCRIPT_CLOSE))
            .map_or(lowered.len(), |at| content.saturating_add(at));
        let names_the_type = lowered
            .get(tag..content)
            .is_some_and(|attributes| attributes.contains(LD_JSON));
        if names_the_type && let Some(block) = html.get(content..close) {
            blocks.push(block);
        }
        from = close.saturating_add(SCRIPT_CLOSE.len());
    }
    blocks
}

/// Reads the recipe from the bytes of a page: the first value of the type `Recipe`, in the
/// `application/ld+json` blocks of the page, that has a title and an ingredient. A block
/// can be one recipe, a list, or a `@graph` of values. Nothing of the page is run, and the
/// time of the reading grows with the size of the page and no faster.
///
/// # Errors
///
/// [`PageError::NoRecipe`] when the page has no such value.
pub fn recipe_from_page(page: &[u8]) -> Result<PageRecipe, PageError> {
    let html = String::from_utf8_lossy(page);
    let mut seen = 0usize;
    for text in ld_json_blocks(&html) {
        let Ok(json) = serde_json::from_str::<serde_json::Value>(text) else {
            continue;
        };
        // The values of the block, without recursion: a block of another party can be deep.
        let mut waiting = vec![&json];
        while let Some(value) = waiting.pop() {
            seen = seen.saturating_add(1);
            if seen > VALUES_MAX {
                return Err(PageError::NoRecipe);
            }
            match value {
                serde_json::Value::Array(values) => waiting.extend(values.iter().rev()),
                serde_json::Value::Object(_) => {
                    if is_recipe(value)
                        && let Some(recipe) = recipe_of(value)
                    {
                        return Ok(recipe);
                    }
                    if let Some(graph) = value.get("@graph") {
                        waiting.push(graph);
                    }
                }
                serde_json::Value::Null
                | serde_json::Value::Bool(_)
                | serde_json::Value::Number(_)
                | serde_json::Value::String(_) => {}
            }
        }
    }
    Err(PageError::NoRecipe)
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    use super::*;

    /// A page as a recipe site writes it. Each value is made up.
    const PAGE: &str = include_str!("../../tests/fixtures/synthetic/pages/fried-rice.html");

    fn page_with(block: &str) -> Vec<u8> {
        format!(r#"<html><head><script type="application/ld+json">{block}</script></head><body></body></html>"#)
            .into_bytes()
    }

    fn recipe_json(name: &str, lines: &[String]) -> String {
        serde_json::json!({ "@type": "Recipe", "name": name, "recipeIngredient": lines })
            .to_string()
    }

    #[test]
    fn a_page_with_a_recipe_block_gives_its_title_what_it_makes_and_its_lines() {
        let recipe = recipe_from_page(PAGE.as_bytes()).expect("a recipe");
        // The two spaces of the title of the page are one.
        assert_eq!(recipe.title, "Weeknight Fried Rice");
        assert_eq!(recipe.makes.as_deref(), Some("2 to 3 servings"));
        let lines: Vec<(&str, Option<&str>)> = recipe
            .lines
            .iter()
            .map(|line| (line.text.as_str(), line.item.as_deref()))
            .collect();
        assert_eq!(
            lines,
            vec![
                ("1 tablespoon peanut oil", Some("peanut oil")),
                ("Salt", Some("salt")),
                ("1 egg, beaten lightly with 1 teaspoon water", Some("egg")),
                ("1 teaspoon minced fresh ginger", Some("ginger")),
                ("2 cups cold cooked white rice", Some("white rice")),
                ("2 scallions, thinly sliced", Some("scallions")),
            ]
        );
    }

    #[test]
    fn a_recipe_is_found_as_one_value_in_a_list_and_with_a_list_of_types() {
        let one = recipe_json("Soup", &["1 onion".to_owned()]);
        for block in [
            one.clone(),
            format!(r#"[{{"@type":"WebSite","name":"x"}},{one}]"#),
            format!(r#"{{"@graph":[[{one}]]}}"#),
            r#"{"@type":["Recipe","NewsArticle"],"name":"Soup","recipeIngredient":["1 onion"]}"#
                .to_owned(),
        ] {
            let recipe = recipe_from_page(&page_with(&block)).expect("a recipe");
            assert_eq!(
                (recipe.title.as_str(), recipe.lines.len()),
                ("Soup", 1),
                "{block}"
            );
        }
        // What it makes: a text, a number, the first text of a list, or nothing.
        for (makes, expected) in [
            (r#""4 servings""#, Some("4 servings")),
            ("4", Some("4")),
            (r#"[4, "4 bowls"]"#, Some("4 bowls")),
            (r#""  ""#, None),
            ("null", None),
        ] {
            let block = format!(
                r#"{{"@type":"Recipe","name":"Soup","recipeYield":{makes},"recipeIngredient":["1 onion"]}}"#
            );
            assert_eq!(
                recipe_from_page(&page_with(&block))
                    .expect("a recipe")
                    .makes
                    .as_deref(),
                expected,
                "{makes}"
            );
        }
        // A line and a yield with no letter and no digit are left out; the recipe is read.
        let dashes = r#"{"@type":"Recipe","name":"Soup","recipeYield":"\u2014","recipeIngredient":["-----","1 onion","***"]}"#;
        let recipe = recipe_from_page(&page_with(dashes)).expect("a recipe");
        assert_eq!((recipe.makes, recipe.lines.len()), (None, 1));
        // A block that is no JSON is passed over, and the recipe of the next block is read.
        let two = format!(
            r#"<script type="application/ld+json">{{not json</script><script type="application/ld+json">{one}</script>"#
        );
        assert_eq!(
            recipe_from_page(two.as_bytes()).expect("a recipe").title,
            "Soup"
        );
        // A control character and a line break of a page are not in a title or a line.
        let dirty = recipe_json(
            "So\u{7}up\nof the\u{202e} day\u{200b}",
            &["1\tonion\u{0}".to_owned(), "  ".to_owned()],
        );
        let recipe = recipe_from_page(&page_with(&dirty)).expect("a recipe");
        assert_eq!(recipe.title, "So up of the day");
        assert_eq!(
            recipe
                .lines
                .iter()
                .map(|line| line.text.as_str())
                .collect::<Vec<_>>(),
            vec!["1 onion"]
        );
    }

    #[test]
    fn a_page_without_a_recipe_that_can_be_read_holds_no_recipe() {
        let one = "1 onion".to_owned();
        let pages: Vec<Vec<u8>> = vec![
            b"<html><body><h1>Fried rice</h1><p>Cook it.</p></body></html>".to_vec(),
            Vec::new(),
            vec![0xff, 0xfe, 0x00],
            page_with("{not json"),
            page_with(r#"{"@type":"Article","name":"Soup","recipeIngredient":["1 onion"]}"#),
            // A list of types without the type of a recipe.
            page_with(
                r#"{"@type":["Article","NewsArticle"],"name":"Soup","recipeIngredient":["1 onion"]}"#,
            ),
            page_with(r#"{"@type":[],"name":"Soup","recipeIngredient":["1 onion"]}"#),
            page_with(r#"{"@type":7,"name":"Soup","recipeIngredient":["1 onion"]}"#),
            page_with(r#"{"@type":"Recipe","recipeIngredient":["1 onion"]}"#),
            page_with(r#"{"@type":"Recipe","name":"Soup"}"#),
            page_with(r#"{"@type":"Recipe","name":"Soup","recipeIngredient":[]}"#),
            page_with(r#"{"@type":"Recipe","name":"Soup","recipeIngredient":[1, null, " "]}"#),
            page_with(r#"{"@type":"Recipe","name":"Soup","recipeIngredient":"1 onion"}"#),
            page_with(r#"{"@type":"Recipe","name":" ","recipeIngredient":["1 onion"]}"#),
            // A title and lines with no letter and no digit: a kept recipe has none such.
            page_with(r#"{"@type":"Recipe","name":"!!!","recipeIngredient":["1 onion"]}"#),
            page_with(r#"{"@type":"Recipe","name":"Soup","recipeIngredient":["-----", "***"]}"#),
            // A recipe in another kind of block is not read.
            format!(
                r#"<script type="text/plain">{}</script>"#,
                recipe_json("Soup", std::slice::from_ref(&one))
            )
            .into_bytes(),
            // A text that is longer than a recipe has: one more than the most.
            page_with(&recipe_json(
                &"t".repeat(TITLE_MAX + 1),
                std::slice::from_ref(&one),
            )),
            page_with(&recipe_json("Soup", &["l".repeat(LINE_MAX + 1)])),
            page_with(&recipe_json("Soup", &vec![one; LINES_MAX + 1])),
            page_with(&format!(
                r#"{{"@type":"Recipe","name":"Soup","recipeYield":"{}","recipeIngredient":["1 onion"]}}"#,
                "y".repeat(TITLE_MAX + 1)
            )),
        ];
        for page in pages {
            assert_eq!(
                recipe_from_page(&page),
                Err(PageError::NoRecipe),
                "{}",
                String::from_utf8_lossy(&page)
                    .chars()
                    .take(90)
                    .collect::<String>()
            );
        }
        // At the most, each is read.
        let at = recipe_from_page(&page_with(&recipe_json(
            &"t".repeat(TITLE_MAX),
            &vec!["l".repeat(LINE_MAX); LINES_MAX],
        )))
        .expect("a recipe");
        assert_eq!((at.title.len(), at.lines.len()), (TITLE_MAX, LINES_MAX));
    }

    #[test]
    fn a_block_that_is_deep_or_long_ends_the_reading_and_does_not_end_the_program() {
        // Deep: the reader of the JSON refuses it, and the block is passed over.
        let deep = format!("{}{}", "[".repeat(5_000), "]".repeat(5_000));
        assert_eq!(
            recipe_from_page(&page_with(&deep)),
            Err(PageError::NoRecipe)
        );
        // Long: more values than the reader looks at, with a recipe after them.
        let long = format!(
            "[{}{}]",
            "0,".repeat(VALUES_MAX),
            recipe_json("Soup", &["1 onion".to_owned()])
        );
        assert_eq!(
            recipe_from_page(&page_with(&long)),
            Err(PageError::NoRecipe)
        );
        // At the most values it is read: the list, the numbers and the recipe are the most.
        let at = format!(
            "[{}{}]",
            "0,".repeat(VALUES_MAX - 2),
            recipe_json("Soup", &["1 onion".to_owned()])
        );
        assert!(recipe_from_page(&page_with(&at)).is_ok());
        // With one value more, the recipe is past the most.
        let above = format!(
            "[{}{}]",
            "0,".repeat(VALUES_MAX - 1),
            recipe_json("Soup", &["1 onion".to_owned()])
        );
        assert_eq!(
            recipe_from_page(&page_with(&above)),
            Err(PageError::NoRecipe)
        );
        // A positive control: a few values before the recipe, and it is read.
        let short = format!(
            "[{}{}]",
            "0,".repeat(10),
            recipe_json("Soup", &["1 onion".to_owned()])
        );
        assert!(recipe_from_page(&page_with(&short)).is_ok());
    }

    #[test]
    fn only_an_address_of_the_open_web_is_public() {
        let public = [
            "93.184.216.34",
            "8.8.8.8",
            "2606:2800:220:1:248:1893:25c8:1946",
            // Beside each edge of a range that is not public.
            "100.63.255.255",
            "100.128.0.1",
            "1.0.0.1",
            "192.0.1.1",
            "198.17.255.255",
            "198.20.0.1",
            "223.255.255.255",
            "2001:1::1",
            "2003::1",
            "::ffff:8.8.8.8",
        ];
        let not_public = [
            "127.0.0.1",
            "10.0.0.5",
            "172.16.0.1",
            "192.168.1.10",
            "169.254.169.254",
            "0.0.0.0",
            "255.255.255.255",
            "224.0.0.1",
            "::1",
            "::",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "ff02::1",
            // Shared, kept and test ranges, and the first and the last of each edge.
            "100.64.0.1",
            "100.127.255.254",
            "0.1.2.3",
            "192.0.0.8",
            "198.18.0.1",
            "198.19.255.254",
            "240.0.0.1",
            // IPv6 outside the global range, and the ranges in it that carry an IPv4
            // address or are for documents.
            "64:ff9b::a00:5",
            "::127.0.0.1",
            "fec0::1",
            "2002:a00:5::1",
            "2001:0:1::1",
            "2001:db8::1",
            "::ffff:127.0.0.1",
            "::ffff:192.168.0.1",
        ];
        let ip = |text: &str| text.parse::<IpAddr>().expect("an address");
        for text in public {
            assert!(is_public(ip(text)), "{text}");
        }
        for text in not_public {
            assert!(!is_public(ip(text)), "{text}");
        }
        assert_eq!(public_only(&[ip("8.8.8.8")]), Ok(()));
        assert_eq!(
            public_only(&[]),
            Err(PageError::Unreachable("no site has this name"))
        );
        // One address of two that is not public refuses the name.
        assert_eq!(
            public_only(&[ip("8.8.8.8"), ip("10.0.0.5")]),
            Err(PageError::NotPublic)
        );
        assert_eq!(public_only(&[ip("127.0.0.1")]), Err(PageError::NotPublic));
    }

    /// A local server that answers each request with a status, a header line and a body.
    fn serve(status: u16, header: &'static str, body: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("address"));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                }
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\n{header}Content-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(&body);
            }
        });
        base
    }

    fn local() -> RecipeSite {
        RecipeSite {
            agent: agent(false),
            lookup: |_| vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
        }
    }

    #[test]
    fn a_page_is_got_and_a_redirect_an_error_and_a_page_that_is_too_large_are_refused() {
        let page = serve(200, "", PAGE.as_bytes().to_vec());
        let bytes = local().get(&format!("{page}/recipe")).expect("the page");
        assert_eq!(
            recipe_from_page(&bytes).expect("a recipe").title,
            "Weeknight Fried Rice"
        );

        // A redirect is not followed: the page behind it is not asked for.
        let moved = serve(302, "Location: http://127.0.0.1:1/other\r\n", Vec::new());
        assert_eq!(local().get(&moved), Err(PageError::Moved));
        for status in [404, 500] {
            let failed = serve(status, "", b"no".to_vec());
            assert_eq!(
                local().get(&failed),
                Err(PageError::Unreachable("the site answered with an error"))
            );
        }
        // The most is 4 mebibytes. At the most bytes the page is read; with one more it is
        // too large.
        assert_eq!(PAGE_MAX, 4_194_304);
        let most = usize::try_from(PAGE_MAX).expect("fits");
        let at = serve(200, "", vec![b' '; most]);
        assert_eq!(local().get(&at).expect("the page").len(), most);
        let above = serve(200, "", vec![b' '; most + 1]);
        assert_eq!(local().get(&above), Err(PageError::TooLarge));
        // No server at the address.
        assert_eq!(
            local().get("http://127.0.0.1:1/"),
            Err(PageError::Unreachable("the connection failed"))
        );
        // The reader of the program asks for HTTPS only.
        assert_eq!(
            RecipeSite::new().get(&page),
            Err(PageError::Unreachable("the connection failed"))
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_name_is_looked_up_first_and_one_that_is_not_public_gets_no_request() {
        // A server that counts what it gets. The reader of this test would reach it.
        let page = serve(200, "", PAGE.as_bytes().to_vec());
        let address = PageAddress::parse("https://kitchen.example.com/recipe").expect("an address");
        // The lookup of each case, and what the reader says. In no case is a page asked
        // for: the address is HTTPS and names no server of the test, so a request would
        // give "the connection failed", which no case gives.
        let cases: [(Lookup, PageError); 4] = [
            (
                |_| Vec::new(),
                PageError::Unreachable("no site has this name"),
            ),
            (
                |_| vec![IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5))],
                PageError::NotPublic,
            ),
            (
                |_| vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
                PageError::NotPublic,
            ),
            (
                |_| {
                    vec![
                        IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34)),
                        IpAddr::V6(Ipv6Addr::LOCALHOST),
                    ]
                },
                PageError::NotPublic,
            ),
        ];
        for (lookup, expected) in cases {
            let site = RecipeSite {
                agent: agent(false),
                lookup,
            };
            assert_eq!(site.recipe(&address).await, Err(expected));
        }
        // A positive control: with a public address of the lookup, the same reader goes on
        // to the page, and reads the recipe of the local server.
        let recipe = local()
            .read(&format!("{page}/recipe"), "kitchen.example.com")
            .expect("a recipe");
        assert_eq!(recipe.title, "Weeknight Fried Rice");
        // The lookup gets the name of the site of the address, and nothing else of it.
        let site = RecipeSite {
            agent: agent(false),
            lookup: |host| {
                assert_eq!(host, "kitchen.example.com");
                Vec::new()
            },
        };
        assert!(site.recipe(&address).await.is_err());
    }

    #[test]
    fn the_lookup_of_the_system_gives_the_addresses_of_a_name() {
        // The name of this computer needs no network, and is not of the open web.
        let addresses = system_lookup("localhost");
        assert!(addresses.iter().any(IpAddr::is_loopback), "{addresses:?}");
        assert_eq!(public_only(&addresses), Err(PageError::NotPublic));
        // The reader of the program uses this lookup.
        let of_the_program = (RecipeSite::new().lookup)("localhost");
        assert!(of_the_program.iter().any(IpAddr::is_loopback));
    }

    #[test]
    fn the_blocks_of_a_page_are_found_in_one_pass_and_a_deep_page_costs_no_more() {
        let html = r#"<SCRIPT TYPE="Application/LD+JSON" id=a>{"a":1}</Script><script>var x = "<script type=application/ld+json>";</script><script type='application/ld+json'>[2]</script><script type="application/ld+json">open"#;
        assert_eq!(ld_json_blocks(html), vec![r#"{"a":1}"#, "[2]", "open"]);
        assert!(ld_json_blocks("<script type=\"application/ld+json\"").is_empty());
        assert!(ld_json_blocks("no script here \u{e9}<scrip").is_empty());
        // A page of 400,000 open elements, which a tree of the page would take minutes to
        // build, and a recipe after them.
        let mut deep = "<div>".repeat(400_000);
        deep.push_str(r#"<script type="application/ld+json">{"@type":"Recipe","name":"Soup","recipeIngredient":["1 onion"]}</script>"#);
        let started = std::time::Instant::now();
        assert_eq!(
            recipe_from_page(deep.as_bytes()).expect("a recipe").title,
            "Soup"
        );
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
    }
}
