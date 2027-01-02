//! Just enough HTTP to ask one program that runs on this very computer. A
//! whole client with its own idea of the internet would be too much for that,
//! and we never leave the machine here.

use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;
use tokio::time::timeout;

/// An answer longer than this is not an answer to our question.
const MOST_BYTES: usize = 4 << 20;
/// The head of an answer is a few hundred bytes. Anything like this is a
/// program that talks to us in a language we do not know.
const MOST_HEAD_BYTES: usize = 64 << 10;

pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
}

/// Nobody is there, or whoever is there is not talking HTTP with us.
pub enum Trouble {
    /// No program answers at this place.
    Silent,
    /// It has not finished in time.
    TooSlow,
    /// Something came, and it makes no sense.
    Nonsense,
}

/// `place` is a host and a port, like `127.0.0.1:11434`.
pub async fn post(
    place: &str,
    path: &str,
    body: &[u8],
    patience: Duration,
) -> Result<Answer, Trouble> {
    match timeout(patience, talk(place, path, body)).await {
        Ok(answer) => answer,
        Err(_) => Err(Trouble::TooSlow),
    }
}

async fn talk(place: &str, path: &str, body: &[u8]) -> Result<Answer, Trouble> {
    let mut line = TcpStream::connect(place)
        .await
        .map_err(|_| Trouble::Silent)?;
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: {place}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let asked = async {
        line.write_all(head.as_bytes()).await?;
        line.write_all(body).await?;
        line.flush().await
    };
    asked.await.map_err(|_| Trouble::Silent)?;
    read_answer(&mut line).await
}

async fn read_answer(line: &mut TcpStream) -> Result<Answer, Trouble> {
    let mut seen = vec![];
    let mut piece = [0; 16 << 10];
    // The head first: the body may be read by the length it names.
    let end = loop {
        if let Some(end) = find(&seen, b"\r\n\r\n") {
            break end + 4;
        }
        if seen.len() > MOST_HEAD_BYTES {
            return Err(Trouble::Nonsense);
        }
        match line.read(&mut piece).await {
            Ok(0) => return Err(Trouble::Nonsense),
            Ok(read) => seen.extend_from_slice(&piece[..read]),
            Err(_) => return Err(Trouble::Nonsense),
        }
    };
    let head = String::from_utf8_lossy(&seen[..end]).into_owned();
    let mut lines = head.lines();
    let status = status_of(lines.next().unwrap_or_default()).ok_or(Trouble::Nonsense)?;
    let mut length = None;
    let mut chunked = false;
    for field in lines {
        let Some((name, value)) = field.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if name.eq_ignore_ascii_case("content-length") {
            length = Some(value.parse::<usize>().map_err(|_| Trouble::Nonsense)?);
        }
        if name.eq_ignore_ascii_case("transfer-encoding") {
            chunked = value.eq_ignore_ascii_case("chunked");
        }
    }
    if length.is_some_and(|length| length > MOST_BYTES) {
        return Err(Trouble::Nonsense);
    }
    let mut body = seen.split_off(end);
    // Nothing more is coming: `Connection: close` ends the body with the line.
    while length.is_none_or(|length| body.len() < length) {
        if body.len() > MOST_BYTES {
            return Err(Trouble::Nonsense);
        }
        match line.read(&mut piece).await {
            Ok(0) => break,
            Ok(read) => body.extend_from_slice(&piece[..read]),
            Err(_) => return Err(Trouble::Nonsense),
        }
    }
    if let Some(length) = length {
        // Less than was promised is a torn answer, and we have waited enough.
        if body.len() < length {
            return Err(Trouble::Nonsense);
        }
        body.truncate(length);
    }
    if chunked {
        body = unchunk(&body).ok_or(Trouble::Nonsense)?;
    }
    Ok(Answer { status, body })
}

/// `HTTP/1.1 200 OK` is 200.
fn status_of(line: &str) -> Option<u16> {
    let mut parts = line.split(' ');
    let version = parts.next()?;
    if !version.starts_with("HTTP/") {
        return None;
    }
    parts.next()?.parse().ok()
}

/// A body that comes in pieces, each with its length written before it.
fn unchunk(body: &[u8]) -> Option<Vec<u8>> {
    let mut rest = body;
    let mut whole = vec![];
    loop {
        let end = find(rest, b"\r\n")?;
        let size = std::str::from_utf8(&rest[..end]).ok()?;
        // After the length there may be something about the piece itself.
        let size = size.split(';').next().unwrap_or_default().trim();
        let size = usize::from_str_radix(size, 16).ok()?;
        rest = rest.get(end + 2..)?;
        if size == 0 {
            return Some(whole);
        }
        if whole.len().saturating_add(size) > MOST_BYTES {
            return None;
        }
        whole.extend_from_slice(rest.get(..size)?);
        rest = rest.get(size + 2..)?;
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_in_pieces_becomes_one() {
        let whole = unchunk(b"4\r\n\xd0\x9a\xd0\xbe\r\n2\r\n\xd1\x82\r\n0\r\n\r\n");
        assert_eq!(String::from_utf8(whole.unwrap()).unwrap(), "Кот");
        assert_eq!(unchunk(b"0\r\n\r\n"), Some(vec![]));
        let named = unchunk(b"5;name=cat\r\nhello\r\n0\r\n\r\n");
        assert_eq!(named, Some(b"hello".to_vec()));
    }

    #[test]
    fn pieces_that_lie_about_themselves_end_in_nothing() {
        for nonsense in [
            &b""[..],
            &b"\r\n"[..],
            &b"zz\r\n"[..],
            // Says five bytes and brings three.
            &b"5\r\nabc"[..],
            &b"-1\r\n\r\n"[..],
            &b"ffffffffffffffff\r\n"[..],
            &[0xFF, b'\r', b'\n'][..],
        ] {
            assert!(unchunk(nonsense).is_none(), "{nonsense:?}");
        }
    }

    #[test]
    fn the_first_line_says_how_it_went() {
        assert_eq!(status_of("HTTP/1.1 200 OK"), Some(200));
        assert_eq!(status_of("HTTP/1.0 404 Not Found"), Some(404));
        assert_eq!(status_of("HTTP/1.1"), None);
        assert_eq!(status_of(""), None);
        assert_eq!(status_of("200 OK"), None);
        assert_eq!(status_of("HTTP/1.1 ok"), None);
    }
}
