//! Who works when. Shared by the on-screen calendar and the published sheet.

use std::collections::{HashMap, HashSet};

use jiff::civil::Date;

use crate::model::{Data, Employee, Shift, Status, parse_date, today};

pub const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September",
    "October", "November", "December",
];

pub fn dow(d: Date) -> usize {
    d.weekday().to_sunday_zero_offset() as usize
}

/// Position (0..14) in the two-week rotation. Weeks run Sunday to Saturday and
/// the week number flips every 7 days counted from `cycle_start`.
pub fn day_index(date: Date, cycle_start: Date) -> usize {
    let days = date.since(cycle_start).map_or(0, |s| s.get_days()) as i64;
    let offset = days.rem_euclid(14) as usize;
    offset / 7 * 7 + dow(date)
}

/// Calendar month as weeks of Sunday..Saturday; `None` pads other months' days.
pub fn month_weeks(year: i16, month: i8) -> Vec<[Option<Date>; 7]> {
    let first = Date::constant(year, month, 1);
    let lead = dow(first);
    let days = first.days_in_month() as usize;
    (0..(lead + days).div_ceil(7))
        .map(|wk| {
            std::array::from_fn(|d| {
                let n = (wk * 7 + d + 1).checked_sub(lead)?;
                (1..=days).contains(&n).then(|| Date::constant(year, month, n as i8))
            })
        })
        .collect()
}

pub fn add_months(year: i16, month: i8, n: i32) -> (i16, i8) {
    let total = year as i32 * 12 + month as i32 - 1 + n;
    (total.div_euclid(12) as i16, (total.rem_euclid(12) + 1) as i8)
}

pub fn month_title(year: i16, month: i8) -> String {
    format!("{} {}", MONTHS[month as usize - 1], year)
}

pub struct Entry<'a> {
    pub employee: &'a Employee,
    /// Set when this is a pick-up rather than the regular rotation.
    pub pickup_id: Option<&'a str>,
    pub status: Option<&'a Status>,
}

/// Lookups for resolving any day of the schedule.
pub struct Schedule<'a> {
    pub data: &'a Data,
    cycle_start: Date,
    call_ins: HashSet<(&'a str, &'a str)>,
    drops: HashSet<(&'a str, &'a str)>,
    statuses: HashMap<(&'a str, &'a str), &'a Status>,
    pickups: HashMap<(&'a str, &'a str), Vec<(&'a str, &'a Employee)>>,
}

impl<'a> Schedule<'a> {
    pub fn new(data: &'a Data) -> Self {
        let mut statuses = HashMap::new();
        for ds in &data.day_statuses {
            if let Some(s) = data.statuses.iter().find(|s| s.id == ds.status_id) {
                statuses.insert((ds.employee_id.as_str(), ds.date.as_str()), s);
            }
        }
        let mut pickups: HashMap<_, Vec<_>> = HashMap::new();
        for p in &data.pickups {
            if let Some(e) = data.employee(&p.employee_id) {
                pickups
                    .entry((p.shift_id.as_str(), p.date.as_str()))
                    .or_default()
                    .push((p.id.as_str(), e));
            }
        }
        Self {
            data,
            cycle_start: parse_date(&data.config.cycle_start).unwrap_or_else(today),
            call_ins: data.call_ins.iter().map(|a| (&*a.employee_id, &*a.date)).collect(),
            drops: data.drops.iter().map(|a| (&*a.employee_id, &*a.date)).collect(),
            statuses,
            pickups,
        }
    }

    pub fn on_pto(&self, employee_id: &str, date: &str) -> bool {
        self.data.pto.iter().any(|p| {
            p.employee_id == employee_id && p.start.as_str() <= date && p.end.as_str() >= date
        })
    }

    pub fn called_in(&self, employee_id: &str, date: &str) -> bool {
        self.call_ins.contains(&(employee_id, date))
    }

    fn rotation(&self, e: &Employee, date: Date) -> bool {
        e.work_days[day_index(date, self.cycle_start)]
    }

    /// Regular staff in roster order, then pick-ups.
    pub fn entries(&self, shift: &Shift, date: Date) -> Vec<Entry<'a>> {
        let iso = date.to_string();
        let status = |id: &str| self.statuses.get(&(id, iso.as_str())).copied();
        let mut out: Vec<Entry<'a>> = self
            .data
            .employees
            .iter()
            .filter(|e| {
                e.active
                    && e.shift_id == shift.id
                    && self.rotation(e, date)
                    && !self.on_pto(&e.id, &iso)
                    && !self.call_ins.contains(&(e.id.as_str(), iso.as_str()))
                    && !self.drops.contains(&(e.id.as_str(), iso.as_str()))
            })
            .map(|e| Entry { employee: e, pickup_id: None, status: status(&e.id) })
            .collect();
        if let Some(list) = self.pickups.get(&(shift.id.as_str(), iso.as_str())) {
            out.extend(list.iter().map(|&(id, e)| Entry {
                employee: e,
                pickup_id: Some(id),
                status: status(&e.id),
            }));
        }
        out
    }

    /// Staff who can take an open slot: active and not already working,
    /// picked up elsewhere, or on PTO that day. Sorted by name.
    pub fn available(&self, date: Date) -> Vec<&'a Employee> {
        let iso = date.to_string();
        let mut v: Vec<&Employee> = self
            .data
            .employees
            .iter()
            .filter(|e| {
                e.active
                    && !self.rotation(e, date)
                    && !self.on_pto(&e.id, &iso)
                    && !self.data.pickups.iter().any(|p| p.date == iso && p.employee_id == e.id)
            })
            .collect();
        v.sort_by_key(|e| e.name.to_lowercase());
        v
    }

    pub fn pto_count(&self, date: &str) -> usize {
        let ids: HashSet<&str> = self
            .data
            .pto
            .iter()
            .filter(|p| p.start.as_str() <= date && p.end.as_str() >= date)
            .map(|p| p.employee_id.as_str())
            .collect();
        ids.len()
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::model::*;

    pub fn sample() -> Data {
        let mut d = Data::default();
        d.config.cycle_start = "2026-01-04".into(); // a Sunday
        d.shifts.push(Shift {
            id: "s1".into(),
            name: "1st".into(),
            start: "06:00".into(),
            end: "14:00".into(),
            color: "#c2deff".into(),
        });
        for (id, name, days) in [("a", "Ann", vec![1, 2, 8]), ("b", "Bob", vec![1]), ("c", "Cy", vec![])] {
            let mut e = Employee {
                id: id.into(),
                name: name.into(),
                shift_id: "s1".into(),
                active: true,
                ..Default::default()
            };
            for i in days {
                e.work_days[i] = true;
            }
            d.employees.push(e);
        }
        d
    }

    fn names(d: &Data, iso: &str) -> Vec<String> {
        Schedule::new(d)
            .entries(&d.shifts[0], parse_date(iso).unwrap())
            .iter()
            .map(|e| e.employee.name.clone())
            .collect()
    }

    #[test]
    fn rotation_index_matches_original() {
        let c = Date::constant(2026, 1, 4);
        assert_eq!(day_index(Date::constant(2026, 1, 4), c), 0);
        assert_eq!(day_index(Date::constant(2026, 1, 12), c), 8);
        assert_eq!(day_index(Date::constant(2026, 1, 18), c), 0);
        assert_eq!(day_index(Date::constant(2026, 1, 3), c), 13);
        assert_eq!(day_index(Date::constant(2025, 12, 28), c), 7);
        // Mid-week cycle start: week flips on that weekday, as in the web app.
        let wed = Date::constant(2026, 1, 7);
        assert_eq!(day_index(Date::constant(2026, 1, 13), wed), 2);
        assert_eq!(day_index(Date::constant(2026, 1, 14), wed), 10);
        // Across the US DST change.
        assert_eq!(day_index(Date::constant(2026, 3, 15), c), 0);
    }

    #[test]
    fn absences_remove_and_pickups_add() {
        let mut d = sample();
        assert_eq!(names(&d, "2026-01-05"), ["Ann", "Bob"]);
        assert_eq!(names(&d, "2026-01-12"), ["Ann"]);
        d.pto.push(Pto {
            id: "p".into(),
            employee_id: "a".into(),
            start: "2026-01-05".into(),
            end: "2026-01-06".into(),
            notes: String::new(),
        });
        assert_eq!(names(&d, "2026-01-05"), ["Bob"]);
        assert!(names(&d, "2026-01-06").is_empty());
        let off = |e: &str| Absence { id: "x".into(), employee_id: e.into(), date: "2026-01-05".into() };
        d.call_ins.push(off("b"));
        assert!(names(&d, "2026-01-05").is_empty());
        d.call_ins.clear();
        d.drops.push(off("b"));
        assert!(names(&d, "2026-01-05").is_empty());
        d.pickups.push(Pickup {
            id: "k".into(),
            employee_id: "c".into(),
            shift_id: "s1".into(),
            date: "2026-01-05".into(),
        });
        assert_eq!(names(&d, "2026-01-05"), ["Cy"]);
        assert!(Schedule::new(&d).available(Date::constant(2026, 1, 5)).is_empty());
        d.employees[0].active = false;
        assert!(names(&d, "2026-01-12").is_empty());
    }

    #[test]
    fn month_grid() {
        let w = month_weeks(2026, 2); // starts on Sunday, 28 days
        assert_eq!(w.len(), 4);
        assert_eq!(w[0][0], Some(Date::constant(2026, 2, 1)));
        let w = month_weeks(2026, 8); // starts on Saturday
        assert_eq!(w.len(), 6);
        assert_eq!(w[0][5], None);
        assert_eq!(w[0][6], Some(Date::constant(2026, 8, 1)));
        assert_eq!(add_months(2026, 12, 2), (2027, 2));
        assert_eq!(add_months(2026, 1, -1), (2025, 12));
    }
}
