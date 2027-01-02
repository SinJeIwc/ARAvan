//! The model that answers on this computer. It is another program standing
//! next to ours, and whatever we tell it stays on this machine: no question and
//! no answer ever goes to the internet or to the friends.
//!
//! Everything here is one thin layer. It knows nothing about the group, the
//! history or the disk: it is given words and it brings words back. What to ask
//! about is decided in [`crate::api`], where the history is.

mod http;
mod ollama;
#[cfg(test)]
mod tests;

use std::future::Future;
use std::pin::Pin;

pub use self::ollama::{Ollama, USUAL_ADDRESS, USUAL_MODEL};

/// What we want of the model.
pub struct Ask {
    /// How to behave, in our words and not the person's.
    pub rules: String,
    /// Everything the model may lean on, and the question itself.
    pub talk: String,
    /// About so many words we want back.
    pub most_words: u32,
}

/// Why there is no answer. Nothing here carries what friends have written: such
/// a trouble is shown and also written down, and texts do not go into a log.
#[derive(Debug, thiserror::Error)]
pub enum MindError {
    #[error("no model answers on this computer")]
    Silent,
    #[error("the model `{0}` is not on this computer")]
    NoSuchModel(String),
    #[error("the model has been thinking for too long")]
    TooSlow,
    #[error("what came back is not an answer")]
    Nonsense,
    #[error("the model refuses: {0}")]
    Refused(String),
    #[error("there is no question to ask")]
    NoQuestion,
}

/// An answer on its way. Thinking takes seconds, so nobody holds anything while
/// waiting for it.
pub type Answered<'a> = Pin<Box<dyn Future<Output = Result<String, MindError>> + Send + 'a>>;

/// Whoever can answer a question in words. The tests put their own in here, so
/// they need neither a model nor a network.
pub trait Mind: Send + Sync {
    fn answer<'a>(&'a self, ask: Ask) -> Answered<'a>;

    /// What the model is called, for the words that explain a trouble.
    fn model(&self) -> &str;
}

/// A computer where nobody has put a model on. Everything else works as before.
pub struct NoMind;

impl Mind for NoMind {
    fn answer<'a>(&'a self, _: Ask) -> Answered<'a> {
        Box::pin(std::future::ready(Err(MindError::Silent)))
    }

    fn model(&self) -> &str {
        USUAL_MODEL
    }
}
