//! Reads and writes the scheduler's data spreadsheet.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use serde_json::{Value, json};

use crate::model::{Change, Data, Rows, Shift, Status, Tab, new_id, text};
use crate::sheets::{BookInfo, Error, Result, Sheets};

pub const DATA_TITLE: &str = "Employee Scheduler Data";

fn range(tab: Tab) -> String {
    let last = (b'A' + tab.headers().len() as u8 - 1) as char;
    format!("'{}'!A:{last}", tab.title())
}

fn tab_ids(info: &BookInfo) -> BTreeMap<Tab, i64> {
    Tab::ALL
        .iter()
        .filter_map(|&t| {
            info.sheets.iter().find(|s| s.title == t.title()).map(|s| (t, s.id))
        })
        .collect()
}

/// The book's tabs, and the rows of those in `tabs` that exist.
fn fetch(api: &dyn Sheets, book: &str, tabs: &[Tab]) -> Result<(BookInfo, BTreeMap<Tab, Rows>)> {
    let wanted: Vec<_> = tabs.iter().map(|&t| (t.title(), range(t))).collect();
    let (info, mut rows) = api.snapshot(book, &wanted)?;
    let found = tabs.iter().filter_map(|&t| Some((t, rows.remove(t.title())?))).collect();
    Ok((info, found))
}

/// Refuses a tab whose columns aren't ours, so linking the wrong spreadsheet
/// can't damage it. `None` means the tab is blank and needs its header.
fn check_header(tab: Tab, rows: &Rows) -> Result<Option<()>> {
    if rows.iter().all(|r| r.iter().all(|c| text(c).is_empty())) {
        return Ok(None);
    }
    let found = |i: usize| rows[0].get(i).map(text).unwrap_or_default();
    let want = tab.headers();
    if (0..2).all(|i| found(i).eq_ignore_ascii_case(want[i])) {
        return Ok(Some(()));
    }
    Err(Error::Other(format!(
        "The \"{}\" tab in the data sheet isn't in the scheduler's format (row 1 should start with \"{}\", \"{}\"). Check DATA_SHEET in the bridge script.",
        tab.title(), want[0], want[1]
    )))
}

fn header_request(tab: Tab, id: i64) -> Value {
    let cells: Vec<Value> = tab
        .headers()
        .iter()
        .map(|h| {
            json!({
                "userEnteredValue": {"stringValue": h},
                "userEnteredFormat": {
                    "backgroundColorStyle": {"rgbColor": crate::publish::rgb("#2d3750")},
                    "textFormat": {"bold": true, "foregroundColorStyle": {"rgbColor": crate::publish::rgb("#ffffff")}}
                }
            })
        })
        .collect();
    json!({"updateCells": {
        "start": {"sheetId": id, "rowIndex": 0, "columnIndex": 0},
        "rows": [{"values": cells}],
        "fields": "userEnteredValue,userEnteredFormat(backgroundColorStyle,textFormat)"
    }})
}

pub fn free_id(taken: &mut Vec<i64>) -> i64 {
    let id = (1001..).find(|i| !taken.contains(i)).expect("endless range");
    taken.push(id);
    id
}

/// Loads everything, first adding any missing tabs and the starter shifts and
/// statuses, as the web app does.
pub fn load(api: &dyn Sheets, book: &str) -> Result<Data> {
    let (info, mut rows) = fetch(api, book, &Tab::ALL)?;
    let mut ids = tab_ids(&info);

    let mut setup = vec![];
    for (&tab, list) in &rows {
        if check_header(tab, list)?.is_none() {
            setup.push(header_request(tab, ids[&tab]));
        }
    }
    let mut taken: Vec<i64> = info.sheets.iter().map(|s| s.id).collect();
    for tab in Tab::ALL {
        if let Entry::Vacant(slot) = ids.entry(tab) {
            let id = free_id(&mut taken);
            setup.push(json!({"addSheet": {"properties": {
                "sheetId": id, "title": tab.title(), "gridProperties": {
                    "rowCount": 1000, "columnCount": 26, "frozenRowCount": 1
                }
            }}}));
            setup.push(header_request(tab, id));
            slot.insert(id);
        }
    }
    api.batch(book, setup)?;

    for list in rows.values_mut() {
        if !list.is_empty() {
            list.remove(0);
        }
    }
    let mut data = Data::from_rows(&rows);

    let mut seed = vec![];
    if data.shifts.is_empty() {
        for (name, start, end, color) in [
            ("1st Shift", "06:00", "14:00", "#c2deff"),
            ("2nd Shift", "14:00", "22:00", "#beefc0"),
            ("3rd Shift", "22:00", "06:00", "#fffcb0"),
            ("Day Shift", "08:00", "16:00", "#ffd9b0"),
            ("Night Shift", "20:00", "08:00", "#d8bfff"),
        ] {
            seed.push(Change::SaveShift(Shift {
                id: new_id(),
                name: name.into(),
                start: start.into(),
                end: end.into(),
                color: color.into(),
            }));
        }
    }
    let starters = [("On Call", "#e67e22"), ("Training", "#8e44ad"), ("Modified", "#16a085")];
    for (name, color) in starters.into_iter().skip(data.statuses.len()) {
        seed.push(Change::SaveStatus(Status {
            id: new_id(),
            name: name.into(),
            color: color.into(),
        }));
    }
    // New IDs never match an existing row, so these all append.
    let requests = seed.iter().flat_map(|c| c.plan(&rows, &ids)).collect();
    api.batch(book, requests)?;
    for c in &seed {
        c.apply(&mut data);
    }
    Ok(data)
}

/// Writes one change. Rows are looked up fresh by ID, so edits made elsewhere
/// since the last refresh aren't overwritten by position.
pub fn commit(api: &dyn Sheets, book: &str, change: &Change) -> Result<()> {
    let tabs = change.tabs();
    let (info, mut rows) = fetch(api, book, &tabs)?;
    let ids = tab_ids(&info);
    if let Some(t) = tabs.iter().find(|t| !ids.contains_key(t)) {
        return Err(Error::Other(format!(
            "The \"{}\" tab is missing from the data spreadsheet. Refresh to recreate it.",
            t.title()
        )));
    }
    for (&tab, list) in rows.iter_mut() {
        if check_header(tab, list)?.is_none() {
            return Err(Error::Other(format!(
                "The \"{}\" tab has no header row. Refresh to repair it.",
                tab.title()
            )));
        }
        list.remove(0);
    }
    api.batch(book, change.plan(&rows, &ids))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;
    use crate::sheets::MemorySheets;

    fn setup() -> (MemorySheets, String, Data) {
        let api = MemorySheets::default();
        let book = api.create(DATA_TITLE, Tab::Employees.title()).unwrap();
        let data = load(&api, &book).unwrap();
        (api, book, data)
    }

    /// Commits, applies locally, and checks a fresh load agrees.
    fn run(api: &MemorySheets, book: &str, data: &mut Data, change: Change) {
        commit(api, book, &change).unwrap();
        change.apply(data);
        assert_eq!(load(api, book).unwrap(), *data, "after {change:?}");
    }

    #[test]
    fn first_load_builds_tabs_and_starters_once() {
        let (api, book, data) = setup();
        assert_eq!(data.shifts.len(), 5);
        assert_eq!(data.statuses.len(), 3);
        assert_eq!(api.info(&book).unwrap().sheets.len(), 10);
        assert_eq!(load(&api, &book).unwrap(), data);
    }

    #[test]
    fn every_change_round_trips() {
        let (api, book, mut d) = setup();
        let d = &mut d;
        let shift = d.shifts[0].id.clone();
        let emp = |id: &str| Employee {
            id: id.into(),
            name: format!("=Name {id}"),
            shift_id: shift.clone(),
            work_days: std::array::from_fn(|i| i % 3 == 0),
            active: true,
            phone: "0555-1234".into(),
        };
        let off = |id: &str, e: &str| Absence {
            id: id.into(),
            employee_id: e.into(),
            date: "2026-03-08".into(),
        };
        let pickup = |id: &str, e: &str| Pickup {
            id: id.into(),
            employee_id: e.into(),
            shift_id: shift.clone(),
            date: "2026-03-09".into(),
        };
        let status = |id: &str, s: usize, d: &Data| DayStatus {
            id: id.into(),
            employee_id: "e1".into(),
            date: "2026-03-08".into(),
            status_id: d.statuses[s].id.clone(),
        };
        let go = |d: &mut Data, c| run(&api, &book, d, c);

        for id in ["e1", "e2", "e3"] {
            go(d, Change::SaveEmployee(emp(id)));
        }
        go(d, Change::SaveEmployee(Employee { active: false, ..emp("e2") }));
        for (i, e) in ["e1", "e2", "e1"].iter().enumerate() {
            go(d, Change::SaveCallIn(off(&format!("c{i}"), e)));
            go(d, Change::SaveDrop(off(&format!("d{i}"), e)));
            go(d, Change::SavePickup(pickup(&format!("k{i}"), e)));
            go(d, Change::SavePto(Pto {
                id: format!("p{i}"),
                employee_id: e.to_string(),
                start: "2026-03-01".into(),
                end: "2026-03-02".into(),
                notes: "trip".into(),
            }));
        }
        go(d, Change::SetDayStatus(status("x1", 0, d)));
        go(d, Change::SetDayStatus(status("x2", 1, d))); // replaces, same day
        assert_eq!(d.day_statuses.len(), 1);
        go(d, Change::ClearDayStatus { employee_id: "e1".into(), date: "2026-03-08".into() });
        go(d, Change::SetDayStatus(status("x3", 2, d)));
        go(d, Change::DeleteCallIn("c1".into()));
        go(d, Change::DeleteDrop("d1".into()));
        go(d, Change::DeletePickup("k1".into()));
        go(d, Change::DeletePto("p1".into()));
        go(d, Change::DeleteEmployee("e1".into()));
        assert!(d.call_ins.is_empty() && d.pto.is_empty() && d.day_statuses.is_empty());

        let mut config = d.config.clone();
        config.cycle_start = "2026-01-04".into();
        config.slot_maxes.insert(shift.clone(), 7);
        go(d, Change::SaveConfig(config.clone()));
        config.slot_maxes.insert(shift.clone(), 3);
        go(d, Change::SaveConfig(config));

        let contact = |n: &str, on_call| Contact { id: new_id(), name: n.into(), phone: "1".into(), on_call };
        go(d, Change::SaveDirectory(vec![contact("A", true), contact("B", false), contact("C", false)]));
        go(d, Change::SaveDirectory(vec![contact("D", false)]));
        go(d, Change::SaveDirectory(vec![]));

        go(d, Change::SavePickup(pickup("k9", "e2")));
        go(d, Change::DeleteShift(shift.clone()));
        assert!(d.employees.iter().all(|e| e.shift_id.is_empty()) && d.pickups.is_empty());
        if let Ok(path) = std::env::var("DUMP_REQUESTS") {
            let log = serde_json::to_string(&*api.log.lock().unwrap()).unwrap();
            std::fs::write(path + ".store.json", log).unwrap();
        }
    }

    #[test]
    fn foreign_spreadsheet_is_left_alone() {
        let api = MemorySheets::default();
        let book = api.create("Payroll", "Employees").unwrap();
        let theirs = vec![vec![json!("Name"), json!("Salary")]];
        api.books.lock().unwrap().get_mut(&book).unwrap().1[0].rows = theirs.clone();
        assert!(load(&api, &book).is_err());
        let books = api.books.lock().unwrap();
        assert_eq!(books[&book].1.len(), 1);
        assert_eq!(books[&book].1[0].rows, theirs);
    }

    #[test]
    fn rows_moved_by_someone_else_are_still_found() {
        let (api, book, mut d) = setup();
        for id in ["a", "b"] {
            let c = Change::SaveCallIn(Absence { id: id.into(), employee_id: "e".into(), date: "2026-01-01".into() });
            run(&api, &book, &mut d, c);
        }
        commit(&api, &book, &Change::DeleteCallIn("a".into())).unwrap(); // another PC
        commit(&api, &book, &Change::DeleteCallIn("b".into())).unwrap();
        assert!(load(&api, &book).unwrap().call_ins.is_empty());
    }
}
