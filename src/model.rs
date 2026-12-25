//! The scheduler's data and how it maps to spreadsheet rows.
//!
//! Tab names, column order and value formats match the original Apps Script,
//! so this app and the web app can work from the same spreadsheet.

use std::collections::BTreeMap;

use jiff::civil::Date;
use serde_json::{Value, json};

pub const SHIFT_COLORS: [&str; 8] = [
    "#c2deff", "#beefc0", "#fffcb0", "#ffd9b0", "#d8bfff", "#b8f0f0", "#ffd0d0", "#e4daff",
];
pub const DEFAULT_PICKUP_COLOR: &str = "#ff8c00";
pub const DEFAULT_SLOTS: u32 = 5;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Tab {
    Employees,
    Shifts,
    Pto,
    Config,
    Statuses,
    DayStatuses,
    Pickups,
    CallIns,
    Drops,
    Directory,
}

impl Tab {
    pub const ALL: [Tab; 10] = [
        Tab::Employees,
        Tab::Shifts,
        Tab::Pto,
        Tab::Config,
        Tab::Statuses,
        Tab::DayStatuses,
        Tab::Pickups,
        Tab::CallIns,
        Tab::Drops,
        Tab::Directory,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Tab::Employees => "Employees",
            Tab::Shifts => "Shifts",
            Tab::Pto => "PTO",
            Tab::Config => "Config",
            Tab::Statuses => "Statuses",
            Tab::DayStatuses => "DayStatuses",
            Tab::Pickups => "PickupShifts",
            Tab::CallIns => "CallIns",
            Tab::Drops => "DroppedShifts",
            Tab::Directory => "DirectoryOrder",
        }
    }

    pub fn headers(self) -> &'static [&'static str] {
        match self {
            Tab::Employees => &[
                "id", "name", "shiftId", "d0", "d1", "d2", "d3", "d4", "d5", "d6", "d7", "d8",
                "d9", "d10", "d11", "d12", "d13", "isActive", "phone",
            ],
            Tab::Shifts => &["id", "name", "startTime", "endTime", "color"],
            Tab::Pto => &["id", "employeeId", "startDate", "endDate", "notes"],
            Tab::Config => &["key", "value"],
            Tab::Statuses => &["id", "name", "color"],
            Tab::DayStatuses => &["id", "employeeId", "date", "statusId"],
            Tab::Pickups => &["id", "employeeId", "shiftId", "date"],
            Tab::CallIns | Tab::Drops => &["id", "employeeId", "date"],
            Tab::Directory => &["id", "name", "phone", "onCall"],
        }
    }
}

/// Rows below the header, exactly as the sheet returned them (blank rows kept,
/// so index `i` is always sheet row `i + 2`).
pub type Rows = Vec<Vec<Value>>;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Employee {
    pub id: String,
    pub name: String,
    pub shift_id: String,
    pub work_days: [bool; 14],
    pub active: bool,
    pub phone: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Shift {
    pub id: String,
    pub name: String,
    pub start: String,
    pub end: String,
    pub color: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Pto {
    pub id: String,
    pub employee_id: String,
    pub start: String,
    pub end: String,
    pub notes: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Status {
    pub id: String,
    pub name: String,
    pub color: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct DayStatus {
    pub id: String,
    pub employee_id: String,
    pub date: String,
    pub status_id: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Pickup {
    pub id: String,
    pub employee_id: String,
    pub shift_id: String,
    pub date: String,
}

/// A call-in or a dropped shift: one employee off one date.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Absence {
    pub id: String,
    pub employee_id: String,
    pub date: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Contact {
    pub id: String,
    pub name: String,
    pub phone: String,
    pub on_call: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub cycle_start: String,
    pub slot_maxes: BTreeMap<String, u32>,
    pub pickup_color: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            cycle_start: today().to_string(),
            slot_maxes: BTreeMap::new(),
            pickup_color: DEFAULT_PICKUP_COLOR.into(),
        }
    }
}

impl Config {
    pub fn slots(&self, shift_id: &str) -> u32 {
        match self.slot_maxes.get(shift_id) {
            Some(0) | None => DEFAULT_SLOTS,
            Some(n) => *n,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Data {
    pub employees: Vec<Employee>,
    pub shifts: Vec<Shift>,
    pub pto: Vec<Pto>,
    pub statuses: Vec<Status>,
    pub day_statuses: Vec<DayStatus>,
    pub pickups: Vec<Pickup>,
    pub call_ins: Vec<Absence>,
    pub drops: Vec<Absence>,
    pub directory: Vec<Contact>,
    pub config: Config,
}

pub fn today() -> Date {
    jiff::ZonedDateTime::now().date()
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

// ── Reading cells ──────────────────────────────────────────────────

fn cell(row: &[Value], i: usize) -> &Value {
    row.get(i).unwrap_or(&Value::Null)
}

pub fn text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.trim().to_string(),
        Value::Bool(b) => b.to_string(),
        // 5551234.0 -> "5551234" (phone numbers typed straight into the sheet)
        Value::Number(n) => match n.as_f64() {
            Some(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", f as i64),
            _ => n.to_string(),
        },
        other => other.to_string(),
    }
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::String(s) => s.trim().eq_ignore_ascii_case("true"),
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        _ => false,
    }
}

pub fn parse_date(s: &str) -> Option<Date> {
    let s = s.trim();
    let nums = |sep: char| -> Option<Vec<i32>> {
        let v: Option<Vec<i32>> = s.split(sep).map(|p| p.parse().ok()).collect();
        v.filter(|v| v.len() == 3)
    };
    let (y, m, d) = if let Some(v) = nums('-') {
        (v[0], v[1], v[2])
    } else {
        let v = nums('/')?;
        (v[2], v[0], v[1])
    };
    if y < 1000 {
        return None;
    }
    Date::new(y.try_into().ok()?, m.try_into().ok()?, d.try_into().ok()?).ok()
}

/// Normalises a date cell to YYYY-MM-DD. Real date cells arrive as day serials.
pub fn date_text(v: &Value) -> String {
    if let Value::Number(n) = v {
        let serial = n.as_f64().unwrap_or(0.0).floor() as i64;
        let epoch = Date::constant(1899, 12, 30);
        if let Ok(d) = jiff::Span::new()
            .try_days(serial)
            .and_then(|span| epoch.checked_add(span))
        {
            return d.to_string();
        }
    }
    let s = text(v);
    parse_date(&s).map_or(s, |d| d.to_string())
}

/// Normalises a time cell to HH:MM. Real time cells arrive as a day fraction.
pub fn time_text(v: &Value) -> String {
    if let Value::Number(n) = v {
        let minutes = (n.as_f64().unwrap_or(0.0).rem_euclid(1.0) * 1440.0).round() as i64 % 1440;
        return format!("{:02}:{:02}", minutes / 60, minutes % 60);
    }
    let s = text(v);
    parse_time(&s).unwrap_or(s)
}

/// Accepts 6:00, 06:00, 6:00 PM. Returns 24-hour HH:MM.
pub fn parse_time(s: &str) -> Option<String> {
    let lower = s.trim().to_lowercase();
    let (body, pm) = if let Some(b) = lower.strip_suffix("pm") {
        (b, Some(true))
    } else if let Some(b) = lower.strip_suffix("am") {
        (b, Some(false))
    } else {
        (lower.as_str(), None)
    };
    let mut parts = body.trim().split(':');
    let mut h: u32 = parts.next()?.trim().parse().ok()?;
    let m: u32 = parts.next()?.trim().parse().ok()?;
    if let Some(pm) = pm {
        if !(1..=12).contains(&h) {
            return None;
        }
        h = h % 12 + if pm { 12 } else { 0 };
    }
    (h < 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
}

impl Data {
    pub fn from_rows(rows: &BTreeMap<Tab, Rows>) -> Data {
        let empty = Rows::new();
        let get = |t: Tab| rows.get(&t).unwrap_or(&empty).iter();
        let absences = |t: Tab| -> Vec<Absence> {
            get(t)
                .map(|r| Absence {
                    id: text(cell(r, 0)),
                    employee_id: text(cell(r, 1)),
                    date: date_text(cell(r, 2)),
                })
                .filter(|a| !a.id.is_empty())
                .collect()
        };

        let mut config = Config::default();
        for r in get(Tab::Config) {
            let key = text(cell(r, 0));
            match key.as_str() {
                "cycleStart" => {
                    let v = date_text(cell(r, 1));
                    if !v.is_empty() {
                        config.cycle_start = v;
                    }
                }
                "pickupColor" => {
                    let v = text(cell(r, 1));
                    if !v.is_empty() {
                        config.pickup_color = v;
                    }
                }
                _ => {
                    if let Some(id) = key.strip_prefix("slot_") {
                        let n = text(cell(r, 1)).parse().unwrap_or(DEFAULT_SLOTS);
                        config.slot_maxes.insert(id.to_string(), n);
                    }
                }
            }
        }

        Data {
            employees: get(Tab::Employees)
                .map(|r| Employee {
                    id: text(cell(r, 0)),
                    name: text(cell(r, 1)),
                    shift_id: text(cell(r, 2)),
                    work_days: std::array::from_fn(|i| truthy(cell(r, 3 + i))),
                    active: text(cell(r, 17)).is_empty() || truthy(cell(r, 17)),
                    phone: text(cell(r, 18)),
                })
                .filter(|e| !e.id.is_empty())
                .collect(),
            shifts: get(Tab::Shifts)
                .enumerate()
                .map(|(i, r)| {
                    let color = text(cell(r, 4));
                    Shift {
                        id: text(cell(r, 0)),
                        name: text(cell(r, 1)),
                        start: time_text(cell(r, 2)),
                        end: time_text(cell(r, 3)),
                        color: if color.is_empty() {
                            SHIFT_COLORS[i % SHIFT_COLORS.len()].into()
                        } else {
                            color
                        },
                    }
                })
                .filter(|s| !s.id.is_empty())
                .collect(),
            pto: get(Tab::Pto)
                .map(|r| Pto {
                    id: text(cell(r, 0)),
                    employee_id: text(cell(r, 1)),
                    start: date_text(cell(r, 2)),
                    end: date_text(cell(r, 3)),
                    notes: text(cell(r, 4)),
                })
                .filter(|p| !p.id.is_empty())
                .collect(),
            statuses: get(Tab::Statuses)
                .map(|r| Status {
                    id: text(cell(r, 0)),
                    name: text(cell(r, 1)),
                    color: text(cell(r, 2)),
                })
                .filter(|s| !s.id.is_empty())
                .collect(),
            day_statuses: get(Tab::DayStatuses)
                .map(|r| DayStatus {
                    id: text(cell(r, 0)),
                    employee_id: text(cell(r, 1)),
                    date: date_text(cell(r, 2)),
                    status_id: text(cell(r, 3)),
                })
                .filter(|d| !d.id.is_empty())
                .collect(),
            pickups: get(Tab::Pickups)
                .map(|r| Pickup {
                    id: text(cell(r, 0)),
                    employee_id: text(cell(r, 1)),
                    shift_id: text(cell(r, 2)),
                    date: date_text(cell(r, 3)),
                })
                .filter(|p| !p.id.is_empty())
                .collect(),
            call_ins: absences(Tab::CallIns),
            drops: absences(Tab::Drops),
            directory: get(Tab::Directory)
                .map(|r| Contact {
                    id: text(cell(r, 0)),
                    name: text(cell(r, 1)),
                    phone: text(cell(r, 2)),
                    on_call: truthy(cell(r, 3)),
                })
                .filter(|c| !c.id.is_empty() && !c.name.is_empty())
                .collect(),
            config,
        }
    }

    pub fn employee(&self, id: &str) -> Option<&Employee> {
        self.employees.iter().find(|e| e.id == id)
    }

    pub fn shift(&self, id: &str) -> Option<&Shift> {
        self.shifts.iter().find(|s| s.id == id)
    }
}

// ── Changes ────────────────────────────────────────────────────────

/// Every edit the app can make. The same value is turned into sheet requests
/// and, once Google confirms, applied to the in-memory copy.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    SaveEmployee(Employee),
    DeleteEmployee(String),
    SaveShift(Shift),
    DeleteShift(String),
    SavePto(Pto),
    DeletePto(String),
    SaveStatus(Status),
    SetDayStatus(DayStatus),
    ClearDayStatus { employee_id: String, date: String },
    SavePickup(Pickup),
    DeletePickup(String),
    SaveCallIn(Absence),
    DeleteCallIn(String),
    SaveDrop(Absence),
    DeleteDrop(String),
    SaveConfig(Config),
    SaveDirectory(Vec<Contact>),
}

fn row_ref(tab: Tab, index: usize, ids: &BTreeMap<Tab, i64>) -> Value {
    json!({"sheetId": ids[&tab], "rowIndex": index + 1, "columnIndex": 0})
}

fn cells(values: &[Value]) -> Value {
    let cells: Vec<Value> = values
        .iter()
        .map(|v| match v {
            // A literal string: never parsed as a date, number or formula.
            Value::String(s) => json!({"userEnteredValue": {"stringValue": s}}),
            Value::Bool(b) => json!({"userEnteredValue": {"boolValue": b}}),
            Value::Number(n) => json!({"userEnteredValue": {"numberValue": n}}),
            _ => json!({}),
        })
        .collect();
    json!({"values": cells})
}

struct Planner<'a> {
    rows: &'a BTreeMap<Tab, Rows>,
    ids: &'a BTreeMap<Tab, i64>,
    out: Vec<Value>,
}

impl Planner<'_> {
    fn find(&self, tab: Tab, test: impl Fn(&[Value]) -> bool) -> Vec<usize> {
        self.rows.get(&tab).map_or(vec![], |rows| {
            (0..rows.len()).filter(|&i| test(&rows[i])).collect()
        })
    }

    fn write(&mut self, tab: Tab, index: Option<usize>, values: &[Value]) {
        self.out.push(match index {
            Some(i) => json!({"updateCells": {
                "start": row_ref(tab, i, self.ids),
                "rows": [cells(values)],
                "fields": "userEnteredValue"
            }}),
            None => json!({"appendCells": {
                "sheetId": self.ids[&tab],
                "rows": [cells(values)],
                "fields": "userEnteredValue"
            }}),
        });
    }

    /// Update the row whose first column is `values[0]`, or append one.
    fn upsert(&mut self, tab: Tab, values: &[Value]) {
        let id = text(&values[0]);
        let found = self.find(tab, |r| text(cell(r, 0)) == id).first().copied();
        self.write(tab, found, values);
    }

    fn delete(&mut self, tab: Tab, col: usize, id: &str) {
        let hits = self.find(tab, |r| text(cell(r, col)) == id);
        self.delete_rows(tab, hits);
    }

    fn delete_rows(&mut self, tab: Tab, hits: Vec<usize>) {
        // Bottom up, so earlier deletions don't shift later ones.
        for i in hits.into_iter().rev() {
            self.out.push(json!({"deleteDimension": {"range": {
                "sheetId": self.ids[&tab], "dimension": "ROWS",
                "startIndex": i + 1, "endIndex": i + 2
            }}}));
        }
    }
}

impl Change {
    /// Tabs whose current rows are needed to plan this change.
    pub fn tabs(&self) -> Vec<Tab> {
        use Change::*;
        match self {
            SaveEmployee(_) => vec![Tab::Employees],
            DeleteEmployee(_) => vec![
                Tab::Employees,
                Tab::Pto,
                Tab::DayStatuses,
                Tab::Pickups,
                Tab::CallIns,
                Tab::Drops,
            ],
            SaveShift(_) => vec![Tab::Shifts],
            DeleteShift(_) => vec![Tab::Shifts, Tab::Employees, Tab::Pickups],
            SavePto(_) | DeletePto(_) => vec![Tab::Pto],
            SaveStatus(_) => vec![Tab::Statuses],
            SetDayStatus(_) | ClearDayStatus { .. } => vec![Tab::DayStatuses],
            SavePickup(_) | DeletePickup(_) => vec![Tab::Pickups],
            SaveCallIn(_) | DeleteCallIn(_) => vec![Tab::CallIns],
            SaveDrop(_) | DeleteDrop(_) => vec![Tab::Drops],
            SaveConfig(_) => vec![Tab::Config],
            SaveDirectory(_) => vec![Tab::Directory],
        }
    }

    /// Requests for one atomic `spreadsheets.batchUpdate`.
    pub fn plan(&self, rows: &BTreeMap<Tab, Rows>, ids: &BTreeMap<Tab, i64>) -> Vec<Value> {
        use Change::*;
        let mut p = Planner { rows, ids, out: vec![] };
        let absence = |a: &Absence| [json!(a.id), json!(a.employee_id), json!(a.date)];
        match self {
            SaveEmployee(e) => {
                let mut v = vec![json!(e.id), json!(e.name), json!(e.shift_id)];
                v.extend(e.work_days.iter().map(|d| json!(d)));
                v.extend([json!(e.active), json!(e.phone)]);
                p.upsert(Tab::Employees, &v);
            }
            DeleteEmployee(id) => {
                p.delete(Tab::Employees, 0, id);
                for tab in [Tab::Pto, Tab::DayStatuses, Tab::Pickups, Tab::CallIns, Tab::Drops] {
                    p.delete(tab, 1, id);
                }
            }
            SaveShift(s) => p.upsert(
                Tab::Shifts,
                &[json!(s.id), json!(s.name), json!(s.start), json!(s.end), json!(s.color)],
            ),
            DeleteShift(id) => {
                p.delete(Tab::Shifts, 0, id);
                for i in p.find(Tab::Employees, |r| text(cell(r, 2)) == *id) {
                    p.out.push(json!({"updateCells": {
                        "start": {"sheetId": ids[&Tab::Employees], "rowIndex": i + 1, "columnIndex": 2},
                        "rows": [cells(&[json!("")])],
                        "fields": "userEnteredValue"
                    }}));
                }
                p.delete(Tab::Pickups, 2, id);
            }
            SavePto(x) => p.upsert(
                Tab::Pto,
                &[json!(x.id), json!(x.employee_id), json!(x.start), json!(x.end), json!(x.notes)],
            ),
            DeletePto(id) => p.delete(Tab::Pto, 0, id),
            SaveStatus(s) => {
                p.upsert(Tab::Statuses, &[json!(s.id), json!(s.name), json!(s.color)])
            }
            SetDayStatus(d) => {
                let found = p.find(Tab::DayStatuses, |r| {
                    text(cell(r, 1)) == d.employee_id && date_text(cell(r, 2)) == d.date
                });
                p.write(
                    Tab::DayStatuses,
                    found.last().copied(),
                    &[json!(d.id), json!(d.employee_id), json!(d.date), json!(d.status_id)],
                );
            }
            ClearDayStatus { employee_id, date } => {
                let hits = p.find(Tab::DayStatuses, |r| {
                    text(cell(r, 1)) == *employee_id && date_text(cell(r, 2)) == *date
                });
                p.delete_rows(Tab::DayStatuses, hits);
            }
            SavePickup(x) => p.upsert(
                Tab::Pickups,
                &[json!(x.id), json!(x.employee_id), json!(x.shift_id), json!(x.date)],
            ),
            DeletePickup(id) => p.delete(Tab::Pickups, 0, id),
            SaveCallIn(a) => p.upsert(Tab::CallIns, &absence(a)),
            DeleteCallIn(id) => p.delete(Tab::CallIns, 0, id),
            SaveDrop(a) => p.upsert(Tab::Drops, &absence(a)),
            DeleteDrop(id) => p.delete(Tab::Drops, 0, id),
            SaveConfig(c) => {
                p.upsert(Tab::Config, &[json!("cycleStart"), json!(c.cycle_start)]);
                p.upsert(Tab::Config, &[json!("pickupColor"), json!(c.pickup_color)]);
                for (id, n) in &c.slot_maxes {
                    p.upsert(Tab::Config, &[json!(format!("slot_{id}")), json!(n.to_string())]);
                }
            }
            SaveDirectory(list) => {
                p.out.push(json!({"updateCells": {
                    "range": {"sheetId": ids[&Tab::Directory], "startRowIndex": 1},
                    "fields": "userEnteredValue"
                }}));
                if !list.is_empty() {
                    let rows: Vec<Value> = list
                        .iter()
                        .map(|c| {
                            let on = if c.on_call { "TRUE" } else { "FALSE" };
                            cells(&[json!(c.id), json!(c.name), json!(c.phone), json!(on)])
                        })
                        .collect();
                    p.out.push(json!({"appendCells": {
                        "sheetId": ids[&Tab::Directory], "rows": rows, "fields": "userEnteredValue"
                    }}));
                }
            }
        }
        p.out
    }

    pub fn apply(&self, d: &mut Data) {
        use Change::*;
        macro_rules! put {
            ($list:expr, $item:expr) => {
                match $list.iter_mut().find(|x| x.id == $item.id) {
                    Some(slot) => *slot = $item.clone(),
                    None => $list.push($item.clone()),
                }
            };
        }
        match self {
            SaveEmployee(x) => put!(d.employees, x),
            DeleteEmployee(id) => {
                d.employees.retain(|x| x.id != *id);
                d.pto.retain(|x| x.employee_id != *id);
                d.day_statuses.retain(|x| x.employee_id != *id);
                d.pickups.retain(|x| x.employee_id != *id);
                d.call_ins.retain(|x| x.employee_id != *id);
                d.drops.retain(|x| x.employee_id != *id);
            }
            SaveShift(x) => put!(d.shifts, x),
            DeleteShift(id) => {
                d.shifts.retain(|x| x.id != *id);
                for e in d.employees.iter_mut().filter(|e| e.shift_id == *id) {
                    e.shift_id.clear();
                }
                d.pickups.retain(|x| x.shift_id != *id);
            }
            SavePto(x) => put!(d.pto, x),
            DeletePto(id) => d.pto.retain(|x| x.id != *id),
            SaveStatus(x) => put!(d.statuses, x),
            SetDayStatus(x) => {
                d.day_statuses
                    .retain(|s| !(s.employee_id == x.employee_id && s.date == x.date));
                d.day_statuses.push(x.clone());
            }
            ClearDayStatus { employee_id, date } => d
                .day_statuses
                .retain(|s| !(s.employee_id == *employee_id && s.date == *date)),
            SavePickup(x) => put!(d.pickups, x),
            DeletePickup(id) => d.pickups.retain(|x| x.id != *id),
            SaveCallIn(x) => put!(d.call_ins, x),
            DeleteCallIn(id) => d.call_ins.retain(|x| x.id != *id),
            SaveDrop(x) => put!(d.drops, x),
            DeleteDrop(id) => d.drops.retain(|x| x.id != *id),
            SaveConfig(c) => d.config = c.clone(),
            SaveDirectory(list) => d.directory = list.clone(),
        }
    }

    pub fn done_message(&self) -> &'static str {
        use Change::*;
        match self {
            SaveEmployee(_) => "Employee saved.",
            DeleteEmployee(_) => "Employee deleted.",
            SaveShift(_) => "Shift saved.",
            DeleteShift(_) => "Shift deleted.",
            SavePto(_) => "PTO saved.",
            DeletePto(_) => "PTO deleted.",
            SaveStatus(_) => "Status saved.",
            SetDayStatus(_) => "Status assigned.",
            ClearDayStatus { .. } => "Status cleared.",
            SavePickup(_) => "Pick-up shift added.",
            DeletePickup(_) => "Pick-up removed.",
            SaveCallIn(_) => "Call-in recorded. Employee removed from the schedule for this date.",
            DeleteCallIn(_) => "Call-in removed. Employee restored to the schedule.",
            SaveDrop(_) => "Shift dropped. Employee removed from the schedule for this date.",
            DeleteDrop(_) => "Dropped shift restored.",
            SaveConfig(_) => "Config saved.",
            SaveDirectory(_) => "Directory saved.",
        }
    }
}

/// Parses rows pasted from a spreadsheet: name, then optionally phone.
pub fn parse_contacts(raw: &str) -> Vec<Contact> {
    let clean = |s: &str| s.trim().trim_matches('"').trim().to_string();
    raw.lines()
        .filter_map(|line| {
            let sep = if line.contains('\t') { '\t' } else { ',' };
            let mut parts = line.split(sep);
            let name = clean(parts.next()?);
            let phone = clean(parts.next().unwrap_or(""));
            (!name.is_empty()).then(|| Contact { id: new_id(), name, phone, on_call: false })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_dates_and_times_in_every_form_sheets_returns() {
        assert_eq!(date_text(&json!("2026-01-05")), "2026-01-05");
        assert_eq!(date_text(&json!("1/5/2026")), "2026-01-05");
        assert_eq!(date_text(&json!(46027)), "2026-01-05");
        assert_eq!(date_text(&json!("")), "");
        assert_eq!(time_text(&json!(0.25)), "06:00");
        assert_eq!(time_text(&json!(22.0 / 24.0)), "22:00");
        assert_eq!(time_text(&json!("6:00")), "06:00");
        assert_eq!(time_text(&json!("2:30 PM")), "14:30");
        assert_eq!(time_text(&json!("12:00 AM")), "00:00");
        assert_eq!(text(&json!(5551234)), "5551234");
        assert_eq!(parse_time("25:00"), None);
    }

    #[test]
    fn blank_active_means_active() {
        let mut rows = BTreeMap::new();
        rows.insert(
            Tab::Employees,
            vec![
                vec![json!("a"), json!("Ann")],
                vec![],
                vec![json!("b"), json!("Bob"), json!("s"), json!("TRUE"), json!(true)],
            ],
        );
        let d = Data::from_rows(&rows);
        assert_eq!(d.employees.len(), 2);
        assert!(d.employees[0].active);
        assert!(d.employees[1].work_days[0] && d.employees[1].work_days[1]);
        assert!(!d.employees[1].work_days[2]);
    }

    #[test]
    fn pasted_contacts() {
        let c = parse_contacts("John Smith\t555-1234\r\n\r\n\"Jane\",555\nBob");
        let got: Vec<_> = c.iter().map(|c| (c.name.as_str(), c.phone.as_str())).collect();
        assert_eq!(got, [("John Smith", "555-1234"), ("Jane", "555"), ("Bob", "")]);
    }
}
