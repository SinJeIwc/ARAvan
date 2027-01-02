//! The model that counts meanings, as it runs on this very computer.
//!
//! Ollama is a program that a person installs themselves. It keeps models and
//! answers over HTTP on the loopback, so nothing of the talk leaves the
//! computer. If it is not running, or the model is not downloaded, the search
//! by meaning simply does not work and the search by words stays.

use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};

use super::meaning::{Answer, Meaning, MeaningError};

/// Where Ollama listens when nobody has moved it. This computer only: the talk
/// of the group has no business going anywhere else.
pub const USUAL_OLLAMA: &str = "http://127.0.0.1:11434";

/// A model that counts meanings in many languages, Russian among them. The
/// person downloads it with `ollama pull bge-m3`.
pub const USUAL_MODEL: &str = "bge-m3";

/// A model that is not in a hurry: on a computer without a good video card it
/// chews through a batch for half a minute.
const PATIENCE: Duration = Duration::from_secs(120);

pub struct Ollama {
    /// `Err` if this computer would not even let us make one. We do not go on
    /// without it: a client made some other way might have a proxy behind it,
    /// and the talk of the group would go to a stranger.
    client: Result<Client, String>,
    /// Without the slash at the end.
    address: String,
    model: String,
}

#[derive(Serialize)]
struct Asked<'a> {
    model: &'a str,
    input: Vec<String>,
}

#[derive(Deserialize)]
struct Answered {
    embeddings: Vec<Vec<f32>>,
}

impl Ollama {
    /// `address` has to be on this computer, and `model` has to be one that
    /// counts meanings: the ones that write answers cannot do it.
    pub fn new(address: &str, model: &str) -> Ollama {
        Ollama {
            client: Client::builder()
                .timeout(PATIENCE)
                // There is no proxy between this program and itself, and a
                // system-wide one would send the talk to a stranger.
                .no_proxy()
                .build()
                .map_err(|e| e.to_string()),
            address: address.trim_end_matches('/').to_string(),
            model: model.to_string(),
        }
    }

    /// Ollama where it usually is, with the model we usually ask for.
    pub fn usual() -> Ollama {
        Ollama::new(USUAL_OLLAMA, USUAL_MODEL)
    }
}

impl Meaning for Ollama {
    fn model(&self) -> String {
        self.model.clone()
    }

    fn measure<'a>(
        &'a self,
        texts: Vec<String>,
    ) -> Answer<'a, Result<Vec<Vec<f32>>, MeaningError>> {
        Box::pin(async move {
            let how_many = texts.len();
            let asked = Asked {
                model: &self.model,
                input: texts,
            };
            let client = self
                .client
                .as_ref()
                .map_err(|e| MeaningError::Away(e.clone()))?;
            let url = format!("{}/api/embed", self.address);
            let answer = client.post(url).json(&asked).send().await;
            // Whatever it says about itself, not a word of the texts is in it.
            let answer = answer.map_err(|e| MeaningError::Away(e.to_string()))?;
            if answer.status() == reqwest::StatusCode::NOT_FOUND {
                return Err(MeaningError::NoModel(self.model.clone()));
            }
            let answer = answer
                .error_for_status()
                .map_err(|e| MeaningError::Away(e.to_string()))?;
            let answered: Answered = answer.json().await.map_err(|_| MeaningError::Strange)?;
            if answered.embeddings.len() != how_many {
                return Err(MeaningError::Strange);
            }
            Ok(answered.embeddings)
        })
    }
}
