//! PTO and call-in pages.

use eframe::egui::{self, Color32, Sense, Ui};
use egui_extras::{Column, TableBuilder};

use super::{date_field, dialog, header, style::*};
use crate::app::{Action, App};
use crate::model::*;

fn table<'a>(ui: &'a mut Ui, id: &'static str) -> TableBuilder<'a> {
    TableBuilder::new(ui)
        .id_salt(id)
        .striped(false)
        .auto_shrink(false)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
}

fn text_cell(row: &mut egui_extras::TableRow, text: impl Into<egui::RichText>) {
    row.col(|ui| {
        ui.add(egui::Label::new(text.into()).selectable(false).truncate());
    });
}

fn white(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(Color32::WHITE)
        .inner_margin(egui::Margin::symmetric(12, 0))
        .show(ui, add);
}

pub fn pto(app: &mut App, ui: &mut Ui, data: &Data) {
    header(ui, "PTO requests", |ui| {
        if button(ui, "➕ Add PTO", GREEN).clicked() {
            app.pto_form = Some(Pto { id: new_id(), ..Default::default() });
        }
        let chosen = app.selected_pto.clone().filter(|id| data.pto.iter().any(|p| p.id == *id));
        if ui.add_enabled(chosen.is_some(), colored("🗑 Delete", RED, 13.0)).clicked()
            && let Some(id) = chosen
        {
            app.ask("Delete this PTO request?", "Delete", Action::Commit(Change::DeletePto(id)));
        }
    });
    let mut list: Vec<&Pto> = data.pto.iter().collect();
    list.sort_by(|a, b| a.start.cmp(&b.start));
    let now = today().to_string();
    white(ui, |ui| {
        if list.is_empty() {
            ui.add_space(20.0);
            ui.vertical_centered(|ui| muted(ui, "No PTO requests"));
            return;
        }
        table(ui, "pto")
            .sense(Sense::click())
            .column(Column::remainder().at_least(160.0).clip(true))
            .columns(Column::exact(120.0), 2)
            .column(Column::exact(60.0))
            .column(Column::remainder().at_least(200.0).clip(true))
            .header(34.0, |mut h| {
                for t in ["Employee", "Start", "End", "Days", "Notes"] {
                    text_cell(&mut h, bold(t, 13.0));
                }
            })
            .body(|body| {
                body.rows(32.0, list.len(), |mut row| {
                    let p = list[row.index()];
                    row.set_selected(app.selected_pto.as_deref() == Some(&p.id));
                    let name = data.employee(&p.employee_id).map_or("Unknown", |e| &e.name);
                    let current = p.start <= now && p.end >= now;
                    row.col(|ui| {
                        ui.add(egui::Label::new(bold(name, 13.5)).selectable(false).truncate());
                        if current {
                            badge(ui, "Off now", hex("#fff3cd"));
                        }
                    });
                    text_cell(&mut row, &p.start);
                    text_cell(&mut row, &p.end);
                    let days = parse_date(&p.start)
                        .zip(parse_date(&p.end))
                        .and_then(|(a, b)| b.since(a).ok())
                        .map_or(String::new(), |s| (s.get_days() + 1).to_string());
                    text_cell(&mut row, days);
                    text_cell(&mut row, &p.notes);
                    if row.response().clicked() {
                        app.selected_pto = Some(p.id.clone());
                    }
                });
            });
    });
}

pub fn pto_form(app: &mut App, ctx: &egui::Context, data: &Data) {
    let Some(mut p) = app.pto_form.take() else { return };
    let busy = app.busy();
    let ((save, cancel), close) = dialog(ctx, "pto-form", 360.0, |ui| {
        ui.label(bold("Add PTO request", 16.0));
        ui.add_space(8.0);
        ui.add_enabled_ui(!busy, |ui| {
            ui.label("Employee");
            let name = data.employee(&p.employee_id).map_or("Choose…", |e| &e.name);
            egui::ComboBox::from_id_salt("pto-employee").width(340.0).selected_text(name).show_ui(
                ui,
                |ui| {
                    let mut staff: Vec<_> = data.employees.iter().filter(|e| e.active).collect();
                    staff.sort_by_key(|e| e.name.to_lowercase());
                    for e in staff {
                        ui.selectable_value(&mut p.employee_id, e.id.clone(), &e.name);
                    }
                },
            );
            ui.label("First day off");
            date_field(ui, "pto-start", &mut p.start);
            ui.label("Last day off");
            date_field(ui, "pto-end", &mut p.end);
            ui.label("Notes");
            ui.add(egui::TextEdit::singleline(&mut p.notes).desired_width(340.0));
            ui.add_space(12.0);
            ui.horizontal(|ui| (button(ui, "Save", BLUE).clicked(), button(ui, "Cancel", GRAY).clicked()))
                .inner
        })
        .inner
    });
    if (cancel || close) && !busy {
        return;
    }
    if save {
        match (parse_date(&p.start), parse_date(&p.end)) {
            _ if p.employee_id.is_empty() => app.alert = Some("Choose an employee.".into()),
            (Some(a), Some(b)) if b >= a => app.commit(Change::SavePto(Pto {
                start: a.to_string(),
                end: b.to_string(),
                notes: p.notes.trim().into(),
                ..p.clone()
            })),
            (Some(_), Some(_)) => {
                app.alert = Some("The last day off can't be before the first.".into())
            }
            _ => app.alert = Some("Enter both dates as YYYY-MM-DD.".into()),
        }
    }
    app.pto_form = Some(p);
}

pub fn call_ins(app: &mut App, ui: &mut Ui, data: &Data) {
    header(ui, "Call-ins", |ui| {
        muted(ui, format!("{} recorded", data.call_ins.len()));
        muted(ui, "To add one, right-click a scheduled employee on the Calendar");
    });
    let mut list: Vec<&Absence> = data.call_ins.iter().collect();
    list.sort_by(|a, b| b.date.cmp(&a.date));
    white(ui, |ui| {
        if list.is_empty() {
            ui.add_space(20.0);
            ui.vertical_centered(|ui| muted(ui, "No call-ins recorded"));
            return;
        }
        table(ui, "call-ins")
            .column(Column::remainder().at_least(180.0).clip(true))
            .column(Column::exact(140.0))
            .column(Column::exact(220.0).clip(true))
            .column(Column::exact(110.0))
            .header(34.0, |mut h| {
                for t in ["Employee", "Date", "Shift", ""] {
                    text_cell(&mut h, bold(t, 13.0));
                }
            })
            .body(|body| {
                body.rows(36.0, list.len(), |mut row| {
                    let c = list[row.index()];
                    let employee = data.employee(&c.employee_id);
                    text_cell(&mut row, bold(employee.map_or("Unknown", |e| &e.name), 13.5));
                    text_cell(&mut row, &c.date);
                    row.col(|ui| {
                        if let Some(s) = employee.and_then(|e| data.shift(&e.shift_id)) {
                            badge(ui, &s.name, hex(&s.color));
                        }
                    });
                    row.col(|ui| {
                        if small_button(ui, "↩ Undo", GRAY).clicked() {
                            app.ask(
                                "Restore this employee to the schedule for that date?",
                                "Restore",
                                Action::Commit(Change::DeleteCallIn(c.id.clone())),
                            );
                        }
                    });
                });
            });
    });
}
