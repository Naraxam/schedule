//! Employee list with in-place editing.

use eframe::egui::{self, Align2, Color32, Key, Sense, Ui, vec2};
use egui_extras::{Column, TableBuilder};

use super::{header, style::*};
use crate::app::{Action, App};
use crate::model::*;

const DAYS: [&str; 7] = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];

fn pills(ui: &mut Ui, days: &mut [bool; 14], week: usize, editable: bool) {
    ui.spacing_mut().item_spacing.x = 2.0;
    for (i, label) in DAYS.iter().enumerate() {
        let on = &mut days[week * 7 + i];
        let sense = if editable { Sense::click() } else { Sense::hover() };
        let (rect, res) = ui.allocate_exact_size(vec2(26.0, 20.0), sense);
        if editable {
            res.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::CheckBox, true, *on, *label)
            });
            if res.clicked() {
                *on = !*on;
            }
        }
        let (bg, fg) = if *on { (BLUE, Color32::WHITE) } else { (hex("#e8eaf0"), hex("#8a90a0")) };
        ui.painter().rect_filled(rect, 3.0, bg);
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, bold_font(11.0), fg);
    }
}

pub fn shift_label(s: &Shift) -> String {
    format!("{} ({}–{})", s.name, s.start, s.end)
}

pub fn show(app: &mut App, ui: &mut Ui, data: &Data) {
    let active = data.employees.iter().filter(|e| e.active).count();
    header(ui, "Employees", |ui| {
        muted(ui, format!("{active} active / {} total", data.employees.len()));
        if button(ui, "➕ Add employee", GREEN).clicked() && app.employee_edit.is_none() {
            app.employee_edit = Some(Employee { id: new_id(), active: true, ..Default::default() });
            app.focus_editor = true;
        }
        muted(ui, "Click a row to edit it");
    });

    let mut sorted: Vec<&Employee> = data.employees.iter().collect();
    sorted.sort_by_key(|e| e.name.to_lowercase());
    // A new employee is edited in an extra row at the top, next to the button.
    let adding = app.employee_edit.as_ref().filter(|e| data.employee(&e.id).is_none()).is_some();

    egui::Frame::new().fill(Color32::WHITE).inner_margin(egui::Margin::symmetric(12, 0)).show(ui, |ui| {
        TableBuilder::new(ui)
            .id_salt("employees")
            .striped(false)
            .sense(Sense::click())
            .auto_shrink(false)
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::remainder().at_least(150.0).clip(true))
            .column(Column::exact(120.0).clip(true))
            .column(Column::exact(190.0).clip(true))
            .columns(Column::exact(200.0), 2)
            .column(Column::exact(190.0))
            .header(34.0, |mut h| {
                for t in ["Name", "Phone", "Shift", "Week 1", "Week 2", "Active"] {
                    h.col(|ui| {
                        ui.label(bold(t, 13.0));
                    });
                }
            })
            .body(|mut body| {
                if adding {
                    body.row(46.0, |mut row| edit_row(app, &mut row, data));
                }
                for e in sorted {
                    if app.employee_edit.as_ref().is_some_and(|x| x.id == e.id) {
                        body.row(46.0, |mut row| edit_row(app, &mut row, data));
                    } else {
                        body.row(40.0, |mut row| view_row(app, &mut row, data, e));
                    }
                }
            });
    });
}

fn view_row(app: &mut App, row: &mut egui_extras::TableRow, data: &Data, e: &Employee) {
    let color = if e.active { TEXT } else { hex("#8a90a0") };
    row.col(|ui| {
        ui.add(egui::Label::new(bold(&e.name, 13.5).color(color)).selectable(false).truncate());
    });
    row.col(|ui| {
        ui.add(egui::Label::new(egui::RichText::new(&e.phone).color(color)).selectable(false));
    });
    row.col(|ui| match data.shift(&e.shift_id) {
        Some(s) => {
            badge(ui, &s.name, hex(&s.color));
            ui.add(
                egui::Label::new(
                    egui::RichText::new(format!("{}–{}", s.start, s.end)).size(11.5).color(MUTED),
                )
                .selectable(false),
            );
        }
        None => {
            muted(ui, "No shift");
        }
    });
    let mut days = e.work_days;
    row.col(|ui| pills(ui, &mut days, 0, false));
    row.col(|ui| pills(ui, &mut days, 1, false));
    row.col(|ui| {
        let (label, tip) = if e.active {
            ("✔ Active", "Click to mark inactive")
        } else {
            ("✖ Inactive", "Click to mark active")
        };
        if ui.add_sized([90.0, 24.0], egui::Button::new(label)).on_hover_text(tip).clicked() {
            app.commit(Change::SaveEmployee(Employee { active: !e.active, ..e.clone() }));
        }
        let trash = egui::Button::new(egui::RichText::new("🗑").color(RED));
        if ui.add(trash).on_hover_text("Delete employee").clicked() {
            app.ask(
                format!(
                    "Delete \"{}\"?\n\nAll their PTO, statuses, pick-up shifts, call-ins and dropped shifts will also be removed.",
                    e.name
                ),
                "Delete",
                Action::Commit(Change::DeleteEmployee(e.id.clone())),
            );
        }
    });
    if row.response().clicked() && app.employee_edit.is_none() {
        app.employee_edit = Some(e.clone());
        app.focus_editor = true;
    }
}

fn edit_row(app: &mut App, row: &mut egui_extras::TableRow, data: &Data) {
    let Some(mut e) = app.employee_edit.take() else { return };
    let (mut save, mut cancel) = (false, false);
    row.set_selected(true);
    let keys = |ui: &Ui, res: &egui::Response, save: &mut bool| {
        if res.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            *save = true;
        }
    };
    row.col(|ui| {
        let res = ui.add(
            egui::TextEdit::singleline(&mut e.name)
                .hint_text("Employee name")
                .desired_width(ui.available_width() - 8.0),
        );
        if std::mem::take(&mut app.focus_editor) {
            res.request_focus();
        }
        keys(ui, &res, &mut save);
        cancel |= ui.input(|i| i.key_pressed(Key::Escape));
    });
    row.col(|ui| {
        let res = ui.add(
            egui::TextEdit::singleline(&mut e.phone)
                .hint_text("Phone")
                .desired_width(ui.available_width() - 8.0),
        );
        keys(ui, &res, &mut save);
    });
    row.col(|ui| {
        let current = data.shift(&e.shift_id).map_or("No shift".into(), shift_label);
        egui::ComboBox::from_id_salt("employee-shift")
            .width(176.0)
            .selected_text(current)
            .truncate()
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut e.shift_id, String::new(), "No shift");
                for s in &data.shifts {
                    ui.selectable_value(&mut e.shift_id, s.id.clone(), shift_label(s));
                }
            });
    });
    row.col(|ui| pills(ui, &mut e.work_days, 0, true));
    row.col(|ui| pills(ui, &mut e.work_days, 1, true));
    row.col(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.checkbox(&mut e.active, "Active");
        save |= small_button(ui, "Save", BLUE).clicked();
        cancel |= small_button(ui, "Cancel", GRAY).clicked();
    });
    if cancel {
        return;
    }
    if save {
        let clean = Employee {
            name: e.name.trim().into(),
            phone: e.phone.trim().into(),
            ..e.clone()
        };
        if clean.name.is_empty() {
            app.alert = Some("Enter a name for this employee.".into());
        } else {
            app.commit(Change::SaveEmployee(clean));
        }
    }
    app.employee_edit = Some(e);
}
