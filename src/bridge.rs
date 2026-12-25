//! Talks to the Apps Script in `bridge/Code.js`, which reads and writes the two
//! spreadsheets on behalf of the Google account that deployed it.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::model::Rows;
use crate::settings::Link;
use crate::sheets::{BookInfo, Error, Result, Sheets, parse_info, parse_rows};

const SERVICE: &str = "EmployeeSchedulerDesktop";
const VERSION: u64 = 1;

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Connection {
    pub url: String,
    pub key: String,
    /// The Google account the bridge runs as.
    pub email: String,
}

/// What the bridge says about itself when first contacted.
#[derive(Debug, PartialEq)]
pub struct Hello {
    pub connection: Connection,
    pub data: Link,
    pub publish: Link,
}

pub struct Bridge {
    agent: ureq::Agent,
    connection: Mutex<Option<Connection>>,
}

fn entry() -> keyring::Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, "bridge")
}

fn agent() -> ureq::Agent {
    // Apps Script answers a POST by redirecting to where the reply is stored;
    // ureq follows that as a GET, without the body, so the key isn't resent.
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(180)))
        .build()
        .into()
}

/// Accepts only a deployed Apps Script web app, so the key can't be sent elsewhere.
pub fn parse_url(input: &str) -> std::result::Result<String, String> {
    let url = url::Url::parse(input.trim()).map_err(|_| "That isn't a web address.")?;
    if url.scheme() != "https" || url.host_str() != Some("script.google.com") {
        return Err("The web app URL should start with https://script.google.com/".into());
    }
    if url.path().ends_with("/dev") {
        return Err("That's the test URL. Use the web app URL that ends in /exec.".into());
    }
    if !url.path().contains("/macros/") || !url.path().ends_with("/exec") {
        return Err("Use the web app URL from Deploy, which ends in /exec.".into());
    }
    Ok(format!("https://script.google.com{}", url.path()))
}

impl Bridge {
    pub fn load() -> Self {
        let saved = entry().and_then(|e| e.get_password()).ok();
        let connection = saved.and_then(|s| serde_json::from_str(&s).ok());
        Self { agent: agent(), connection: Mutex::new(connection) }
    }

    #[cfg(test)]
    pub fn disconnected() -> Self {
        Self { agent: agent(), connection: Mutex::new(None) }
    }

    pub fn connection(&self) -> Option<Connection> {
        self.connection.lock().unwrap().clone()
    }

    /// Checks a URL and key without storing them.
    pub fn hello(&self, url: &str, key: &str) -> Result<Hello> {
        let v = self.send(url, key, json!({"action": "hello"}))?;
        if v["version"].as_u64() != Some(VERSION) {
            return Err(Error::Other(
                "The bridge script is a different version from this app. Paste in the current Code.js and deploy a new version.".into(),
            ));
        }
        let link = |v: &Value| -> Result<Link> {
            match (v["id"].as_str(), v["title"].as_str()) {
                (Some(id), Some(title)) => Ok(Link { id: id.into(), title: title.into() }),
                _ => Err(Error::Other("The bridge isn't set up yet. Run setup() in the script editor.".into())),
            }
        };
        Ok(Hello {
            connection: Connection {
                url: url.into(),
                key: key.into(),
                email: v["email"].as_str().unwrap_or_default().into(),
            },
            data: link(&v["data"])?,
            publish: link(&v["publish"])?,
        })
    }

    /// Uses a connection for this run only, until `remember` is called.
    pub fn using(&self, connection: Connection) -> Bridge {
        Bridge { agent: self.agent.clone(), connection: Mutex::new(Some(connection)) }
    }

    pub fn remember(&self, connection: Connection) -> std::result::Result<(), String> {
        let saved = serde_json::to_string(&connection).expect("plain struct");
        *self.connection.lock().unwrap() = Some(connection);
        entry()
            .and_then(|e| e.set_password(&saved))
            .map_err(|e| format!("Connected, but Windows couldn't save the key, so you'll have to enter it again next time: {e}"))
    }

    pub fn forget(&self) -> std::result::Result<(), String> {
        *self.connection.lock().unwrap() = None;
        match entry().and_then(|e| e.delete_credential()) {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(format!("Couldn't remove the saved key: {e}")),
        }
    }

    fn call(&self, request: Value) -> Result<Value> {
        let c = self
            .connection()
            .ok_or_else(|| Error::Connect("Connect to your bridge script first.".into()))?;
        self.send(&c.url, &c.key, request)
    }

    fn send(&self, url: &str, key: &str, mut request: Value) -> Result<Value> {
        let reading = request["action"] != "batch";
        request["key"] = json!(key);
        let mut attempt = 0;
        loop {
            attempt += 1;
            let sent = self.agent.post(url).send_json(&request);
            let mut res = match sent {
                Ok(res) => res,
                Err(e) => {
                    let note = if reading { "" } else { " Refresh to see whether the change was saved." };
                    return Err(Error::Other(format!(
                        "Couldn't reach the bridge script. Check your connection.{note} ({e})"
                    )));
                }
            };
            let status = res.status().as_u16();
            let body =
                res.body_mut().with_config().limit(100 * 1024 * 1024).read_to_string().unwrap_or_default();
            let reply: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            if reply["denied"] == json!(true) {
                return Err(Error::Connect("The bridge script didn't accept the key. Check it and connect again.".into()));
            }
            if let Some(e) = reply["error"].as_str() {
                return Err(Error::Other(format!("The bridge script reported: {e}")));
            }
            if let Some(result) = reply.get("result") {
                return Ok(result.clone());
            }
            // A write may have gone through despite a server error; only repeat reads.
            if status >= 500 && reading && attempt < 3 {
                std::thread::sleep(Duration::from_secs(attempt));
                continue;
            }
            return Err(match status {
                // Google shows a sign-in page when the web app isn't open to "Anyone".
                200 | 401 | 403 => Error::Connect(
                    "Google didn't let the app reach the bridge script. In the script, use Deploy > Manage deployments and set \"Who has access\" to \"Anyone\".".into(),
                ),
                404 => Error::Connect("There's no bridge script at that URL. Check the web app URL.".into()),
                _ => Error::Other(format!(
                    "The bridge script failed (error {status}).{}",
                    if reading { " Try again in a minute." } else { " Refresh to see whether the change was saved." }
                )),
            });
        }
    }
}

impl Sheets for Bridge {
    fn info(&self, book: &str) -> Result<BookInfo> {
        self.call(json!({"action": "info", "book": book})).map(|v| parse_info(&v))
    }

    fn read(&self, book: &str, ranges: &[String]) -> Result<Vec<Rows>> {
        let v = self.call(json!({"action": "read", "book": book, "ranges": ranges}))?;
        parse_rows(&v, ranges.len())
    }

    fn batch(&self, book: &str, requests: Vec<Value>) -> Result<()> {
        if requests.is_empty() {
            return Ok(());
        }
        self.call(json!({"action": "batch", "book": book, "requests": requests})).map(|_| ())
    }

    fn snapshot(&self, book: &str, tabs: &[(&str, String)]) -> Result<(BookInfo, BTreeMap<String, Rows>)> {
        let titles: Vec<&str> = tabs.iter().map(|t| t.0).collect();
        let ranges: Vec<&String> = tabs.iter().map(|t| &t.1).collect();
        let v = self.call(json!({"action": "snapshot", "book": book, "tabs": titles, "ranges": ranges}))?;
        let info = parse_info(&v["info"]);
        let present: Vec<String> = titles
            .into_iter()
            .filter(|t| info.sheets.iter().any(|s| s.title == *t))
            .map(str::to_string)
            .collect();
        let rows = parse_rows(&v["values"], present.len())?;
        Ok((info, present.into_iter().zip(rows).collect()))
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};

    use super::*;
    use crate::model::{Absence, Change, today};
    use crate::{publish, store};

    #[test]
    fn only_apps_script_urls_are_accepted() {
        let good = "https://script.google.com/macros/s/AKfy_c-b/exec";
        assert_eq!(parse_url(&format!(" {good}?x=1 ")).unwrap(), good);
        assert!(parse_url("https://script.google.com/a/macros/example.com/s/AK/exec").is_ok());
        for bad in [
            "http://script.google.com/macros/s/AK/exec",
            "https://script.google.com.evil.example/macros/s/AK/exec",
            "https://script.google.com@evil.example/macros/s/AK/exec",
            "https://script.google.com/macros/s/AK/dev",
            "https://script.google.com/home/projects/AK/edit",
            "nonsense",
        ] {
            assert!(parse_url(bad).is_err(), "{bad}");
        }
    }

    /// Needs Node.js: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn end_to_end() {
        let mut node = Command::new("node")
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/bridge-server.js"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("Node.js is installed");
        let mut line = String::new();
        BufReader::new(node.stdout.take().unwrap()).read_line(&mut line).unwrap();
        let server: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(server["ok"], true, "setup() behaves");
        let url = format!("http://127.0.0.1:{}/exec", server["port"]);
        let key = server["key"].as_str().unwrap();

        let bridge = Bridge::disconnected();
        assert!(matches!(bridge.hello(&url, "wrong"), Err(Error::Connect(_))));
        assert!(matches!(bridge.hello(&url.replace("exec", "login"), key), Err(Error::Connect(_))));
        let hello = bridge.hello(&url, key).unwrap();
        assert_eq!(hello.connection.email, "owner@example.com");
        let api = bridge.using(hello.connection.clone());
        assert!(api.info("private").is_err(), "other spreadsheets are off limits");
        assert!(api.batch("private", vec![json!({"x": {}})]).is_err());

        let (book, out) = (hello.data.id.as_str(), hello.publish.id.as_str());
        let mut data = store::load(&api, book).unwrap();
        assert_eq!(data.shifts.len(), 5);
        let change = Change::SaveCallIn(Absence {
            id: "c".into(),
            employee_id: "Zoë 你好".into(),
            date: "2026-01-01".into(),
        });
        store::commit(&api, book, &change).unwrap();
        change.apply(&mut data);
        assert_eq!(store::load(&api, book).unwrap(), data);

        for _ in 0..2 {
            publish::publish(&api, book, out, today(), Some(&hello.connection.email)).unwrap();
            let info = api.info(out).unwrap();
            assert_eq!(info.sheets.len(), 3);
            assert!(publish::foreign_months(&info).is_empty());
        }
        node.kill().unwrap();
        node.wait().unwrap();
    }

    /// Needs the internet: `cargo test -- --ignored`. Sends a made-up key.
    #[test]
    #[ignore]
    fn google_and_windows_are_reachable() {
        let url = "https://script.google.com/macros/s/made-up/exec";
        let e = Bridge::disconnected().hello(url, "made-up").unwrap_err();
        assert!(!e.to_string().contains("Couldn't reach"), "{e}");

        let saved = keyring::Entry::new(SERVICE, "self-test").unwrap();
        saved.set_password("x").unwrap();
        assert_eq!(saved.get_password().unwrap(), "x");
        saved.delete_credential().unwrap();
    }
}
