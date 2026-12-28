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

/// Russian and Greek letters that look like Latin ones.
const DOUBLES: &str = "асԁеһіјӏорԛѕԝхуѵАВЕЅІЈКМНОРСТУХԚԜαικνορυΑΒΕΖΗΙΚΜΝΟΡΤΥΧ";

/// The site that a link leads to, the way it is written.
pub fn site(link: &str) -> &str {
    let address = link.split_once("://").map_or("", |(_, address)| address);
    let end = address.find(['/', '\\', '?', '#']);
    let site = &address[..end.unwrap_or(address.len())];
    let site = site.rsplit_once('@').map_or(site, |(_, site)| site);
    match site.find(']') {
        Some(end) => &site[..=end],
        None => site.split(':').next().unwrap_or(site),
    }
}

/// Whether the site may only look like another one: `gооgle.com` with Russian
/// letters in the middle, or `аррӏе.com` with nothing but Russian ones.
pub fn is_disguised(site: &str) -> bool {
    // A browser takes all of these for a dot.
    let parts = site.split(['.', '\u{3002}', '\u{ff0e}', '\u{ff61}']);
    let parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
    let is_latin_place = parts.last().is_some_and(|last| last.is_ascii());
    parts.iter().any(|part| {
        let letters = || part.chars().filter(|c| c.is_alphabetic());
        let has_foreign = letters().any(|c| !is_latin(c));
        let has_latin = letters().any(is_latin);
        let is_double = is_latin_place && letters().all(|c| DOUBLES.contains(c));
        has_foreign && (has_latin || is_double)
    })
}

fn is_latin(c: char) -> bool {
    c.is_ascii_alphabetic() || matches!(c, '\u{c0}'..='\u{24f}' | '\u{1e00}'..='\u{1eff}')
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
    fn site_is_where_the_browser_goes() {
        for (link, expected) in [
            ("https://ya.ru", "ya.ru"),
            ("https://ya.ru:8080/a@b.c", "ya.ru"),
            ("https://ya.ru?a=/@b.c", "ya.ru"),
            ("https://ya.ru#@b.c", "ya.ru"),
            // For a browser this is one more slash.
            (r"https://ya.ru\@b.c", "ya.ru"),
            ("https://ya.ru@b.c/", "b.c"),
            ("https://ya.ru:80@b.c:90", "b.c"),
            ("http://[::1]:80/", "[::1]"),
        ] {
            assert_eq!(site(link), expected, "{link}");
        }
    }

    #[test]
    fn letters_of_another_alphabet_give_a_disguise_away() {
        for site in [
            "g\u{43e}ogle.com",
            "www.G\u{41e}OGLE.com",
            "p\u{430}ypal.com.ya.ru",
            // Dots are different, too.
            "ya.ru\u{3002}p\u{430}ypal\u{ff0e}com",
            // Latin, but not from this alphabet.
            "\u{261}oogle.com",
            "g\u{3bf}ogle.com",
            // Not a single Latin letter in the name.
            "\u{430}\u{440}\u{440}\u{4cf}\u{435}.com",
            "\u{421}\u{41e}\u{421}\u{410}.com",
            "\u{43e}\u{440}\u{435}-24.com.",
        ] {
            assert!(is_disguised(site), "{site}");
        }
        for site in [
            "ya.ru",
            "localhost",
            "[::1]",
            "10.0.0.1",
            "münchen.de",
            "xn--e1afmkfd.xn--p1ai",
            "пример.рф",
            "почта.example.com",
            "сор.рф",
            "топ-10.com",
            "",
            "..",
        ] {
            assert!(!is_disguised(site), "{site}");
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
