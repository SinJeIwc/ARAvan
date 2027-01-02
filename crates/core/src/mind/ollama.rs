//! Ollama: the program that keeps the model and runs it. It listens on this
//! computer only, and everything we say goes to it and no further.

use std::time::Duration;

use serde_json::{Value, json};

use super::http::{self, Trouble};
use super::{Answered, Ask, Mind, MindError};

/// Where Ollama listens when nobody has said otherwise.
pub const USUAL_ADDRESS: &str = "http://127.0.0.1:11434";
/// The model the person has put on by our advice.
pub const USUAL_MODEL: &str = "qwen2.5:7b";
/// A model of seven billion on a computer without a good video card needs about
/// a minute for a day of talk. Longer than this and nobody waits any more.
const PATIENCE: Duration = Duration::from_secs(180);

pub struct Ollama {
    /// A host and a port, ready for a connection.
    place: String,
    model: String,
    /// How long the model may think. The tests make it short.
    pub patience: Duration,
}

impl Default for Ollama {
    fn default() -> Ollama {
        let usual = Ollama::new(USUAL_ADDRESS, USUAL_MODEL);
        usual.expect("the usual address is a good one")
    }
}

impl Ollama {
    /// `None` if this is not an address we can reach: we speak plain HTTP, and
    /// only with a program on this computer.
    pub fn new(address: &str, model: &str) -> Option<Ollama> {
        let place = place(address)?;
        let model = model.trim();
        match model.is_empty() {
            true => None,
            false => Some(Ollama {
                place,
                model: model.into(),
                patience: PATIENCE,
            }),
        }
    }

    pub fn place(&self) -> &str {
        &self.place
    }

    /// Ollama says in plain words what it does not like, and the one we hear
    /// most is that the model is not on this computer yet.
    fn refusal(&self, body: &Value) -> MindError {
        let said = body.get("error").and_then(Value::as_str);
        let Some(said) = said.map(str::trim).filter(|said| !said.is_empty()) else {
            return MindError::Nonsense;
        };
        match said.contains("not found") || said.contains("try pulling") {
            true => MindError::NoSuchModel(self.model.clone()),
            false => MindError::Refused(said.into()),
        }
    }
}

impl Mind for Ollama {
    fn answer<'a>(&'a self, ask: Ask) -> Answered<'a> {
        Box::pin(async move {
            let asked = json!({
                "model": self.model,
                "stream": false,
                // The same question twice had better give the same answer.
                "options": {
                    "temperature": 0.2,
                    "num_predict": ask.most_words.saturating_mul(3),
                },
                "messages": [
                    { "role": "system", "content": ask.rules },
                    { "role": "user", "content": ask.talk },
                ],
            });
            let asked = asked.to_string();
            // The question holds what friends have written, so nothing about
            // it goes to the log, not even how long it was.
            let said = http::post(&self.place, "/api/chat", asked.as_bytes(), self.patience);
            let said = said.await.map_err(|trouble| match trouble {
                Trouble::Silent => MindError::Silent,
                Trouble::TooSlow => MindError::TooSlow,
                Trouble::Nonsense => MindError::Nonsense,
            })?;
            let body: Value = serde_json::from_slice(&said.body).unwrap_or(Value::Null);
            if said.status != 200 {
                return Err(self.refusal(&body));
            }
            let text = body
                .get("message")
                .and_then(|message| message.get("content"));
            let text = text.and_then(Value::as_str).unwrap_or_default().trim();
            match text.is_empty() {
                true => Err(MindError::Nonsense),
                false => Ok(text.into()),
            }
        })
    }

    fn model(&self) -> &str {
        &self.model
    }
}

/// The host and the port out of an address. A port that nobody named is the
/// usual one of the web, because we make nothing up about where to knock.
fn place(address: &str) -> Option<String> {
    let rest = address.trim().strip_prefix("http://")?;
    let rest = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let is_plain = !rest.is_empty() && !rest.starts_with(':');
    if !is_plain || rest.chars().any(char::is_whitespace) {
        return None;
    }
    // A name in brackets is that of IPv6, and a colon in it is not a port.
    let has_port = match rest.rsplit_once(':') {
        Some((_, port)) => !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()),
        None => false,
    };
    let (host, port) = match has_port {
        true => rest.rsplit_once(':').unwrap_or((rest, "80")),
        false => (rest, "80"),
    };
    // The question holds what friends have written, and the promise is that
    // it does not leave this computer. A model somewhere else would break
    // that promise quietly, with nobody to notice, so an address that leads
    // anywhere else is refused outright rather than trusted to be a friend's
    // own server.
    if !is_here(host) {
        return None;
    }
    match has_port {
        true => Some(rest.into()),
        false => Some(format!("{host}:{port}")),
    }
}

/// Whether a host is this very computer. Only that is allowed to answer.
fn is_here(host: &str) -> bool {
    let bare = host.strip_prefix('[').and_then(|h| h.strip_suffix(']'));
    let bare = bare.unwrap_or(host);
    if bare.eq_ignore_ascii_case("localhost") {
        return true;
    }
    match bare.parse::<std::net::IpAddr>() {
        Ok(address) => address.is_loopback(),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_becomes_a_place_to_knock_at() {
        assert_eq!(place("http://127.0.0.1:11434").unwrap(), "127.0.0.1:11434");
        let trimmed = place(" http://localhost:11434/ ").unwrap();
        assert_eq!(trimmed, "localhost:11434");
        assert_eq!(place("http://localhost").unwrap(), "localhost:80");
        assert_eq!(place("http://[::1]:11434").unwrap(), "[::1]:11434");
        for wrong in [
            "",
            "localhost:11434",
            "https://localhost",
            "http://",
            "http:// x",
        ] {
            assert!(place(wrong).is_none(), "{wrong}");
        }
    }

    /// The talk of friends goes to a model on this computer and nowhere
    /// else. An address that leads elsewhere is not a model we know: it is
    /// somebody else's server, and the program refuses it instead of sending
    /// the channel there.
    #[test]
    fn a_model_somewhere_else_is_refused() {
        for away in [
            "http://example.com:11434",
            "http://192.168.1.50:11434",
            "http://10.0.0.3",
            "http://[2001:db8::1]:11434",
            "http://0.0.0.0:11434",
        ] {
            assert!(place(away).is_none(), "{away}");
        }
        for here in [
            "http://127.0.0.1:11434",
            "http://127.4.5.6:11434",
            "http://LocalHost:11434",
            "http://[::1]:11434",
        ] {
            assert!(place(here).is_some(), "{here}");
        }
    }
}
