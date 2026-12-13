//! Meanings from a translation server the learner runs (#463), for the heard
//! words the app has none for. Opt-in: with `translate_url` empty (the default)
//! nothing is sent; otherwise only those words go there, in one request, in
//! LibreTranslate's shape (`POST {translate_url}/translate`).

use super::remote::{explain, send};
use anyhow::{Result, anyhow, bail};
use std::time::Duration;

/// Longest wait for the whole answer: the list of words waits for it.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, PartialEq)]
pub struct Translator {
    url: String,
    timeout: Duration,
}

impl Translator {
    /// The server at `url`, or None when it is empty.
    pub fn new(url: &str) -> Option<Translator> {
        let url = url.trim().trim_end_matches('/');
        (!url.is_empty()).then(|| Translator { url: url.to_string(), timeout: ANSWER_TIMEOUT })
    }

    /// What each of `words` means, in their order; None for one the server
    /// hands back as it was, which is what it does with a word it does not know.
    pub fn meanings(&self, words: &[&str], from: &str, to: &str) -> Result<Vec<Option<String>>> {
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let url = format!("{}/translate", self.url);
        let body = serde_json::json!({ "q": words, "source": from, "target": to, "format": "text" }).to_string();
        let reply =
            send(&url, self.timeout, |a| a.post(&url).header("Content-Type", "application/json").send(body.as_bytes()))
                .and_then(|mut r| r.body_mut().read_to_string())
                .map_err(|e| explain("translation", e, &url, self.timeout))?;
        let meanings = translations(&reply)?;
        if meanings.len() != words.len() {
            bail!("translation server answered {} words out of {}", meanings.len(), words.len());
        }
        Ok(words.iter().zip(meanings).map(|(word, meaning)| usable(word, &meaning)).collect())
    }
}

/// `meaning` when it says something about `word`: "ostad" for "ostad's" does not.
fn usable(word: &str, meaning: &str) -> Option<String> {
    let meaning = meaning.trim();
    let bare = |text: &str| {
        let text = text.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
        text.strip_suffix("'s").map(str::to_string).unwrap_or(text)
    };
    let same = bare(meaning) == bare(word);
    (!meaning.is_empty() && !same && !meaning.chars().any(char::is_control)).then(|| meaning.to_string())
}

/// The texts of a `{"translatedText": […]}` reply.
fn translations(reply: &str) -> Result<Vec<String>> {
    let json: serde_json::Value =
        serde_json::from_str(reply).map_err(|e| anyhow!("translation server reply is not JSON ({e}): {reply:.120}"))?;
    json.get("translatedText")
        .and_then(|t| serde_json::from_value(t.clone()).ok())
        .ok_or_else(|| anyhow!("translation server reply has no list in \"translatedText\": {reply:.120}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::remote::tests::server;

    fn json(body: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[test]
    fn an_empty_address_is_no_server() {
        assert_eq!(Translator::new(""), None);
        assert_eq!(Translator::new("  "), None);
    }

    #[test]
    fn the_unknown_words_go_in_one_request_and_nothing_else_does() {
        let (base, rx) = server(json(r#"{"translatedText":["corvo","zarch","Ostad"]}"#), Duration::ZERO);
        let t = Translator::new(&format!("{base}/")).unwrap();
        let got = t.meanings(&["raven", "zarch", "ostad's"], "en", "pt-BR").unwrap();
        assert_eq!(got, [Some("corvo".to_string()), None, None], "a word handed back as it was has no meaning");
        let req = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(req.starts_with("POST /translate "), "{req:.80}");
        let body: serde_json::Value = serde_json::from_str(req.split_once("\r\n\r\n").unwrap().1).unwrap();
        let want = serde_json::json!({"q": ["raven", "zarch", "ostad's"], "source": "en", "target": "pt-BR", "format": "text"});
        assert_eq!(body, want);
    }

    #[test]
    fn no_word_to_ask_about_sends_nothing() {
        let (base, rx) = server(json("{}"), Duration::ZERO);
        assert!(Translator::new(&base).unwrap().meanings(&[], "en", "pt-BR").unwrap().is_empty());
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
    }

    #[test]
    fn a_server_that_is_down_or_slow_gives_up_in_time() {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let down = Translator::new(&format!("http://127.0.0.1:{port}")).unwrap();
        let err = format!("{:#}", down.meanings(&["raven"], "en", "pt-BR").unwrap_err());
        assert!(err.contains("translation server") && err.contains("did not answer"), "{err}");

        let (base, _rx) = server(json("{}"), Duration::from_secs(5));
        let slow = Translator { timeout: Duration::from_secs(1), ..Translator::new(&base).unwrap() };
        let started = std::time::Instant::now();
        let err = format!("{:#}", slow.meanings(&["raven"], "en", "pt-BR").unwrap_err());
        assert!(err.contains("took longer than 1 s"), "{err}");
        assert!(started.elapsed() < Duration::from_secs(4));
    }

    #[test]
    fn a_reply_that_does_not_fit_the_words_is_an_error_not_a_meaning() {
        for reply in [r#"{"translatedText":["um"]}"#, r#"{"translatedText":"um"}"#, r#"{"error":"no"}"#, "<html>"] {
            let (base, _rx) = server(json(reply), Duration::ZERO);
            assert!(Translator::new(&base).unwrap().meanings(&["one", "two"], "en", "pt-BR").is_err(), "{reply}");
        }
    }
}
