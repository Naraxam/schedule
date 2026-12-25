//! The few spreadsheet operations the app needs, plus an in-memory stand-in
//! used by demo mode and the tests. `bridge.rs` has the real implementation.

use std::collections::BTreeMap;
use std::sync::Mutex;

use serde_json::{Value, json};

use crate::model::Rows;

#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// The user has to connect to the bridge (again).
    Connect(String),
    Other(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Connect(m) | Error::Other(m) => f.write_str(m),
        }
    }
}

impl Error {
    pub fn prefix(self, text: &str) -> Self {
        match self {
            Error::Connect(m) => Error::Connect(format!("{text}{m}")),
            Error::Other(m) => Error::Other(format!("{text}{m}")),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug, Default)]
pub struct SheetInfo {
    pub id: i64,
    pub title: String,
    pub protections: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct BookInfo {
    pub sheets: Vec<SheetInfo>,
}

pub trait Sheets: Send + Sync {
    fn info(&self, book: &str) -> Result<BookInfo>;
    /// Whole columns of each range, header row included, as raw values.
    fn read(&self, book: &str, ranges: &[String]) -> Result<Vec<Rows>>;
    /// All requests succeed together or none is applied.
    fn batch(&self, book: &str, requests: Vec<Value>) -> Result<()>;
    /// `info` plus the rows of whichever listed tabs (title, range) exist.
    fn snapshot(&self, book: &str, tabs: &[(&str, String)]) -> Result<(BookInfo, BTreeMap<String, Rows>)> {
        let info = self.info(book)?;
        let present: Vec<_> =
            tabs.iter().filter(|t| info.sheets.iter().any(|s| s.title == t.0)).collect();
        let ranges: Vec<String> = present.iter().map(|t| t.1.clone()).collect();
        let rows = if ranges.is_empty() { vec![] } else { self.read(book, &ranges)? };
        Ok((info, present.iter().map(|t| t.0.to_string()).zip(rows).collect()))
    }
}

pub fn book_url(id: &str) -> String {
    format!("https://docs.google.com/spreadsheets/d/{id}/edit")
}

/// Reads a `Spreadsheet` resource.
pub fn parse_info(v: &Value) -> BookInfo {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    BookInfo {
        sheets: list(&v["sheets"])
            .iter()
            .map(|s| SheetInfo {
                // Google leaves out zero values, and the first tab's ID is often 0.
                id: s["properties"]["sheetId"].as_i64().unwrap_or(0),
                title: text(&s["properties"]["title"]),
                protections: list(&s["protectedRanges"])
                    .iter()
                    .map(|p| text(&p["description"]))
                    .collect(),
            })
            .collect(),
    }
}

/// Reads a `values.batchGet` reply. Empty ranges have no `values` at all.
pub fn parse_rows(v: &Value, expected: usize) -> Result<Vec<Rows>> {
    let list = v["valueRanges"].as_array().cloned().unwrap_or_default();
    if list.len() != expected {
        return Err(Error::Other("Google returned an incomplete reply. Try again.".into()));
    }
    Ok(list
        .into_iter()
        .map(|r| serde_json::from_value(r["values"].clone()).unwrap_or_default())
        .collect())
}

// ── In-memory stand-in ─────────────────────────────────────────────

#[derive(Clone, Default)]
pub struct MemorySheet {
    pub info: SheetInfo,
    pub rows: Rows,
}

#[derive(Default)]
pub struct MemorySheets {
    pub books: Mutex<BTreeMap<String, (String, Vec<MemorySheet>)>>,
    /// Every batch received, for checking against Google's published schema.
    #[cfg(test)]
    pub log: Mutex<Vec<Value>>,
}

fn entered(cell: &Value) -> Value {
    let v = &cell["userEnteredValue"];
    ["stringValue", "numberValue", "boolValue"]
        .iter()
        .find_map(|k| v.get(k).cloned())
        .unwrap_or(json!(""))
}

fn apply_request(sheets: &mut Vec<MemorySheet>, request: &Value) -> Result<()> {
    let bad = |m: &str| Error::Other(format!("bad request: {m}: {request}"));
    let (kind, r) = request
        .as_object()
        .and_then(|o| o.iter().next())
        .ok_or_else(|| bad("empty"))?;
    let position = |sheets: &Vec<MemorySheet>, id: &Value| {
        let id = id.as_i64().ok_or_else(|| bad("no sheetId"))?;
        sheets.iter().position(|s| s.info.id == id).ok_or_else(|| bad("no such sheet"))
    };
    let put = |rows: &mut Rows, at: usize, col: usize, cells: &Value| {
        if rows.len() <= at {
            rows.resize(at + 1, vec![]);
        }
        for (i, c) in cells["values"].as_array().into_iter().flatten().enumerate() {
            if rows[at].len() <= col + i {
                rows[at].resize(col + i + 1, json!(""));
            }
            rows[at][col + i] = entered(c);
        }
    };
    match kind.as_str() {
        "addSheet" => {
            let p = &r["properties"];
            let title = p["title"].as_str().ok_or_else(|| bad("no title"))?.to_string();
            let id = p["sheetId"].as_i64().ok_or_else(|| bad("no id"))?;
            if sheets.iter().any(|s| s.info.title == title || s.info.id == id) {
                return Err(bad("duplicate sheet"));
            }
            sheets.push(MemorySheet {
                info: SheetInfo { id, title, protections: vec![] },
                rows: vec![],
            });
        }
        "deleteSheet" => {
            let i = position(sheets, &r["sheetId"])?;
            sheets.remove(i);
        }
        "updateCells" => {
            let (target, start) = if r["start"].is_object() {
                (&r["start"], true)
            } else {
                (&r["range"], false)
            };
            let i = position(sheets, &target["sheetId"])?;
            let rows = &mut sheets[i].rows;
            if start {
                let at = target["rowIndex"].as_u64().unwrap_or(0) as usize;
                let col = target["columnIndex"].as_u64().unwrap_or(0) as usize;
                for (n, row) in r["rows"].as_array().into_iter().flatten().enumerate() {
                    put(rows, at + n, col, row);
                }
            } else {
                rows.truncate(target["startRowIndex"].as_u64().unwrap_or(0) as usize);
            }
        }
        "appendCells" => {
            let i = position(sheets, &r["sheetId"])?;
            for row in r["rows"].as_array().into_iter().flatten() {
                let at = sheets[i].rows.len();
                put(&mut sheets[i].rows, at, 0, row);
            }
        }
        "deleteDimension" => {
            let i = position(sheets, &r["range"]["sheetId"])?;
            let from = r["range"]["startIndex"].as_u64().ok_or_else(|| bad("no start"))? as usize;
            let to = r["range"]["endIndex"].as_u64().ok_or_else(|| bad("no end"))? as usize;
            if to > sheets[i].rows.len() {
                return Err(bad("row out of range"));
            }
            sheets[i].rows.drain(from..to);
        }
        "addProtectedRange" => {
            let p = &r["protectedRange"];
            let i = position(sheets, &p["range"]["sheetId"])?;
            let text = p["description"].as_str().unwrap_or_default().to_string();
            sheets[i].info.protections.push(text);
        }
        // Looks only; nothing to store.
        "updateSheetProperties" | "updateDimensionProperties" | "mergeCells" | "unmergeCells" => {}
        _ => return Err(bad("unknown request")),
    }
    Ok(())
}

impl MemorySheets {
    pub fn create(&self, title: &str, first_tab: &str) -> Result<String> {
        let id = format!("memory-{}", crate::model::new_id());
        let first = MemorySheet {
            info: SheetInfo { id: 0, title: first_tab.into(), protections: vec![] },
            rows: vec![],
        };
        self.books.lock().unwrap().insert(id.clone(), (title.into(), vec![first]));
        Ok(id)
    }
}

impl Sheets for MemorySheets {
    fn info(&self, book: &str) -> Result<BookInfo> {
        let books = self.books.lock().unwrap();
        let (_, sheets) =
            books.get(book).ok_or_else(|| Error::Other("Spreadsheet not found.".into()))?;
        Ok(BookInfo {
            sheets: sheets.iter().map(|s| s.info.clone()).collect(),
        })
    }

    fn read(&self, book: &str, ranges: &[String]) -> Result<Vec<Rows>> {
        let books = self.books.lock().unwrap();
        let (_, sheets) =
            books.get(book).ok_or_else(|| Error::Other("Spreadsheet not found.".into()))?;
        ranges
            .iter()
            .map(|r| {
                let title = r.split('!').next().unwrap_or("").trim_matches('\'');
                sheets
                    .iter()
                    .find(|s| s.info.title == title)
                    .map(|s| s.rows.clone())
                    .ok_or_else(|| Error::Other(format!("No tab {title}")))
            })
            .collect()
    }

    fn batch(&self, book: &str, requests: Vec<Value>) -> Result<()> {
        #[cfg(test)]
        self.log.lock().unwrap().push(json!({"requests": requests}));
        let mut books = self.books.lock().unwrap();
        let (_, sheets) =
            books.get_mut(book).ok_or_else(|| Error::Other("Spreadsheet not found.".into()))?;
        let mut next = sheets.clone();
        for r in &requests {
            apply_request(&mut next, r)?;
        }
        *sheets = next;
        Ok(())
    }
}
