//! Finding a message: by the words in it and by what it was about.

mod meaning;
mod ollama;
mod words;

pub use self::meaning::{Answer, Meaning, MeaningError, Progress};
pub use self::ollama::{Ollama, USUAL_MODEL, USUAL_OLLAMA};
