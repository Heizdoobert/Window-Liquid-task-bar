//! What `--search` and `--play` say over the socket, and the limits on what comes back from the
//! page. Both ends check, since the query, the socket and the page are all untrusted.

use serde_json::{Value, json};

/// The only origin that is searched.
pub const ORIGIN: &str = "https://music.youtube.com";
/// The longest query, in bytes: room for any 200 characters, which the GNOME extension sends.
pub const MAX_QUERY: usize = 800;
/// The longest request line: every byte of a query can take six as JSON.
pub const MAX_LINE: usize = MAX_QUERY * 6 + 8;
/// The most the page may answer, in bytes.
pub const MAX_PAGE: usize = 32 * 1024;
const MAX_RESULTS: usize = 8;
const MAX_NAME: usize = 200;

/// The page's side of a search, run as the body of an async function with `query` as its
/// argument. The filter in `params` asks for songs only.
pub const SCRIPT: &str = r#"
if (location.origin !== 'https://music.youtube.com') throw new Error('not ready');
const context = window.ytcfg?.get('INNERTUBE_CONTEXT');
if (!context) throw new Error('not ready');
const answer = await fetch('/youtubei/v1/search?prettyPrint=false', {
  method: 'POST',
  credentials: 'same-origin',
  headers: { 'Content-Type': 'application/json' },
  body: JSON.stringify({ context, query, params: 'EgWKAQIIAWoKEAkQBRAKEAMQBA%3D%3D' }),
  signal: AbortSignal.timeout(8000),
});
if (!answer.ok) throw new Error('search refused: ' + answer.status);
const found = [];
const walk = (node) => {
  if (found.length >= 8 || !node || typeof node !== 'object') return;
  const item = node.musicResponsiveListItemRenderer;
  if (!item) return Object.values(node).forEach(walk);
  const id = item.playlistItemData?.videoId;
  const text = (i) => (item.flexColumns?.[i]?.musicResponsiveListItemFlexColumnRenderer?.text?.runs ?? [])
    .map((run) => run.text).join('');
  if (id) found.push({ id, title: text(0).slice(0, 200), artist: text(1).split(' \u2022 ')[0].slice(0, 200) });
};
walk(await answer.json());
return JSON.stringify(found);
"#;

/// The page's side of a play, with `id` as its argument. It asks the page's own router, as a
/// click on a song does: loading a new address while a track plays hangs WebKit's web process.
/// The address follows at once when the page took it.
pub const PLAY_SCRIPT: &str = r#"
if (location.origin !== 'https://music.youtube.com') throw new Error('not ready');
const app = document.querySelector('ytmusic-app');
if (!app || !window.ytcfg?.get('INNERTUBE_CONTEXT')) throw new Error('not ready');
app.dispatchEvent(new CustomEvent('yt-navigate', {
  bubbles: true,
  composed: true,
  detail: { endpoint: { watchEndpoint: { videoId: id } } },
}));
for (let tries = 0; tries < 20; tries += 1) {
  if (new URLSearchParams(location.search).get('v') === id) return 'ok';
  await new Promise((done) => setTimeout(done, 100));
}
throw new Error('the page did not take the track');
"#;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Search(String),
    Play(String),
}

pub fn valid_id(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn valid_query(query: &str) -> bool {
    !query.trim().is_empty() && query.len() <= MAX_QUERY && !query.contains('\0')
}

impl Request {
    pub fn is_valid(&self) -> bool {
        match self {
            Request::Search(query) => valid_query(query),
            Request::Play(id) => valid_id(id),
        }
    }

    /// One line: `?` and the query as a JSON string, or `!` and the id.
    pub fn encode(&self) -> String {
        match self {
            Request::Search(query) => format!("?{}\n", json!(query)),
            Request::Play(id) => format!("!{id}\n"),
        }
    }

    pub fn parse(line: &[u8]) -> Option<Self> {
        let line = std::str::from_utf8(line.strip_suffix(b"\n")?).ok()?;
        let request = if let Some(query) = line.strip_prefix('?') {
            Request::Search(serde_json::from_str(query).ok()?)
        } else {
            Request::Play(line.strip_prefix('!')?.to_owned())
        };
        request.is_valid().then_some(request)
    }
}

/// The page's answer as the line `--search` prints: at most eight entries with a good id and
/// short names. `None` when it is too large or not a list.
pub fn results(page: &str) -> Option<String> {
    if page.len() > MAX_PAGE {
        return None;
    }
    let list: Vec<Value> = serde_json::from_str(page).ok()?;
    let name = |v: &Value| Some(v.as_str()?.chars().filter(|c| !c.is_control()).take(MAX_NAME).collect::<String>());
    let found: Vec<Value> = list
        .iter()
        .filter_map(|entry| {
            let id = entry["id"].as_str().filter(|id| valid_id(id))?;
            Some(json!({ "id": id, "title": name(&entry["title"])?, "artist": name(&entry["artist"])? }))
        })
        .take(MAX_RESULTS)
        .collect();
    Some(Value::from(found).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_ids_are_refused() {
        assert!(valid_id("dQw4w9WgXcQ"));
        assert!(valid_id("_-_-_-_-_-_"));
        for id in ["", "short", "dQw4w9WgXcQQ", "dQw4w9WgXc&", "dQw4w9WgXc ", "dQw4w9WgXc\n", "dQw4w9Wg\u{e9}Q"] {
            assert!(!valid_id(id), "{id:?}");
            assert_eq!(Request::parse(format!("!{id}\n").as_bytes()), None, "{id:?}");
        }
    }

    #[test]
    fn a_hostile_query_crosses_the_socket_unchanged_on_one_line() {
        let query = "a \"b\" 'c' \\ </script><script>alert(1)</script>\n\r\t ${x} `y` Sơn Tùng \u{2028} 🎵";
        let sent = Request::Search(query.into()).encode();
        assert_eq!(sent.matches('\n').count(), 1);
        assert!(sent.len() <= MAX_LINE);
        assert_eq!(Request::parse(sent.as_bytes()), Some(Request::Search(query.into())));
        let longest = Request::Search("\u{1}".repeat(MAX_QUERY)).encode();
        assert!(longest.len() <= MAX_LINE);
    }

    #[test]
    fn any_200_character_query_is_accepted() {
        for c in ["\u{1edd}", "\u{1f3b5}"] {
            let request = Request::Search(c.repeat(200));
            assert_eq!(Request::parse(request.encode().as_bytes()), Some(request));
        }
    }

    #[test]
    fn malformed_messages_are_refused() {
        let long = format!("?\"{}\"\n", "a".repeat(MAX_QUERY + 1));
        for line in [
            &b""[..],
            b"\n",
            b"s\n",
            b"?\n",
            b"?\"\"\n",
            b"?\"  \"\n",
            b"?abc\n",
            b"?1\n",
            b"?\"a\"",
            b"?\"a\\u0000\"\n",
            b"?\"\xff\"\n",
            b"!dQw4w9WgXcQ",
            long.as_bytes(),
        ] {
            assert_eq!(Request::parse(line), None, "{line:?}");
        }
        assert_eq!(Request::parse(b"!dQw4w9WgXcQ\n"), Some(Request::Play("dQw4w9WgXcQ".into())));
    }

    #[test]
    fn oversized_and_malformed_results_are_bounded_or_refused() {
        for page in ["", "null", "{}", "\"[]\"", "[", &format!("[{}]", " ".repeat(MAX_PAGE))] {
            assert_eq!(results(page), None, "{:.20}", page);
        }
        assert_eq!(results("[]").as_deref(), Some("[]"));
        assert_eq!(results(r#"[1,null,{"id":"bad","title":"t","artist":"a"},{"id":"dQw4w9WgXcQ","title":2}]"#).as_deref(), Some("[]"));

        let entry = json!({ "id": "dQw4w9WgXcQ", "title": "t\n".repeat(300), "artist": "a", "extra": 1 });
        let out = results(&Value::from(vec![entry; 12]).to_string()).unwrap();
        let out: Vec<Value> = serde_json::from_str(&out).unwrap();
        assert_eq!(out.len(), 8);
        assert_eq!(out[0]["title"], "t".repeat(200));
        assert!(out[0].get("extra").is_none());
    }
}
