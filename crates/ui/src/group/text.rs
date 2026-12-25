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

/// Those of the names that are really in the text and not inside a link. They
/// never overlap: Windows ends the program when parts of a text do.
pub fn free<'a>(
    text: &str,
    names: &'a [Range<usize>],
    links: &[Range<usize>],
) -> impl Iterator<Item = &'a Range<usize>> {
    let mut end = 0;
    names.iter().filter(move |name| {
        let mut links = links.iter();
        let is_free = links.all(|link| name.end <= link.start || link.end <= name.start);
        let is_name = is_free && end <= name.start && text.get((*name).clone()).is_some();
        if is_name {
            end = name.end;
        }
        is_name
    })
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
    fn name_in_a_link_is_not_a_name() {
        let text = "https://a.b/@Аня и @Аня";
        let (inside, outside) = (12..19, 23..30);
        assert_eq!(
            (&text[inside.clone()], &text[outside.clone()]),
            ("@Аня", "@Аня")
        );
        // The rest are nonsense.
        let names = [inside, outside.clone(), 23..900, 14..20, 25..30];
        let found: Vec<_> = free(text, &names, &links(text)).collect();
        assert_eq!(found, [&outside]);
    }

    #[test]
    fn names_do_not_overlap() {
        let text = "@Боря @Аня, @Аня";
        let names = [0..17, 10..17, 0..9, 19..26, 19..26];
        let found: Vec<_> = free(text, &names, &[]).cloned().collect();
        assert_eq!(found, [0..17, 19..26]);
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
