//! Configuration page: cycle, statuses, shifts, slot limits, directory.

use eframe::egui::{self, Color32, Frame, Sense, Ui, vec2};

use super::{color_field, date_field, dialog, header, open_book, style::*};
use crate::app::{Action, App, Book};
use crate::model::*;

fn section(ui: &mut Ui, title: &str, note: &str, add: impl FnOnce(&mut Ui)) {
    Frame::new().fill(Color32::WHITE).corner_radius(6).inner_margin(16).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(bold(title, 14.0));
            muted(ui, note);
        });
        ui.separator();
        add(ui);
    });
    ui.add_space(10.0);
}

pub fn show(app: &mut App, ui: &mut Ui, data: &Data) {
    header(ui, "Configuration", |ui| {
        if button(ui, "💾 Save config", BLUE).clicked() {
            save_config(app, data);
        }
        if app.drafts.config != data.config {
            ui.colored_label(AMBER, "Unsaved changes");
        }
        if button(ui, "📋 Open data sheet", GRAY).clicked() {
            open_book(app, Book::Data);
        }
    });
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        Frame::new().inner_margin(16).show(ui, |ui| {
            section(ui, "Cycle and pick-up settings", "Saved with \"Save config\"", |ui| {
                egui::Grid::new("cycle").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                    ui.label("Cycle start date");
                    date_field(ui, "cycle-start", &mut app.drafts.config.cycle_start);
                    ui.end_row();
                    ui.label("Pick-up shift color");
                    color_field(ui, &mut app.drafts.config.pickup_color);
                    ui.end_row();
                });
            });
            section(ui, "Max employees per shift", "Saved with \"Save config\"", |ui| {
                egui::Grid::new("slots").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                    for s in &data.shifts {
                        ui.label(&s.name);
                        let mut n = app.drafts.config.slots(&s.id);
                        if ui.add(egui::DragValue::new(&mut n).range(1..=99)).changed() {
                            app.drafts.config.slot_maxes.insert(s.id.clone(), n);
                        }
                        ui.end_row();
                    }
                });
            });
            section(ui, "Special statuses", "Assign to any employee on any calendar day", |ui| {
                let mut save = None;
                for s in app.drafts.statuses.iter_mut().take(3) {
                    ui.horizontal(|ui| {
                        color_field(ui, &mut s.color);
                        ui.add(egui::TextEdit::singleline(&mut s.name).desired_width(260.0));
                        let changed = data.statuses.iter().find(|x| x.id == s.id) != Some(s);
                        if ui.add_enabled(changed, colored("Save", BLUE, 12.0)).clicked() {
                            save = Some(Status { name: s.name.trim().into(), ..s.clone() });
                        }
                    });
                }
                match save {
                    Some(s) if s.name.is_empty() => {
                        app.alert = Some("Enter a name for this status.".into())
                    }
                    Some(s) => app.commit(Change::SaveStatus(s)),
                    None => {}
                }
            });
            section(ui, "Shifts", "Colors are used here and in the published schedule", |ui| {
                shifts(app, ui, data)
            });
            section(ui, "Staff directory", "Shown beside the published schedule. Separate from the employee list.", |ui| {
                directory(app, ui, data)
            });
        });
    });
}

fn save_config(app: &mut App, data: &Data) {
    let Some(start) = parse_date(&app.drafts.config.cycle_start) else {
        app.alert = Some("Enter the cycle start date as YYYY-MM-DD.".into());
        return;
    };
    let draft = &app.drafts.config;
    let config = Config {
        cycle_start: start.to_string(),
        pickup_color: draft.pickup_color.clone(),
        slot_maxes: data.shifts.iter().map(|s| (s.id.clone(), draft.slots(&s.id))).collect(),
    };
    app.commit(Change::SaveConfig(config));
}

fn shifts(app: &mut App, ui: &mut Ui, data: &Data) {
    let chosen = app.selected_shift.as_ref().and_then(|id| data.shift(id)).cloned();
    ui.horizontal(|ui| {
        if small_button(ui, "➕ Add", GREEN).clicked() {
            app.shift_form = Some(Shift {
                id: new_id(),
                name: String::new(),
                start: "08:00".into(),
                end: "16:00".into(),
                color: SHIFT_COLORS[data.shifts.len() % SHIFT_COLORS.len()].into(),
            });
        }
        if ui.add_enabled(chosen.is_some(), colored("✏ Edit", BLUE, 12.0)).clicked() {
            app.shift_form = chosen.clone();
        }
        if ui.add_enabled(chosen.is_some(), colored("🗑 Delete", RED, 12.0)).clicked()
            && let Some(s) = &chosen
        {
            let used = data.employees.iter().filter(|e| e.shift_id == s.id).count();
            let note = match used {
                0 => String::new(),
                1 => "\n\n1 employee will be left without a shift.".into(),
                n => format!("\n\n{n} employees will be left without a shift."),
            };
            app.ask(
                format!("Delete \"{}\"?{note}\n\nIts pick-up shifts will also be removed.", s.name),
                "Delete",
                Action::Commit(Change::DeleteShift(s.id.clone())),
            );
        }
    });
    for s in &data.shifts {
        let on = app.selected_shift.as_deref() == Some(&s.id);
        let res = ui.selectable_label(on, format!("        {}   {}–{}", s.name, s.start, s.end));
        let dot = egui::Rect::from_center_size(res.rect.left_center() + vec2(17.0, 0.0), vec2(16.0, 16.0));
        ui.painter().rect_filled(dot, 3.0, hex(&s.color));
        if res.clicked() {
            app.selected_shift = Some(s.id.clone());
        }
        if res.double_clicked() {
            app.shift_form = Some(s.clone());
        }
    }
}

pub fn shift_form(app: &mut App, ctx: &egui::Context) {
    let Some(mut s) = app.shift_form.take() else { return };
    let busy = app.busy();
    let exists = app.data.as_ref().is_some_and(|d| d.shift(&s.id).is_some());
    let ((save, cancel), close) = dialog(ctx, "shift-form", 320.0, |ui| {
        ui.label(bold(if exists { "Edit shift" } else { "Add shift" }, 16.0));
        ui.add_space(8.0);
        ui.add_enabled_ui(!busy, |ui| {
            ui.label("Shift name");
            ui.add(egui::TextEdit::singleline(&mut s.name).desired_width(300.0));
            ui.label("Start time (24-hour)");
            ui.add(egui::TextEdit::singleline(&mut s.start).hint_text("06:00").desired_width(100.0));
            ui.label("End time (24-hour)");
            ui.add(egui::TextEdit::singleline(&mut s.end).hint_text("14:00").desired_width(100.0));
            ui.label("Calendar color");
            color_field(ui, &mut s.color);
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
        let time = |t: &str| if t.trim().is_empty() { Some(String::new()) } else { parse_time(t) };
        match (time(&s.start), time(&s.end)) {
            _ if s.name.trim().is_empty() => app.alert = Some("Enter a shift name.".into()),
            (Some(start), Some(end)) => {
                let name = s.name.trim().into();
                app.commit(Change::SaveShift(Shift { name, start, end, ..s.clone() }))
            }
            _ => app.alert = Some("Enter times like 06:00 or 14:30.".into()),
        }
    }
    app.shift_form = Some(s);
}

fn directory(app: &mut App, ui: &mut Ui, data: &Data) {
    let list = &mut app.drafts.directory;
    if list.is_empty() {
        muted(ui, "No entries yet");
    }
    let (mut swap, mut remove) = (None, None);
    let last = list.len().saturating_sub(1);
    for (i, c) in list.iter_mut().enumerate() {
        let (bg, edge) = if c.on_call { ("#fff5f0", "#c03010") } else { ("#f8f9fc", "#dde3ef") };
        let frame = Frame::new().fill(hex(bg)).corner_radius(4).inner_margin(egui::Margin::symmetric(12, 5));
        let res = frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.add_enabled(i > 0, egui::Button::new("⬆")).on_hover_text("Move up").clicked() {
                    swap = Some((i, i - 1));
                }
                if ui.add_enabled(i < last, egui::Button::new("⬇")).on_hover_text("Move down").clicked() {
                    swap = Some((i, i + 1));
                }
                ui.checkbox(&mut c.on_call, "On call");
                ui.add(egui::TextEdit::singleline(&mut c.name).hint_text("Name").desired_width(240.0));
                ui.add(egui::TextEdit::singleline(&mut c.phone).hint_text("Phone").desired_width(150.0));
                let trash = egui::Button::new(egui::RichText::new("🗑").color(RED));
                if ui.add(trash).on_hover_text("Remove entry").clicked() {
                    remove = Some((c.id.clone(), c.name.trim().is_empty()));
                }
            });
        });
        let r = res.response.rect;
        ui.painter().rect_filled(r.with_max_x(r.left() + 4.0), 0.0, hex(edge));
    }
    if let Some((a, b)) = swap {
        list.swap(a, b);
    }
    match remove {
        Some((id, true)) => list.retain(|c| c.id != id),
        Some((id, false)) => {
            app.ask("Remove this entry from the directory?", "Remove", Action::RemoveContact(id))
        }
        None => {}
    }

    if let Some(mut raw) = app.paste.take() {
        ui.add_space(6.0);
        muted(ui, "Paste two columns from a spreadsheet: name, then phone. Names alone also work.");
        ui.add(
            egui::TextEdit::multiline(&mut raw)
                .hint_text("John Smith\t555-1234")
                .desired_rows(6)
                .desired_width(500.0),
        );
        let (add, cancel) = ui
            .horizontal(|ui| {
                (small_button(ui, "➕ Add to directory", GREEN).clicked(), small_button(ui, "Cancel", GRAY).clicked())
            })
            .inner;
        let found = if add { parse_contacts(&raw) } else { vec![] };
        if !found.is_empty() {
            let n = found.len();
            app.drafts.directory.extend(found);
            app.toast(format!("Added {n}. Save the directory to keep them."));
        } else if !cancel {
            if add {
                app.toast("No names found in that text.");
            }
            app.paste = Some(raw);
        }
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if small_button(ui, "➕ Add entry", GREEN).clicked() {
            app.drafts.directory.push(Contact { id: new_id(), ..Default::default() });
        }
        if small_button(ui, "📋 Paste import", PURPLE).clicked() {
            app.paste = Some(String::new());
        }
        if small_button(ui, "💾 Save directory", BLUE).clicked() {
            let clean = app.drafts.directory.iter().map(|c| Contact {
                name: c.name.trim().into(),
                phone: c.phone.trim().into(),
                ..c.clone()
            });
            let clean = clean.filter(|c| !c.name.is_empty()).collect();
            app.commit(Change::SaveDirectory(clean));
        }
        if app.drafts.directory != data.directory {
            ui.colored_label(AMBER, "Unsaved changes");
        }
        ui.allocate_exact_size(vec2(0.0, 0.0), Sense::hover());
    });
}
