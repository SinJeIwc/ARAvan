//! A model on this computer that we make up ourselves, so that the tests need
//! neither Ollama nor the internet.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;

use super::{Ask, Mind, MindError, Ollama};

/// What a made-up model answers to one question.
enum Says {
    Bytes(Vec<u8>),
    /// Nothing at all, until the asker gives up.
    Silence,
}

struct Fake {
    address: String,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Fake {
    /// Answers every question the same way and remembers what was asked.
    async fn open(says: Says) -> Fake {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(vec![]));
        let heard = asked.clone();
        tokio::spawn(async move {
            while let Ok((mut visitor, _)) = listener.accept().await {
                let mut seen = vec![0; 64 * 1024];
                let read = visitor.read(&mut seen).await.unwrap_or(0);
                let text = String::from_utf8_lossy(&seen[..read]).into_owned();
                heard.lock().unwrap().push(text);
                match &says {
                    Says::Bytes(bytes) => {
                        let _ = visitor.write_all(bytes).await;
                        let _ = visitor.shutdown().await;
                    }
                    // The line stays open and nothing ever comes down it.
                    Says::Silence => std::future::pending::<()>().await,
                }
            }
        });
        Fake { address, asked }
    }

    fn mind(&self) -> Ollama {
        Ollama::new(&self.address, "qwen2.5:7b").unwrap()
    }
}

/// An answer of Ollama, the way it really comes.
fn said(text: &str) -> Says {
    let body = serde_json::json!({
        "model": "qwen2.5:7b",
        "message": { "role": "assistant", "content": text },
        "done": true,
    });
    Says::Bytes(answer(200, &body.to_string()))
}

fn answer(status: u16, body: &str) -> Vec<u8> {
    let head = format!(
        "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    [head.as_bytes(), body.as_bytes()].concat()
}

fn ask() -> Ask {
    Ask {
        rules: "Отвечай по-русски.".into(),
        talk: "О чём говорили?".into(),
        most_words: 300,
    }
}

#[tokio::test]
async fn the_answer_comes_back_and_the_question_goes_to_the_chosen_model() {
    let fake = Fake::open(said("  Говорили о кино.\n")).await;
    let answer = fake.mind().answer(ask()).await.unwrap();
    assert_eq!(answer, "Говорили о кино.");
    let asked = fake.asked.lock().unwrap().join("\n");
    assert!(asked.starts_with("POST /api/chat "), "{asked}");
    assert!(asked.contains("\"qwen2.5:7b\""), "the model is named");
    assert!(asked.contains("О чём говорили?"), "the question is there");
}

#[tokio::test]
async fn a_computer_without_a_model_is_not_a_broken_one() {
    // Nobody listens there: the port is taken and given back at once.
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    let mind = Ollama::new(&address, "qwen2.5:7b").unwrap();
    let trouble = mind.answer(ask()).await.unwrap_err();
    assert!(matches!(trouble, MindError::Silent), "{trouble:?}");
}

#[tokio::test]
async fn a_model_that_is_not_put_on_is_told_apart() {
    let body = r#"{"error":"model 'qwen2.5:7b' not found, try pulling it first"}"#;
    let fake = Fake::open(Says::Bytes(answer(404, body))).await;
    let trouble = fake.mind().answer(ask()).await.unwrap_err();
    let MindError::NoSuchModel(name) = trouble else {
        panic!("not about the model: {trouble:?}");
    };
    assert_eq!(name, "qwen2.5:7b");
}

#[tokio::test]
async fn nonsense_instead_of_an_answer_is_a_trouble_and_not_a_crash() {
    for body in [
        "",
        "{",
        "null",
        "[1, 2, 3]",
        r#"{"message":{"content":""}}"#,
        r#"{"message":{"content":"   \n  "}}"#,
        r#"{"message":42}"#,
        r#"{"done":true}"#,
    ] {
        let fake = Fake::open(Says::Bytes(answer(200, body))).await;
        let trouble = fake.mind().answer(ask()).await.unwrap_err();
        assert!(
            matches!(trouble, MindError::Nonsense),
            "{body}: {trouble:?}"
        );
    }
}

#[tokio::test]
async fn bytes_that_are_not_http_at_all_do_not_stop_us() {
    for nonsense in [
        &b"hello"[..],
        &b"HTTP/1.1\r\n\r\n"[..],
        &b"HTTP/1.1 200 OK\r\nContent-Length: nine\r\n\r\n{}"[..],
        &b"HTTP/1.1 200 OK\r\nContent-Length: 99999\r\n\r\n{}"[..],
        &[0xFF; 300][..],
    ] {
        let fake = Fake::open(Says::Bytes(nonsense.to_vec())).await;
        let trouble = fake.mind().answer(ask()).await.unwrap_err();
        assert!(matches!(trouble, MindError::Nonsense), "{trouble:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_model_that_thinks_too_long_is_let_go() {
    let fake = Fake::open(Says::Silence).await;
    let mut mind = fake.mind();
    mind.patience = Duration::from_secs(90);
    let trouble = mind.answer(ask()).await.unwrap_err();
    assert!(matches!(trouble, MindError::TooSlow), "{trouble:?}");
}

#[test]
fn an_address_we_cannot_reach_is_refused_at_once() {
    assert!(Ollama::new("https://example.com", "qwen2.5:7b").is_none());
    assert!(Ollama::new("", "qwen2.5:7b").is_none());
    assert!(Ollama::new("http://", "qwen2.5:7b").is_none());
    assert!(Ollama::new("http://127.0.0.1:11434", "").is_none());
    let usual = Ollama::new("http://127.0.0.1:11434", "qwen2.5:7b").unwrap();
    assert_eq!(usual.place(), "127.0.0.1:11434");
    // A slash at the end and no port are the same address.
    let plain = Ollama::new("http://localhost/", "qwen2.5:7b").unwrap();
    assert_eq!(plain.place(), "localhost:80");
}
