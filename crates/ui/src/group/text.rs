//! Links inside a message.

use std::ops::Range;

/// Where the links are, by bytes. Only web addresses count: a click on
/// `file:` or on somebody's own scheme could start a program.
pub fn links(text: &str) -> Vec<Range<usize>> {
    let mut found = vec![];
    let mut from = 0;
    while let Some(start) = next_link(text, from) {
        let word = text[start..].split(ends_a_link).next().unwrap_or("");
        let end = start + trimmed(word).len();
        if has_an_address(&text[start..end]) {
            found.push(start..end);
        }
        from = start + word.len().max(1);
    }
    found
}

fn next_link(text: &str, from: usize) -> Option<usize> {
    let rest = text.get(from..)?;
    let found = ["https://", "http://"].map(|scheme| rest.find(scheme));
    let start = from + found.into_iter().flatten().min()?;
    // `xhttp://` is a word and not a link.
    let glued = text[..start].ends_with(char::is_alphanumeric);
    match glued {
        true => next_link(text, start + 1),
        false => Some(start),
    }
}

fn ends_a_link(c: char) -> bool {
    c.is_whitespace() || c.is_control() || "<>\"«»`".contains(c)
}

/// Without the punctuation of the sentence around the link.
fn trimmed(link: &str) -> &str {
    let mut link = link;
    loop {
        let shorter = link.trim_end_matches(['.', ',', ':', ';', '!', '?', '\'', '…']);
        let unpaired = |open, close| {
            shorter.ends_with(close)
                && shorter.matches(close).count() > shorter.matches(open).count()
        };
        let shorter = match unpaired('(', ')') || unpaired('[', ']') {
            true => &shorter[..shorter.len() - 1],
            false => shorter,
        };
        if shorter.len() == link.len() {
            return link;
        }
        link = shorter;
    }
}

fn has_an_address(link: &str) -> bool {
    let address = link.split_once("://").map_or("", |(_, address)| address);
    address.starts_with(|c: char| c.is_alphanumeric() || c == '[')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<&str> {
        links(text).into_iter().map(|link| &text[link]).collect()
    }

    #[test]
    fn only_web_links_are_links() {
        assert_eq!(
            found("смотри https://ya.ru/a?b=1#c и http://localhost:80"),
            ["https://ya.ru/a?b=1#c", "http://localhost:80"]
        );
        assert_eq!(found("https://пример.рф/путь"), ["https://пример.рф/путь"]);
        for text in [
            "file:///C:/Windows/calc.exe",
            "javascript:alert(1)",
            "http://",
            "https:// ya.ru",
            "ftp://ya.ru",
            "ya.ru",
            "xhttp://ya.ru",
            "",
        ] {
            assert!(found(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn punctuation_around_a_link_stays_outside() {
        for (text, link) in [
            ("Вот https://ya.ru.", "https://ya.ru"),
            ("(https://ya.ru)", "https://ya.ru"),
            ("«https://ya.ru», да?", "https://ya.ru"),
            ("https://ya.ru/a_(b)", "https://ya.ru/a_(b)"),
            ("см. (https://ya.ru/a_(b)).", "https://ya.ru/a_(b)"),
            ("https://ya.ru/?!", "https://ya.ru/"),
            ("a\nhttps://ya.ru\nb", "https://ya.ru"),
        ] {
            assert_eq!(found(text), [link], "{text}");
        }
        assert_eq!(found("https://a.ru,https://b.ru").len(), 1);
    }
}
