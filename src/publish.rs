//! Builds the employee-facing schedule: one tab per month for three months,
//! with the staff directory frozen on the left. Layout and colours follow the
//! original "Update Calendar Sheet".

use jiff::civil::Date;
use serde_json::{Value, json};

use crate::model::{Contact, Data};
use crate::schedule::{MONTHS, Schedule, add_months, month_title, month_weeks};
use crate::sheets::{BookInfo, Error, Result, Sheets};
use crate::store;

pub const PUBLISH_TITLE: &str = "Employee Schedule";
const PROTECTION: &str = "Auto-generated — do not edit directly";
const COLS: usize = 10; // A-B directory, C label, D-J Sunday to Saturday
const LABEL: usize = 2;
const DAY0: usize = 3;

pub fn rgb(hex: &str) -> Value {
    let [r, g, b] = parse_hex(hex).unwrap_or([255, 255, 255]);
    let f = |n: u8| (n as f64 / 255.0 * 10000.0).round() / 10000.0;
    json!({"red": f(r), "green": f(g), "blue": f(b)})
}

pub fn parse_hex(hex: &str) -> Option<[u8; 3]> {
    let h = hex.trim().strip_prefix('#')?;
    if !h.is_ascii() {
        return None;
    }
    let byte = |s: &str| u8::from_str_radix(s, 16).ok();
    match h.len() {
        6 => Some([byte(&h[0..2])?, byte(&h[2..4])?, byte(&h[4..6])?]),
        3 => {
            let d = |i: usize| byte(&h[i..=i]).map(|n| n * 17);
            Some([d(0)?, d(1)?, d(2)?])
        }
        _ => None,
    }
}

#[derive(Clone, Default, Debug)]
pub struct Cell {
    pub value: Value,
    pub bg: String,
    fg: Option<&'static str>,
    size: Option<u32>,
    bold: bool,
    center: bool,
    wrap: bool,
}

impl Cell {
    fn new(value: impl Into<Value>, bg: &str) -> Self {
        Cell { value: value.into(), bg: bg.into(), ..Default::default() }
    }
    fn fg(mut self, c: &'static str) -> Self {
        self.fg = Some(c);
        self
    }
    fn size(mut self, n: u32) -> Self {
        self.size = Some(n);
        self
    }
    fn bold(mut self) -> Self {
        self.bold = true;
        self
    }
    fn center(mut self) -> Self {
        self.center = true;
        self
    }
    fn wrap(mut self) -> Self {
        self.wrap = true;
        self
    }

    fn json(&self) -> Value {
        let mut out = json!({});
        match &self.value {
            Value::String(s) if !s.is_empty() => out["userEnteredValue"] = json!({"stringValue": s}),
            Value::Number(n) => out["userEnteredValue"] = json!({"numberValue": n}),
            _ => {}
        }
        let mut format = json!({});
        if !self.bg.is_empty() {
            format["backgroundColorStyle"] = json!({"rgbColor": rgb(&self.bg)});
        }
        let mut text = json!({});
        if let Some(c) = self.fg {
            text["foregroundColorStyle"] = json!({"rgbColor": rgb(c)});
        }
        if let Some(n) = self.size {
            text["fontSize"] = json!(n);
        }
        if self.bold {
            text["bold"] = json!(true);
        }
        if text != json!({}) {
            format["textFormat"] = text;
        }
        if self.center {
            format["horizontalAlignment"] = json!("CENTER");
        }
        if self.wrap {
            format["wrapStrategy"] = json!("WRAP");
        }
        if format != json!({}) {
            out["userEnteredFormat"] = format;
        }
        out
    }
}

pub struct MonthTab {
    pub title: String,
    pub rows: Vec<Vec<Cell>>,
    /// Rows where A:B are merged.
    merged: Vec<usize>,
}

pub fn build_month(data: &Data, year: i16, month: i8) -> MonthTab {
    let schedule = Schedule::new(data);
    let title = month_title(year, month);
    let blank = || vec![Cell::default(); COLS];
    let mut merged = vec![0];

    let mut top = blank();
    top[0] = Cell::new("👤  Staff Directory", "#1e2a45").fg("#c8d8f0").bold().size(10).center();
    top[LABEL] = Cell::new(title.clone(), "#1e2a45").fg("#ffffff").bold().size(13).center();
    let mut head = blank();
    let dark = |s: &str| Cell::new(s, "#2d3750").fg("#ffffff").bold();
    head[0] = dark("Employee").size(9);
    head[1] = dark("Phone").size(9);
    head[LABEL] = dark("");
    for (i, d) in ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"].iter().enumerate() {
        head[DAY0 + i] = dark(d).center();
    }
    let mut rows = vec![top, head];

    for (wk, week) in month_weeks(year, month).iter().enumerate() {
        let day_cell = |d: &Option<Date>| d.map_or(json!(""), |d| json!(d.day()));
        let mut r = vec![Cell::new("", "#edf0f8"); COLS];
        r[LABEL] = Cell::new(format!("Wk{}", wk + 1), "#edf0f8").bold();
        for (i, d) in week.iter().enumerate() {
            r[DAY0 + i] = Cell::new(day_cell(d), "#edf0f8").bold();
        }
        rows.push(r);

        for shift in &data.shifts {
            let days: Vec<_> = week.iter().map(|d| d.map(|d| schedule.entries(shift, d))).collect();
            let peak = days.iter().flatten().map(Vec::len).max().unwrap_or(0);
            for slot in 0..peak.max(data.config.slots(&shift.id) as usize) {
                let mut r = vec![Cell::new("", &shift.color); COLS];
                r[LABEL] = dark(if slot == 0 { &shift.name } else { "" }).size(8);
                for (i, day) in days.iter().enumerate() {
                    r[DAY0 + i] = match day {
                        None => Cell::new("", "#f5f5f8"),
                        Some(list) => match list.get(slot) {
                            Some(e) => {
                                let bg = match (e.status, e.pickup_id) {
                                    (Some(s), _) => &s.color,
                                    (None, Some(_)) => &data.config.pickup_color,
                                    (None, None) => &shift.color,
                                };
                                Cell::new(e.employee.name.clone(), bg).size(9)
                            }
                            None => Cell::new("", if slot == 0 { "#ffffff" } else { "#fafafa" }).size(9),
                        },
                    };
                }
                rows.push(r);
            }
        }

        let mut note_row = |label: &str, dark_bg: &str, bg: &str, on: &dyn Fn(&str, &str) -> bool| {
            let names: Vec<String> = week
                .iter()
                .map(|d| {
                    let Some(iso) = d.map(|d| d.to_string()) else { return String::new() };
                    let list: Vec<&str> = data
                        .employees
                        .iter()
                        .filter(|e| on(&e.id, &iso))
                        .map(|e| e.name.as_str())
                        .collect();
                    list.join(", ")
                })
                .collect();
            if names.iter().any(|n| !n.is_empty()) {
                let mut r = vec![Cell::new("", bg); COLS];
                r[LABEL] = Cell::new(label, dark_bg).fg("#ffffff").bold().size(9);
                for (i, n) in names.into_iter().enumerate() {
                    r[DAY0 + i] = Cell::new(n, bg).size(9).wrap();
                }
                rows.push(r);
            }
        };
        note_row("PTO", "#856404", "#fff3cd", &|e, d| schedule.on_pto(e, d));
        note_row("Call-in", "#b03020", "#fde8e8", &|e, d| schedule.called_in(e, d));
        rows.push(vec![Cell::new("", "#dde3ef"); COLS]);
    }

    // The directory shares columns A-B with the calendar rows, from row 3 down.
    let mut at = 2;
    let mut put = |a: Cell, b: Cell| {
        if rows.len() <= at {
            rows.push(blank());
        }
        rows[at][0] = a;
        rows[at][1] = b;
        at += 1;
        at - 1
    };
    let (on_call, regular): (Vec<&Contact>, Vec<&Contact>) =
        data.directory.iter().partition(|c| c.on_call);
    if !on_call.is_empty() {
        let row = put(
            Cell::new("📵  ON CALL", "#8a1500").fg("#ffffff").bold().size(9).center(),
            Cell::new("", "#8a1500"),
        );
        merged.push(row);
        for c in &on_call {
            put(
                Cell::new(c.name.clone(), "#ffe0d0").fg("#5a0000").bold().size(9),
                Cell::new(c.phone.clone(), "#ffe0d0").fg("#5a0000").size(9),
            );
        }
        if !regular.is_empty() {
            put(Cell::new("", "#dde3ef"), Cell::new("", "#dde3ef"));
        }
    }
    for c in &regular {
        put(
            Cell::new(c.name.clone(), "#ffffff").fg("#1a1a2e").size(9),
            Cell::new(c.phone.clone(), "#f8f9fc").fg("#444444").size(9),
        );
    }
    MonthTab { title, rows, merged }
}

fn is_month_title(s: &str) -> bool {
    s.split_once(' ').is_some_and(|(m, y)| {
        MONTHS.contains(&m) && y.len() == 4 && y.chars().all(|c| c.is_ascii_digit())
    })
}

/// Month tabs without this app's protection, so probably somebody's own work.
pub fn foreign_months(info: &BookInfo) -> Vec<String> {
    info.sheets
        .iter()
        .filter(|s| is_month_title(&s.title) && !s.protections.iter().any(|p| p == PROTECTION))
        .map(|s| s.title.clone())
        .collect()
}

/// The tab a spreadsheet created by the bridge starts with.
pub const PLACEHOLDER: &str = "Not published yet";

/// Requests that bring the published spreadsheet up to date. Only month tabs
/// are written or removed; any other tab is left alone.
pub fn requests(tabs: &[MonthTab], info: &BookInfo, editor: Option<&str>) -> Vec<Value> {
    let mut out = vec![];
    let mut taken: Vec<i64> = info.sheets.iter().map(|s| s.id).collect();
    for tab in tabs {
        let existing = info.sheets.iter().find(|s| s.title == tab.title);
        let grid = json!({
            "rowCount": tab.rows.len(), "columnCount": COLS, "frozenColumnCount": 2, "frozenRowCount": 0
        });
        let id = match existing {
            Some(s) => {
                out.push(json!({"unmergeCells": {"range": {"sheetId": s.id}}}));
                out.push(json!({"updateCells": {"range": {"sheetId": s.id}, "fields": "*"}}));
                out.push(json!({"updateSheetProperties": {
                    "properties": {"sheetId": s.id, "gridProperties": grid},
                    "fields": "gridProperties(rowCount,columnCount,frozenColumnCount,frozenRowCount)"
                }}));
                s.id
            }
            None => {
                let id = store::free_id(&mut taken);
                out.push(json!({"addSheet": {"properties": {
                    "sheetId": id, "title": tab.title, "gridProperties": grid
                }}}));
                id
            }
        };
        let rows: Vec<Value> = tab
            .rows
            .iter()
            .map(|r| json!({"values": r.iter().map(Cell::json).collect::<Vec<_>>()}))
            .collect();
        out.push(json!({"updateCells": {
            "start": {"sheetId": id, "rowIndex": 0, "columnIndex": 0},
            "rows": rows,
            "fields": "userEnteredValue,userEnteredFormat"
        }}));
        let mut merge = |row: usize, from: usize, to: usize| {
            out.push(json!({"mergeCells": {"mergeType": "MERGE_ALL", "range": {
                "sheetId": id, "startRowIndex": row, "endRowIndex": row + 1,
                "startColumnIndex": from, "endColumnIndex": to
            }}}));
        };
        merge(0, LABEL, COLS);
        for &row in &tab.merged {
            merge(row, 0, 2);
        }
        for (dimension, from, to, px) in [
            ("COLUMNS", 0, 1, 160),
            ("COLUMNS", 1, 2, 110),
            ("COLUMNS", LABEL, DAY0, 80),
            ("COLUMNS", DAY0, COLS, 175),
            ("ROWS", 0, 1, 30),
        ] {
            out.push(json!({"updateDimensionProperties": {
                "range": {"sheetId": id, "dimension": dimension, "startIndex": from, "endIndex": to},
                "properties": {"pixelSize": px}, "fields": "pixelSize"
            }}));
        }
        if !existing.is_some_and(|s| s.protections.iter().any(|p| p == PROTECTION)) {
            let mut range = json!({
                "range": {"sheetId": id}, "description": PROTECTION, "warningOnly": false
            });
            if let Some(email) = editor.filter(|e| !e.is_empty()) {
                range["editors"] = json!({"users": [email], "domainUsersCanEdit": false});
            }
            out.push(json!({"addProtectedRange": {"protectedRange": range}}));
        }
    }
    for s in &info.sheets {
        let ours = is_month_title(&s.title) || s.title == PLACEHOLDER;
        if ours && !tabs.iter().any(|t| t.title == s.title) {
            out.push(json!({"deleteSheet": {"sheetId": s.id}}));
        }
    }
    out
}

pub fn months_from(today: Date) -> [(i16, i8); 3] {
    std::array::from_fn(|i| add_months(today.year(), today.month(), i as i32))
}

/// Publishes this month and the next two from a fresh read of the data sheet.
pub fn publish(
    api: &dyn Sheets,
    data_book: &str,
    publish_book: &str,
    today: Date,
    editor: Option<&str>,
) -> Result<()> {
    if data_book == publish_book {
        return Err(Error::Other(
            "The published schedule must be a different spreadsheet from the data sheet.".into(),
        ));
    }
    let data = store::load(api, data_book)?;
    let info = api.info(publish_book)?;
    let tabs: Vec<MonthTab> =
        months_from(today).iter().map(|&(y, m)| build_month(&data, y, m)).collect();
    api.batch(publish_book, requests(&tabs, &info, editor))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;
    use crate::schedule::tests::sample;
    use crate::sheets::MemorySheets;

    fn column(tab: &MonthTab, c: usize) -> Vec<String> {
        tab.rows.iter().map(|r| text(&r[c].value)).collect()
    }

    #[test]
    fn month_layout() {
        let mut d = sample();
        d.config.slot_maxes.insert("s1".into(), 1);
        d.call_ins.push(Absence { id: "x".into(), employee_id: "b".into(), date: "2026-01-19".into() });
        d.directory = vec![
            Contact { id: "1".into(), name: "Reg".into(), phone: "111".into(), on_call: false },
            Contact { id: "2".into(), name: "Duty".into(), phone: "222".into(), on_call: true },
        ];
        let tab = build_month(&d, 2026, 1);
        assert_eq!(tab.title, "January 2026");
        // Week 2 (Jan 4-10): Monday has Ann and Bob though the maximum is 1.
        let monday = column(&tab, DAY0 + 1);
        let at = monday.iter().position(|v| v == "5").unwrap();
        assert_eq!(monday[at + 1..at + 3], ["Ann", "Bob"]);
        // Week 4: Bob called in, so he's in the call-in row, not on shift.
        let at = monday.iter().position(|v| v == "19").unwrap();
        assert_eq!(monday[at + 1..at + 3], ["Ann", "Bob"]);
        assert_eq!(column(&tab, LABEL)[at + 2], "Call-in");
        let names = column(&tab, 0);
        assert_eq!(names[2..6], ["📵  ON CALL", "Duty", "", "Reg"]);
        assert_eq!(column(&tab, 1)[3], "222");
        assert!(tab.rows.iter().all(|r| r.len() == COLS));
    }

    #[test]
    fn long_directory_extends_the_tab() {
        let mut d = sample();
        d.shifts.clear();
        d.directory = (0..100)
            .map(|i| Contact { id: i.to_string(), name: format!("N{i}"), ..Default::default() })
            .collect();
        let tab = build_month(&d, 2026, 2);
        assert_eq!(tab.rows.len(), 102);
        assert_eq!(column(&tab, 0)[101], "N99");
    }

    #[test]
    fn status_beats_pickup_color() {
        let mut d = sample();
        d.statuses.push(Status { id: "t".into(), name: "Training".into(), color: "#8e44ad".into() });
        d.pickups.push(Pickup { id: "k".into(), employee_id: "c".into(), shift_id: "s1".into(), date: "2026-01-06".into() });
        let bg = |d: &Data| {
            let tab = build_month(d, 2026, 1);
            tab.rows.iter().flatten().find(|c| c.value == "Cy").unwrap().bg.clone()
        };
        assert_eq!(bg(&d), DEFAULT_PICKUP_COLOR);
        d.day_statuses.push(DayStatus { id: "z".into(), employee_id: "c".into(), date: "2026-01-06".into(), status_id: "t".into() });
        assert_eq!(bg(&d), "#8e44ad");
    }

    #[test]
    fn republish_and_month_rollover() {
        let api = MemorySheets::default();
        let data = api.create("data", "Employees").unwrap();
        let out = api.create("out", "My notes").unwrap();
        let go = |y, m| {
            publish(&api, &data, &out, Date::constant(y, m, 15), Some("boss@example.com")).unwrap();
            let sheets = api.info(&out).unwrap().sheets;
            assert!(sheets.iter().skip(1).all(|s| s.protections == [PROTECTION]));
            sheets.into_iter().map(|s| s.title).collect::<Vec<_>>()
        };
        let first = ["My notes", "November 2026", "December 2026", "January 2027"];
        assert_eq!(go(2026, 11), first);
        assert_eq!(go(2026, 11), first);
        assert_eq!(go(2026, 12), ["My notes", "December 2026", "January 2027", "February 2027"]);
        assert!(publish(&api, &data, &data, Date::constant(2026, 1, 1), None).is_err());
        // Lets an outside script check the payloads against Google's schema.
        if let Ok(path) = std::env::var("DUMP_REQUESTS") {
            std::fs::write(path, serde_json::to_string(&*api.log.lock().unwrap()).unwrap()).unwrap();
        }
    }

    #[test]
    fn hex_colors() {
        assert_eq!(parse_hex("#c2deff"), Some([0xc2, 0xde, 0xff]));
        assert_eq!(parse_hex("#fff"), Some([255, 255, 255]));
        assert_eq!(parse_hex("red"), None);
    }
}
