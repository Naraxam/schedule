//! Made-up data for `--demo`, which runs without Google and saves nothing.

use crate::model::*;
use crate::settings::{Link, Settings};
use crate::sheets::MemorySheets;
use crate::{publish, store};

pub fn setup() -> (MemorySheets, Settings) {
    let api = MemorySheets::default();
    let book = api.create(store::DATA_TITLE, Tab::Employees.title()).expect("memory");
    let out = api.create(publish::PUBLISH_TITLE, "Sheet1").expect("memory");
    let data = store::load(&api, &book).expect("memory");

    let day = |n: i64| {
        let span = jiff::Span::new().days(n);
        today().checked_add(span).expect("near today").to_string()
    };
    let names = [
        "Avery Brooks", "Blake Carter", "Casey Dunn", "Drew Ellis", "Emery Fox", "Finley Grant",
        "Harper Hayes", "Jordan Ives", "Kai Jensen", "Logan Knox", "Morgan Lane", "Parker Moss",
        "Quinn Nash", "Reese Owens", "Rowan Price", "Sage Quill",
    ];
    let mut changes = vec![];
    for (i, name) in names.iter().enumerate() {
        changes.push(Change::SaveEmployee(Employee {
            id: format!("e{i}"),
            name: name.to_string(),
            shift_id: data.shifts[i % 5].id.clone(),
            work_days: std::array::from_fn(|d| (d + i * 2) % 7 < 5),
            active: i != 15,
            phone: format!("555-01{:02}", i),
        }));
    }
    let shift = |i: usize| data.shifts[i].id.clone();
    changes.extend([
        Change::SavePto(Pto {
            id: "p0".into(),
            employee_id: "e2".into(),
            start: day(-1),
            end: day(3),
            notes: "Family trip".into(),
        }),
        Change::SavePickup(Pickup {
            id: "k0".into(),
            employee_id: "e14".into(),
            shift_id: shift(1),
            date: day(1),
        }),
        Change::SetDayStatus(DayStatus {
            id: "s0".into(),
            employee_id: "e1".into(),
            date: day(0),
            status_id: data.statuses[1].id.clone(),
        }),
        Change::SaveDirectory(vec![
            Contact { id: "d0".into(), name: "Jordan Ives".into(), phone: "555-0107".into(), on_call: true },
            Contact { id: "d1".into(), name: "Front Desk".into(), phone: "555-0100".into(), on_call: false },
        ]),
    ]);
    let mut config = data.config.clone();
    for s in &data.shifts {
        config.slot_maxes.insert(s.id.clone(), 3);
    }
    changes.push(Change::SaveConfig(config));
    for c in &changes {
        store::commit(&api, &book, c).expect("memory");
    }
    let link = |id, title: &str| Some(Link { id, title: title.into() });
    let settings = Settings {
        data_sheet: link(book, store::DATA_TITLE),
        publish_sheet: link(out, publish::PUBLISH_TITLE),
        ..Default::default()
    };
    (api, settings)
}
