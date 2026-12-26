//! Looks words up at FreeDictionaryAPI.com, which serves Wiktionary's content. It needs no key.
//!
//! Its terms ask for visible credit to FreeDictionaryAPI.com and a link to the Wiktionary page.
//! The popup shows both.

use std::time::Duration;

use reqwest::{Client, StatusCode, Url};
use serde::{Deserialize, Serialize};

const SERVICE: &str = "https://freedictionaryapi.com/";
const WIKTIONARY: &str = "https://en.wiktionary.org/";
/// Used if the reply names no licence.
const LICENCE: &str = "CC BY-SA 4.0";
const TIMEOUT: Duration = Duration::from_secs(8);
/// Far above the longest entries, which are under 100 KB.
const MAX_BYTES: usize = 4 * 1024 * 1024;
// The page shows fewer than these until More is pressed.
const MAX_PARTS: usize = 12;
const MAX_MEANINGS: usize = 10;
const MAX_SYNONYMS: usize = 5;
const MAX_CHARS: usize = 300;

/// What the popup shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub word: String,
    pub pronunciation: Option<String>,
    pub parts: Vec<Part>,
    /// The licence of the text, such as `CC BY-SA 4.0`.
    pub licence: String,
    /// The Wiktionary page. Always an https link to wiktionary.org.
    #[serde(skip)]
    pub link: String,
}

/// The word as one part of speech. Never without a meaning.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub part_of_speech: String,
    pub meanings: Vec<Meaning>,
    pub synonyms: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Meaning {
    pub definition: String,
    pub example: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DictionaryError {
    NoEntry,
    Offline,
    RateLimit,
    Timeout,
    Unavailable,
}

impl DictionaryError {
    pub fn message(self, term: &str) -> String {
        match self {
            Self::NoEntry => format!("No entry found for “{term}”."),
            Self::Offline => "Can't reach the dictionary. Check your internet connection.".into(),
            Self::RateLimit => {
                "The dictionary's hourly limit is used up. It resets at the next full hour.".into()
            }
            Self::Timeout => "The dictionary took too long to answer. Try again.".into(),
            Self::Unavailable => "The dictionary is having a problem. Try again later.".into(),
        }
    }
}

pub async fn look_up(term: &str) -> Result<Entry, DictionaryError> {
    look_up_at(SERVICE, TIMEOUT, term).await
}

async fn look_up_at(
    service: &str,
    timeout: Duration,
    term: &str,
) -> Result<Entry, DictionaryError> {
    let client = Client::builder()
        .user_agent(concat!("Hover/", env!("CARGO_PKG_VERSION")))
        .timeout(timeout)
        .build()
        .map_err(|_| DictionaryError::Unavailable)?;
    for word in spellings(term) {
        let reply = fetch(&client, service, &word).await?;
        if let Some(entry) = pick(reply, &word) {
            return Ok(entry);
        }
    }
    Err(DictionaryError::NoEntry)
}

/// The spellings to try. The service tells capitals apart, so `Serendipity` at the start of a
/// sentence has no entry, while `Paris` has one only with its capital.
fn spellings(term: &str) -> Vec<String> {
    let term = term.replace('’', "'");
    let lower = term.to_lowercase();
    if lower == term {
        vec![term]
    } else {
        vec![term, lower]
    }
}

fn address(service: &str, word: &str) -> Option<Url> {
    let mut url = Url::parse(service).ok()?;
    url.path_segments_mut()
        .ok()?
        .pop_if_empty()
        // Encodes the word, a slash included, so it stays one part of the path.
        .extend(["api", "v1", "entries", "en", word]);
    Some(url)
}

async fn fetch(client: &Client, service: &str, word: &str) -> Result<Reply, DictionaryError> {
    let url = address(service, word).ok_or(DictionaryError::Unavailable)?;
    let failed = |error: reqwest::Error| {
        if error.is_timeout() {
            DictionaryError::Timeout
        } else {
            DictionaryError::Offline
        }
    };
    let mut response = client.get(url).send().await.map_err(failed)?;
    match response.status() {
        StatusCode::OK => {}
        StatusCode::NOT_FOUND => return Ok(Reply::default()),
        StatusCode::TOO_MANY_REQUESTS => return Err(DictionaryError::RateLimit),
        _ => return Err(DictionaryError::Unavailable),
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(failed)? {
        body.extend_from_slice(&chunk);
        if body.len() > MAX_BYTES {
            return Err(DictionaryError::Unavailable);
        }
    }
    serde_json::from_slice(&body).map_err(|_| DictionaryError::Unavailable)
}

// The parts of the service's reply that Hover uses. Anything missing counts as empty.

#[derive(Default, Deserialize)]
#[serde(default)]
struct Reply {
    word: String,
    entries: Vec<ReplyEntry>,
    source: Source,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ReplyEntry {
    part_of_speech: String,
    pronunciations: Vec<Pronunciation>,
    senses: Vec<Sense>,
    synonyms: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Pronunciation {
    r#type: String,
    text: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Sense {
    definition: String,
    tags: Vec<String>,
    examples: Vec<String>,
    subsenses: Vec<Sense>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Source {
    url: String,
    license: License,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct License {
    name: String,
}

impl Sense {
    fn is_dated(&self) -> bool {
        self.tags
            .iter()
            .any(|tag| matches!(tag.as_str(), "obsolete" | "archaic"))
    }

    /// Quotes are left out: many are long, very old or damaged.
    fn example(&self) -> Option<String> {
        self.examples
            .iter()
            .chain(self.subsenses.iter().flat_map(|sense| &sense.examples))
            .find(|example| !example.trim().is_empty())
            .map(|example| shorten(example))
    }
}

fn is_blank(text: &str) -> bool {
    text.trim().is_empty()
}

/// Turns the reply into what the popup shows, or returns `None` if it has no meanings.
fn pick(reply: Reply, word: &str) -> Option<Entry> {
    let parts: Vec<Part> = reply
        .entries
        .iter()
        .filter_map(pick_part)
        .take(MAX_PARTS)
        .collect();
    if parts.is_empty() {
        return None;
    }
    let pronunciation = reply
        .entries
        .iter()
        .flat_map(|entry| &entry.pronunciations)
        .find(|sound| sound.r#type == "ipa" && !is_blank(&sound.text))
        .map(|sound| shorten(&sound.text));
    let licence = &reply.source.license.name;
    Some(Entry {
        word: if is_blank(&reply.word) {
            word
        } else {
            &reply.word
        }
        .into(),
        pronunciation,
        parts,
        licence: if is_blank(licence) {
            LICENCE.into()
        } else {
            shorten(licence)
        },
        link: wiktionary_link(&reply.source.url, word),
    })
}

fn pick_part(entry: &ReplyEntry) -> Option<Part> {
    // Wiktionary often lists the oldest sense first, so those still in use go ahead.
    let (dated, current): (Vec<_>, Vec<_>) = entry
        .senses
        .iter()
        .filter(|sense| !is_blank(&sense.definition))
        .partition(|sense| sense.is_dated());
    let meanings: Vec<Meaning> = current
        .into_iter()
        .chain(dated)
        .take(MAX_MEANINGS)
        .map(|sense| Meaning {
            definition: shorten(&sense.definition),
            example: sense.example(),
        })
        .collect();
    (!meanings.is_empty()).then(|| Part {
        part_of_speech: shorten(&entry.part_of_speech),
        meanings,
        synonyms: entry
            .synonyms
            .iter()
            .filter(|synonym| !is_blank(synonym))
            .take(MAX_SYNONYMS)
            .map(|synonym| shorten(synonym))
            .collect(),
    })
}

fn shorten(text: &str) -> String {
    let text = text.trim();
    match text.char_indices().nth(MAX_CHARS) {
        None => text.into(),
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
    }
}

/// Returns `url` if it is an https page of wiktionary.org, or else the page for `word`.
fn wiktionary_link(url: &str, word: &str) -> String {
    let trusted = Url::parse(url).ok().filter(|url| {
        let host = url.host_str().unwrap_or_default();
        url.scheme() == "https"
            && (host == "wiktionary.org" || host.ends_with(".wiktionary.org"))
            && url.username().is_empty()
            && url.password().is_none()
            && url.port().is_none()
    });
    trusted
        .or_else(|| {
            let mut page = Url::parse(WIKTIONARY).ok()?;
            page.path_segments_mut()
                .ok()?
                .pop_if_empty()
                .extend(["wiki", word]);
            Some(page)
        })
        .map_or_else(|| WIKTIONARY.into(), String::from)
}

/// Reads a recorded reply, for tests of what follows a lookup.
#[cfg(test)]
pub fn recorded(reply: &str, word: &str) -> Result<Entry, DictionaryError> {
    pick(serde_json::from_str(reply).unwrap(), word).ok_or(DictionaryError::NoEntry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::thread;

    // Replies recorded from the service. Their text is Wiktionary's, under CC BY-SA 4.0.
    const SERENDIPITY: &str = include_str!("../tests/data/serendipity.json");
    const TRIVIAL: &str = include_str!("../tests/data/trivial.json");
    const MISSING: &str = include_str!("../tests/data/missing.json");

    /// Serves one reply per connection, on this computer only, then returns the requested paths.
    fn serve(replies: Vec<(u16, &'static str)>) -> (String, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let service = format!("http://{}/", listener.local_addr().unwrap());
        let paths = thread::spawn(move || {
            let answer = |(status, body): (u16, &str)| {
                let (mut stream, _) = listener.accept().unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let first = lines.next().unwrap().unwrap();
                while !lines.next().unwrap().unwrap().is_empty() {}
                let length = body.len();
                write!(
                    stream,
                    "HTTP/1.1 {status} X\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n{body}"
                )
                .unwrap();
                first.split(' ').nth(1).unwrap().to_string()
            };
            replies.into_iter().map(answer).collect()
        });
        (service, paths)
    }

    async fn ask(service: &str, term: &str) -> Result<Entry, DictionaryError> {
        look_up_at(service, TIMEOUT, term).await
    }

    #[tokio::test]
    async fn reads_a_recorded_entry() {
        let (service, paths) = serve(vec![(200, SERENDIPITY)]);
        let entry = ask(&service, "serendipity").await.unwrap();
        assert_eq!(entry.word, "serendipity");
        assert_eq!(entry.pronunciation.as_deref(), Some("/ˌsɛɹ.ənˈdɪp.ɪ.ti/"));
        assert_eq!(entry.parts.len(), 1);
        let noun = &entry.parts[0];
        assert_eq!(
            (noun.part_of_speech.as_str(), noun.meanings.len()),
            ("noun", 3)
        );
        assert!(
            noun.meanings[0]
                .definition
                .starts_with("The phenomenon of making")
        );
        assert!(noun.meanings[0].example.is_some());
        assert_eq!(entry.licence, "CC BY-SA 4.0");
        assert_eq!(entry.link, "https://en.wiktionary.org/wiki/serendipity");
        assert_eq!(paths.join().unwrap(), ["/api/v1/entries/en/serendipity"]);
    }

    #[tokio::test]
    async fn tries_lower_case_after_a_miss() {
        let (service, paths) = serve(vec![(200, MISSING), (200, SERENDIPITY)]);
        assert_eq!(
            ask(&service, "Serendipity").await.unwrap().word,
            "serendipity"
        );
        assert_eq!(
            paths.join().unwrap(),
            [
                "/api/v1/entries/en/Serendipity",
                "/api/v1/entries/en/serendipity"
            ]
        );
    }

    #[tokio::test]
    async fn explains_every_failure() {
        for (status, body, expected) in [
            (200, MISSING, DictionaryError::NoEntry),
            (404, "", DictionaryError::NoEntry),
            (429, "", DictionaryError::RateLimit),
            (500, "", DictionaryError::Unavailable),
            (200, "<html>", DictionaryError::Unavailable),
        ] {
            let (service, paths) = serve(vec![(status, body)]);
            assert_eq!(ask(&service, "zzqxv").await, Err(expected), "{status}");
            paths.join().unwrap();
        }
        // Nothing listens on a port that was just given back.
        let free = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let service = format!("http://{free}/");
        assert_eq!(ask(&service, "word").await, Err(DictionaryError::Offline));
        // This one accepts the connection and never answers.
        let silent = TcpListener::bind("127.0.0.1:0").unwrap();
        let service = format!("http://{}/", silent.local_addr().unwrap());
        let result = look_up_at(&service, Duration::from_millis(200), "word").await;
        assert_eq!(result, Err(DictionaryError::Timeout));
    }

    #[test]
    fn keeps_a_word_inside_one_path_part() {
        let path = |word| address(SERVICE, word).unwrap().to_string();
        assert_eq!(
            path("in the way"),
            format!("{SERVICE}api/v1/entries/en/in%20the%20way")
        );
        assert_eq!(
            path("a/b?c#d"),
            format!("{SERVICE}api/v1/entries/en/a%2Fb%3Fc%23d")
        );
    }

    #[test]
    fn straightens_apostrophes() {
        assert_eq!(spellings("don’t"), ["don't"]);
        assert_eq!(spellings("Paris"), ["Paris", "paris"]);
    }

    #[test]
    fn groups_a_recorded_entry_by_part_of_speech() {
        let entry = pick(serde_json::from_str(TRIVIAL).unwrap(), "trivial").unwrap();
        let parts: Vec<_> = entry
            .parts
            .iter()
            .map(|part| part.part_of_speech.as_str())
            .collect();
        assert_eq!(parts, ["adjective", "noun"]);
        assert!(entry.pronunciation.is_some());
        assert!(
            entry
                .parts
                .iter()
                .all(|part| part.synonyms.len() <= MAX_SYNONYMS)
        );
        assert!(!entry.parts[0].synonyms.is_empty());
        assert_eq!(entry.link, "https://en.wiktionary.org/wiki/trivial");
    }

    #[test]
    fn tolerates_gaps_and_puts_dated_senses_last() {
        let reply = serde_json::json!({"entries": [
            {"partOfSpeech": "noun", "senses": []},
            {"partOfSpeech": "adjective", "synonyms": ["", "kind"], "senses": [
                {"definition": "Silly.", "tags": ["obsolete"], "quotes": [{"text": "\""}]},
                {"definition": " "},
                {"definition": "Pleasant.", "new": 1, "subsenses": [
                    {"translations": [], "examples": ["", "A nice day."], "subsenses": [{}]},
                ]},
            ]},
        ]});
        let entry = pick(serde_json::from_value(reply).unwrap(), "nice").unwrap();
        assert_eq!((entry.word.as_str(), entry.pronunciation), ("nice", None));
        assert_eq!(entry.licence, LICENCE);
        assert_eq!(entry.parts.len(), 1);
        assert_eq!(entry.parts[0].synonyms, ["kind"]);
        let meanings = &entry.parts[0].meanings;
        assert_eq!(meanings.len(), 2);
        assert_eq!(meanings[0].definition, "Pleasant.");
        assert_eq!(meanings[0].example.as_deref(), Some("A nice day."));
        assert_eq!(meanings[1].definition, "Silly.");
        assert_eq!(meanings[1].example, None, "a quote is not an example");
    }

    #[test]
    fn shortens_between_characters() {
        assert_eq!(shorten(&"é".repeat(MAX_CHARS)).chars().count(), MAX_CHARS);
        assert_eq!(
            shorten(&"é".repeat(MAX_CHARS + 1)).chars().count(),
            MAX_CHARS + 1
        );
    }

    #[test]
    fn links_only_to_wiktionary() {
        let good = "https://en.wiktionary.org/wiki/run";
        assert_eq!(wiktionary_link(good, "x"), good);
        for bad in [
            "http://en.wiktionary.org/wiki/run",
            "https://wiktionary.org.example.com/",
            "https://evilwiktionary.org/",
            "https://wiktionary.org@example.com/",
            "https://en.wiktionary.org:8443/",
            "file:///C:/Windows/System32/calc.exe",
            "",
        ] {
            let link = wiktionary_link(bad, "a b");
            assert_eq!(link, "https://en.wiktionary.org/wiki/a%20b", "{bad}");
        }
    }

    #[tokio::test]
    #[ignore = "asks the real service"]
    async fn the_real_service_still_answers() {
        let entry = look_up("Serendipity").await.unwrap();
        assert_eq!(entry.word, "serendipity");
        assert!(!entry.parts.is_empty());
        assert_eq!(look_up("zzqxv").await, Err(DictionaryError::NoEntry));
    }
}
