//! Clicks through the real interface off-screen, against the demo data.
//! Set UI_SHOTS to a folder to also save pictures of each page.

use std::time::Duration;

use eframe::egui::{Key, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use crate::app::{App, Page};
use crate::model::*;
use crate::publish::months_from;
use crate::schedule::month_title;

type Ui = Harness<'static, Option<App>>;

fn start() -> Ui {
    let builder = Harness::builder().with_size(vec2(1280.0, 820.0)).with_max_steps(60);
    let builder = if std::env::var_os("UI_SHOTS").is_some() { builder.wgpu() } else { builder };
    let mut h = builder.build_ui_state(
        |ui, app: &mut Option<App>| {
            if let Some(app) = app {
                app.tick(ui.ctx());
                super::show(app, ui);
            }
        },
        None,
    );
    let app = App::new(&h.ctx, true);
    *h.state_mut() = Some(app);
    settle(&mut h);
    h
}

fn app(h: &mut Ui) -> &mut App {
    h.state_mut().as_mut().unwrap()
}

/// Runs frames until background work is finished.
fn settle(h: &mut Ui) {
    for _ in 0..200 {
        h.run_steps(3);
        let a = app(h);
        if !a.busy() && !a.publishing {
            h.run_steps(3);
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("background work never finished");
}

fn click(h: &mut Ui, label: &str) {
    h.get_by_label(label).click();
    settle(h);
}

fn go(h: &mut Ui, page: Page) {
    app(h).page = page;
    settle(h);
}

fn data(h: &mut Ui) -> Data {
    (**app(h).data.as_ref().unwrap()).clone()
}

fn shot(h: &mut Ui, name: &str) {
    if let Some(dir) = std::env::var_os("UI_SHOTS") {
        let path = std::path::Path::new(&dir).join(format!("{name}.png"));
        h.render().unwrap().save(path).unwrap();
    }
}

/// The accessible name of somebody's cell on the calendar today.
fn working_today(h: &mut Ui) -> (String, String) {
    let d = data(h);
    let schedule = crate::schedule::Schedule::new(&d);
    for s in &d.shifts {
        if let Some(e) = schedule.entries(s, today()).iter().find(|e| e.pickup_id.is_none()) {
            return (e.employee.id.clone(), format!("{}, {}, {}", e.employee.name, s.name, today()));
        }
    }
    panic!("nobody works today in the demo data");
}

/// The calendar only draws visible weeks, so bring today's into view.
fn show_today(h: &mut Ui) {
    go(h, Page::Calendar);
    let (_, cell) = working_today(h);
    for _ in 0..40 {
        if h.query_by_label(&cell).is_some() {
            h.get_by_label(&cell).scroll_to_me();
            h.run_steps(30);
            return;
        }
        h.hover_at(eframe::egui::pos2(700.0, 500.0));
        h.event(eframe::egui::Event::MouseWheel {
            unit: eframe::egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -300.0),
            phase: eframe::egui::TouchPhase::Move,
            source: eframe::egui::MouseWheelSource::Wheel,
            modifiers: Default::default(),
        });
        h.run_steps(20);
    }
    panic!("today never came into view");
}

#[test]
fn add_edit_and_delete_an_employee() {
    let mut h = start();
    go(&mut h, Page::Employees);
    shot(&mut h, "employees");
    click(&mut h, "➕ Add employee");
    click(&mut h, "Save");
    assert!(app(&mut h).alert.is_some(), "a blank name is refused");
    app(&mut h).alert = None;
    app(&mut h).focus_editor = true;
    h.run_steps(3);
    h.event(eframe::egui::Event::Text("Aaron Test".into()));
    h.run_steps(3);
    h.get_all_by_label("Tu").next().unwrap().click();
    h.run_steps(3);
    shot(&mut h, "employee-edit");
    click(&mut h, "Save");
    let d = data(&mut h);
    let e = d.employees.iter().find(|e| e.name == "Aaron Test").expect("saved");
    assert!(e.work_days[2] && e.work_days.iter().filter(|d| **d).count() == 1);
    assert!(app(&mut h).employee_edit.is_none());
    assert!(app(&mut h).settings.unpublished);

    // Clicking a row opens it; Escape closes it without saving.
    h.get_by_label("Aaron Test").click();
    settle(&mut h);
    assert!(app(&mut h).employee_edit.is_some());
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(app(&mut h).employee_edit.is_none());

    // Aaron sorts first, so the first delete button is his.
    h.get_all_by_label("🗑").next().unwrap().click();
    settle(&mut h);
    shot(&mut h, "confirm");
    click(&mut h, "Delete");
    assert!(!data(&mut h).employees.iter().any(|e| e.name == "Aaron Test"));
}

#[test]
fn calendar_status_call_in_and_drop() {
    let mut h = start();
    show_today(&mut h);
    shot(&mut h, "calendar");
    let (id, cell) = working_today(&mut h);
    let iso = today().to_string();

    click(&mut h, &cell);
    shot(&mut h, "popup-status");
    click(&mut h, "Modified");
    let d = data(&mut h);
    let set = d.day_statuses.iter().find(|s| s.employee_id == id && s.date == iso).unwrap();
    assert_eq!(set.status_id, d.statuses[2].id);
    assert!(app(&mut h).popup.is_none());

    h.get_by_label(&cell).click_secondary();
    settle(&mut h);
    shot(&mut h, "popup-absence");
    click(&mut h, "📵 Mark as call-in");
    assert!(data(&mut h).call_ins.iter().any(|c| c.employee_id == id && c.date == iso));
    assert!(h.query_by_label(&cell).is_none(), "off the schedule");

    go(&mut h, Page::CallIns);
    shot(&mut h, "call-ins");
    click(&mut h, "↩ Undo");
    click(&mut h, "Restore");
    assert!(data(&mut h).call_ins.is_empty());

    show_today(&mut h);
    h.get_by_label(&cell).click_secondary();
    settle(&mut h);
    click(&mut h, "🔄 Drop shift");
    assert_eq!(data(&mut h).drops.len(), 1);

    // An open slot on the same shift offers to restore, and lists pick-ups.
    let shift = cell.split(", ").nth(1).unwrap().to_string();
    let slot = format!("Open slot, {shift}, {iso}");
    h.get_all_by_label(&slot).next().unwrap().click();
    settle(&mut h);
    shot(&mut h, "popup-pickup");
    let name = cell.split(", ").next().unwrap().to_string();
    click(&mut h, &format!("↩ Restore {name}"));
    assert!(data(&mut h).drops.is_empty());
}

#[test]
fn pickup_can_be_added_and_removed() {
    let mut h = start();
    show_today(&mut h);
    let d = data(&mut h);
    let schedule = crate::schedule::Schedule::new(&d);
    let person = schedule.available(today())[0].clone();
    let shift = d
        .shifts
        .iter()
        .find(|s| schedule.entries(s, today()).len() < 3)
        .expect("an open slot today");
    let slot = format!("Open slot, {}, {}", shift.name, today());
    h.get_all_by_label(&slot).next().unwrap().click();
    settle(&mut h);
    click(&mut h, &person.name);
    click(&mut h, "Add to schedule");
    let cell = format!("{}, {}, {}", person.name, shift.name, today());
    h.get_by_label(&cell).click_secondary();
    settle(&mut h);
    click(&mut h, "Remove");
    assert_eq!(data(&mut h).pickups, d.pickups);
}

#[test]
fn clicking_elsewhere_closes_the_popup() {
    let mut h = start();
    show_today(&mut h);
    let (_, cell) = working_today(&mut h);
    click(&mut h, &cell);
    assert!(app(&mut h).popup.is_some());
    h.get_by_label("Next ▶").hover();
    h.get_by_label(&month_title(today().year(), today().month())).click();
    settle(&mut h);
    assert!(app(&mut h).popup.is_none());
}

#[test]
fn pto_form_checks_dates() {
    let mut h = start();
    go(&mut h, Page::Pto);
    shot(&mut h, "pto");
    click(&mut h, "➕ Add PTO");
    shot(&mut h, "pto-form");
    // The date picker has to work on top of the dialog.
    let at = eframe::egui::pos2(594.0, 390.0);
    h.hover_at(at);
    h.drag_at(at);
    h.drop_at(at);
    settle(&mut h);
    shot(&mut h, "date-picker");
    let saves: Vec<_> = h.get_all_by_label("Save").map(|n| n.rect().center()).collect();
    let at = *saves.iter().max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    h.hover_at(at);
    h.drag_at(at);
    h.drop_at(at);
    settle(&mut h);
    let picked = app(&mut h).pto_form.as_ref().unwrap().start.clone();
    assert_eq!(picked, today().to_string());
    let mut form = app(&mut h).pto_form.clone().unwrap();
    form.employee_id = "e0".into();
    form.start = "2026-05-10".into();
    form.end = "2026-05-01".into();
    app(&mut h).pto_form = Some(form.clone());
    click(&mut h, "Save");
    assert!(app(&mut h).alert.take().is_some());
    form.end = "5/12/2026".into();
    app(&mut h).pto_form = Some(form);
    settle(&mut h);
    click(&mut h, "Save");
    let d = data(&mut h);
    assert_eq!(d.pto.last().unwrap().end, "2026-05-12");
    assert!(app(&mut h).pto_form.is_none());
}

#[test]
fn config_and_directory() {
    let mut h = start();
    go(&mut h, Page::Config);
    shot(&mut h, "config");
    app(&mut h).drafts.config.cycle_start = "2026-01-04".into();
    // An unrelated save must not lose the unsaved date.
    let shift = Shift { id: "new".into(), name: "Swing".into(), color: "#ffffff".into(), ..Default::default() };
    app(&mut h).commit(Change::SaveShift(shift));
    settle(&mut h);
    app(&mut h).refresh();
    settle(&mut h);
    assert_eq!(app(&mut h).drafts.config.cycle_start, "2026-01-04");
    click(&mut h, "💾 Save config");
    let d = data(&mut h);
    assert_eq!(d.config.cycle_start, "2026-01-04");
    assert_eq!(d.config.slot_maxes["new"], DEFAULT_SLOTS);

    app(&mut h).drafts.directory.extend(parse_contacts("New Person\t555"));
    settle(&mut h);
    h.get_by_label("💾 Save directory").scroll_to_me();
    h.run_steps(30);
    shot(&mut h, "config-directory");
    click(&mut h, "💾 Save directory");
    assert_eq!(data(&mut h).directory.last().unwrap().name, "New Person");
}

#[test]
fn publish_button_and_auto_publish() {
    let mut h = start();
    app(&mut h).settings.unpublished = true;
    click(&mut h, "📊 Publish schedule");
    let a = app(&mut h);
    assert!(!a.settings.unpublished && a.publish_error.is_none());
    assert_eq!(a.settings.last_published, Some(today().to_string()));
    let [(y, m), ..] = months_from(today());
    assert!(app(&mut h).published_tabs().contains(&month_title(y, m)));

    app(&mut h).set_auto_publish(true);
    app(&mut h).commit(Change::DeletePto("p0".into()));
    settle(&mut h);
    assert!(app(&mut h).settings.unpublished, "waits for the delay");
    app(&mut h).publish_now_if_scheduled();
    settle(&mut h);
    assert!(!app(&mut h).settings.unpublished);
}

#[test]
fn update_button_warns_about_unsaved_edits() {
    use crate::update::Outcome;
    let mut h = start();
    assert!(h.query_by_label("Restart to update").is_none());
    app(&mut h).update = Some(Outcome::Failed(semver::Version::new(9, 0, 0), "No access.".into()));
    settle(&mut h);
    h.get_by_label("Get the update");
    app(&mut h).update = Some(Outcome::Installed(semver::Version::new(9, 0, 0)));
    app(&mut h).drafts.config.cycle_start = "2026-01-04".into();
    settle(&mut h);
    shot(&mut h, "update");
    click(&mut h, "Restart to update");
    assert!(app(&mut h).confirm.is_some());
    click(&mut h, "Cancel");
    assert!(app(&mut h).confirm.is_none());
}

#[test]
fn first_run_setup_page() {
    let mut h = start();
    let a = app(&mut h);
    a.demo = false;
    a.data = None;
    // Not loaded from Windows, so a real connection on this PC isn't touched.
    a.bridge = Some(std::sync::Arc::new(crate::bridge::Bridge::disconnected()));
    a.settings = Default::default();
    a.page = Page::Google;
    h.run_steps(5);
    h.get_by_label("Connect");
    shot(&mut h, "google");
}
