//! Looks for releases on GitHub and fetches them. All that GitHub learns is
//! the address of this computer, which it learns from any page as well.

use std::sync::Arc;
use std::time::Duration;

use ed25519_dalek::VerifyingKey;
use reqwest::{Client, Response};
use rustls::ClientConfig;
use rustls_platform_verifier::BuilderVerifierExt as _;
use semver::Version;
use tokio::time::timeout;

use crate::keys;
use crate::release::{MOST_BYTES, Part, Refusal, Release, SEALED, unseal};

const REPOSITORY: &str = "https://github.com/SinJeIwc/ARAvan";
/// The download is over when nothing has come for so long.
const PATIENCE: Duration = Duration::from_secs(30);

#[derive(Debug, thiserror::Error)]
pub enum Trouble {
    #[error("github does not answer: {0}")]
    Network(#[from] reqwest::Error),
    #[error("nothing has come for too long")]
    Silence,
    #[error(transparent)]
    Refused(#[from] Refusal),
    #[error("something else came instead of the program")]
    NotThat,
}

#[derive(Clone)]
pub struct Shop {
    client: Client,
    /// Of the repository, without a slash at the end.
    page: String,
    keys: Vec<VerifyingKey>,
}

/// A release that is newer than the program.
#[derive(Clone)]
pub struct Found {
    pub release: Release,
    pub sealed: Vec<u8>,
}

/// Where a person can read about a release and take it by hand.
pub fn page(version: &Version) -> String {
    format!("{REPOSITORY}/releases/tag/v{version}")
}

impl Shop {
    /// `None` if nobody can sign releases yet, or if whoever runs the program
    /// has built it themselves.
    pub fn github() -> Option<Shop> {
        let is_released = option_env!("ARAVAN_RELEASE").is_some();
        let keys = keys::ours();
        if !is_released || keys.is_empty() {
            return None;
        }
        Shop::open(REPOSITORY.into(), keys, true)
    }

    /// Any other place that looks like GitHub, for tests.
    pub fn at(page: String, keys: Vec<VerifyingKey>) -> Option<Shop> {
        Shop::open(page, keys, false)
    }

    fn open(page: String, keys: Vec<VerifyingKey>, only_https: bool) -> Option<Shop> {
        // It is old-fashioned about computers of the future, but everybody may
        // see a release, and only the signature makes it ours.
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let tls = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .ok()?
            .with_platform_verifier()
            .ok()?
            .with_no_client_auth();
        let client = Client::builder()
            .tls_backend_preconfigured(tls)
            .https_only(only_https)
            .user_agent("ARAvan")
            .connect_timeout(PATIENCE)
            .read_timeout(PATIENCE);
        Some(Shop {
            client: client.build().ok()?,
            page,
            keys,
        })
    }

    pub fn keys(&self) -> &[VerifyingKey] {
        &self.keys
    }

    /// The newest release, unless we have it already.
    pub async fn look(&self, running: &Version) -> Result<Option<Found>, Trouble> {
        let page = format!("{}/releases/latest/download/{SEALED}", self.page);
        let answer = self.client.get(page).send().await?;
        // There has been no release yet, or it was taken back.
        if answer.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let sealed = receive(answer.error_for_status()?, MOST_BYTES as u64, |_| {}).await?;
        let release = unseal(&sealed, &self.keys)?;
        Ok((release.version > *running).then_some(Found { release, sealed }))
    }

    /// `heard` is told how many bytes have come.
    pub async fn fetch(
        &self,
        found: &Found,
        part: &Part,
        heard: impl FnMut(u64),
    ) -> Result<Vec<u8>, Trouble> {
        let (version, file) = (&found.release.version, &part.file);
        let page = format!("{}/releases/download/v{version}/{file}", self.page);
        let answer = self.client.get(page).send().await?.error_for_status()?;
        let bytes = receive(answer, part.size, heard).await?;
        match part.fits(&bytes) {
            true => Ok(bytes),
            false => Err(Trouble::NotThat),
        }
    }
}

async fn receive(
    mut answer: Response,
    most: u64,
    mut heard: impl FnMut(u64),
) -> Result<Vec<u8>, Trouble> {
    let mut bytes = vec![];
    loop {
        let piece = timeout(PATIENCE, answer.chunk()).await;
        let Some(piece) = piece.map_err(|_| Trouble::Silence)?? else {
            return Ok(bytes);
        };
        bytes.extend_from_slice(&piece);
        if bytes.len() as u64 > most {
            return Err(Trouble::NotThat);
        }
        heard(bytes.len() as u64);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything goes over https, whatever anybody answers.
    #[tokio::test]
    async fn plain_http_is_refused() {
        let shop = Shop::open("http://127.0.0.1:1".into(), vec![], true).unwrap();
        let Err(Trouble::Network(refusal)) = shop.look(&Version::new(0, 1, 0)).await else {
            panic!("it was asked");
        };
        assert!(refusal.is_builder(), "{refusal:?}");
    }

    #[test]
    fn whoever_builds_the_program_renews_it() {
        assert_eq!(
            Shop::github().is_some(),
            option_env!("ARAVAN_RELEASE").is_some() && !keys::ours().is_empty()
        );
    }
}
