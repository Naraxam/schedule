//! Month calendar and its popups.

use eframe::egui::{self, Align2, Color32, Rect, Sense, Stroke, Ui, pos2, vec2};
use jiff::civil::Date;

use super::{header, style::*};
use crate::app::{Action, App, Popup};
use crate::model::*;
use crate::schedule::{Entry, Schedule, add_months, month_title, month_weeks};

const LINE_H: f32 = 18.0;
const BAR_H: f32 = 22.0;
const GAP: f32 = 4.0;

pub fn show(app: &mut App, ui: &mut Ui, data: &Data) {
    header(ui, "Calendar", |ui| {
        if button(ui, "◀ Prev", GRAY).clicked() {
            app.month = add_months(app.month.0, app.month.1, -1);
        }
        let title = bold(month_title(app.month.0, app.month.1), 17.0);
        ui.add_sized([180.0, 28.0], egui::Label::new(title).selectable(false));
        if button(ui, "Next ▶", GRAY).clicked() {
            app.month = add_months(app.month.0, app.month.1, 1);
        }
        if button(ui, "Today", GRAY).clicked() {
            app.month = (today().year(), today().month());
            app.scroll_to_today = true;
        }
        muted(ui, "Click a name to set a status. Right-click for call-in or drop.");
    });

    let schedule = Schedule::new(data);
    let weeks = month_weeks(app.month.0, app.month.1);
    egui::Frame::new().inner_margin(12).show(ui, |ui| {
        let bar = ui.spacing().scroll.bar_width + 6.0;
        let width = ui.available_width() - bar;
        let col = width / 7.0;
        let (head, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
        ui.painter().rect_filled(head, 0.0, HEAD);
        for (i, d) in ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"]
            .iter()
            .enumerate()
        {
            let at = pos2(head.left() + col * (i as f32 + 0.5), head.center().y);
            ui.painter().text(at, Align2::CENTER_CENTER, d, bold_font(12.5), Color32::WHITE);
        }
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for week in &weeks {
                let days: Vec<Vec<Vec<Entry>>> = week
                    .iter()
                    .map(|d| match d {
                        Some(d) => data.shifts.iter().map(|s| schedule.entries(s, *d)).collect(),
                        None => vec![],
                    })
                    .collect();
                // A shift shows at least 2 lines, and an open line per unfilled slot.
                let lines = |s: &Shift, n: usize| n.max(data.config.slots(&s.id).max(2) as usize);
                let height = days
                    .iter()
                    .map(|day| {
                        let blocks = data.shifts.iter().zip(day);
                        blocks.map(|(s, e)| (lines(s, e.len()) + 1) as f32 * LINE_H + GAP).sum()
                    })
                    .fold(120.0, f32::max)
                    + BAR_H
                    + GAP;
                let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                if app.scroll_to_today && week.contains(&Some(today())) {
                    app.scroll_to_today = false;
                    ui.scroll_to_rect(rect, Some(egui::Align::TOP));
                }
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                for (i, (date, entries)) in week.iter().zip(&days).enumerate() {
                    let cell = Rect::from_min_size(
                        rect.min + vec2(col * i as f32, 0.0),
                        vec2(col, height),
                    );
                    match date {
                        Some(d) => {
                            day_cell(app, ui, data, &schedule, cell, *d, i, entries, &lines)
                        }
                        None => {
                            ui.painter().rect_filled(cell, 0.0, hex("#e6e8ee"));
                        }
                    }
                    let now = *date == Some(today());
                    let line = if now { Stroke::new(2.0, hex("#1e7be0")) } else { Stroke::new(1.0, LINE) };
                    ui.painter().rect_stroke(cell, 0.0, line, egui::StrokeKind::Inside);
                }
            }
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn day_cell(
    app: &mut App,
    ui: &mut Ui,
    data: &Data,
    schedule: &Schedule,
    cell: Rect,
    date: Date,
    weekday: usize,
    entries: &[Vec<Entry>],
    lines: &dyn Fn(&Shift, usize) -> usize,
) {
    let iso = date.to_string();
    let now = date == today();
    let p = ui.painter().clone();
    let weekend = weekday == 0 || weekday == 6;
    p.rect_filled(cell, 0.0, if weekend { hex("#fafafa") } else { Color32::WHITE });
    let bar = Rect::from_min_size(cell.min, vec2(cell.width(), BAR_H));
    let (bg, fg) = if now { (hex("#1e6fcb"), Color32::WHITE) } else { (hex("#edf0f8"), TEXT) };
    p.rect_filled(bar, 0.0, bg);
    p.text(bar.left_center() + vec2(7.0, 0.0), Align2::LEFT_CENTER, date.day(), bold_font(13.0), fg);
    let off = schedule.pto_count(&iso);
    if off > 0 {
        let at = bar.right_center() - vec2(7.0, 0.0);
        let text = p.layout_no_wrap(format!("PTO: {off}"), bold_font(10.5), hex("#6b5003"));
        let tag = Align2::RIGHT_CENTER.anchor_size(at, text.size() + vec2(10.0, 2.0));
        p.rect_filled(tag, 7.0, hex("#fff3cd"));
        p.galley(tag.min + vec2(5.0, 1.0), text, TEXT);
    }

    let mut y = bar.bottom() + GAP;
    for (shift, list) in data.shifts.iter().zip(entries) {
        let count = lines(shift, list.len());
        let block = Rect::from_min_size(
            pos2(cell.left() + 4.0, y),
            vec2(cell.width() - 8.0, (count + 1) as f32 * LINE_H),
        );
        y = block.bottom() + GAP;
        let color = hex(&shift.color);
        p.rect_filled(block, 3.0, color);
        let line = |n: usize| {
            Rect::from_min_size(
                block.min + vec2(0.0, n as f32 * LINE_H),
                vec2(block.width(), LINE_H),
            )
        };

        let max = data.config.slots(&shift.id) as usize;
        let head = line(0);
        let under = list.len() < max;
        let tally = p.text(
            head.right_center() - vec2(5.0, 0.0),
            Align2::RIGHT_CENTER,
            format!("{}/{max}", list.len()),
            if under { bold_font(11.0) } else { font(11.0) },
            if under && ink(color) == TEXT { hex("#9c2416") } else { ink(color) },
        );
        let room = head.with_max_x(tally.left() - 4.0);
        p.with_clip_rect(room.intersect(p.clip_rect())).text(
            head.left_center() + vec2(5.0, 0.0),
            Align2::LEFT_CENTER,
            &shift.name,
            bold_font(11.5),
            ink(color),
        );

        for n in 0..count {
            let r = line(n + 1);
            let id = ui.scope_id().with((&iso, &shift.id, n));
            let res = ui.interact(r, id, Sense::click());
            let click = res.interact_pointer_pos().unwrap_or(r.left_bottom());
            let Some(e) = list.get(n) else {
                res.widget_info(|| {
                    let name = format!("Open slot, {}, {iso}", shift.name);
                    egui::WidgetInfo::labeled(egui::Role::Button, true, name)
                });
                if res.hovered() {
                    p.rect_filled(r, 0.0, Color32::from_black_alpha(25));
                }
                let faint = ink(color).gamma_multiply(0.62);
                p.text(r.left_center() + vec2(5.0, 0.0), Align2::LEFT_CENTER, "＋ open slot", font(10.5), faint);
                if res.clicked() {
                    open(app, ui, click, Popup::Pickup { shift: shift.id.clone(), date, chosen: None });
                }
                continue;
            };

            let fill = match (e.status, e.pickup_id) {
                (Some(s), _) => hex(&s.color),
                (None, Some(_)) => hex(&data.config.pickup_color),
                (None, None) => color,
            };
            p.rect_filled(r, 0.0, fill);
            if res.hovered() {
                p.rect_filled(r, 0.0, Color32::from_black_alpha(28));
            }
            let mut right = r.right() - 4.0;
            let tags = [e.status.map(|s| s.name.as_str()), e.pickup_id.map(|_| "Pick-up")];
            for tag in tags.into_iter().flatten() {
                let g = p.layout_no_wrap(tag.to_string(), bold_font(10.0), Color32::WHITE);
                let at = pos2(right, r.center().y);
                let b = Align2::RIGHT_CENTER.anchor_size(at, g.size() + vec2(6.0, 0.0));
                p.rect_filled(b, 2.0, Color32::from_black_alpha(130));
                p.galley(b.min + vec2(3.0, 0.0), g, Color32::WHITE);
                right = b.left() - 3.0;
            }
            p.with_clip_rect(r.with_max_x(right).intersect(p.clip_rect())).text(
                r.left_center() + vec2(5.0, 0.0),
                Align2::LEFT_CENTER,
                &e.employee.name,
                font(12.0),
                ink(fill),
            );

            res.widget_info(|| {
                let name = format!("{}, {}, {iso}", e.employee.name, shift.name);
                egui::WidgetInfo::labeled(egui::Role::Button, true, name)
            });
            let employee = e.employee.id.clone();
            if res.clicked() {
                open(app, ui, click, Popup::Status { employee, date: iso.clone() });
            } else if res.secondary_clicked() {
                match e.pickup_id {
                    Some(id) => app.ask(
                        format!("Remove the pick-up shift for {} on {iso}?", e.employee.name),
                        "Remove",
                        Action::Commit(Change::DeletePickup(id.to_string())),
                    ),
                    None => open(app, ui, click, Popup::Absence { employee, date: iso.clone() }),
                }
            }
            res.on_hover_text(format!(
                "{}\nClick: set status\nRight-click: {}",
                e.employee.name,
                if e.pickup_id.is_some() { "remove pick-up" } else { "call-in or drop shift" }
            ));
        }
    }
}

fn open(app: &mut App, ui: &Ui, at: egui::Pos2, popup: Popup) {
    app.popup = Some((popup, at, ui.ctx().cumulative_frame_nr()));
}

pub fn popup(app: &mut App, ctx: &egui::Context, data: &Data) {
    let Some((mut popup, at, opened)) = app.popup.take() else { return };
    let schedule = Schedule::new(data);
    let mut change = None;
    let mut done = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let area = egui::Area::new(egui::Id::unique(("calendar-popup", opened)))
        .order(egui::Order::Foreground)
        .fixed_pos(at)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).inner_margin(12).show(ui, |ui| {
                ui.set_width(240.0);
                let wide = |ui: &mut Ui, text: &str, fill| {
                    ui.add(colored(text, fill, 13.0).min_size(vec2(240.0, 28.0))).clicked()
                };
                let who = |ui: &mut Ui, employee: &str, date: &str| {
                    let name = data.employee(employee).map_or("Unknown", |e| &e.name);
                    ui.label(bold(name, 14.0));
                    muted(ui, date);
                };
                match &mut popup {
                    Popup::Status { employee, date } => {
                        who(ui, employee, date);
                        ui.separator();
                        for s in &data.statuses {
                            if wide(ui, &s.name, hex(&s.color)) {
                                change = Some(Change::SetDayStatus(DayStatus {
                                    id: new_id(),
                                    employee_id: employee.clone(),
                                    date: date.clone(),
                                    status_id: s.id.clone(),
                                }));
                            }
                        }
                        let set = data
                            .day_statuses
                            .iter()
                            .any(|d| d.employee_id == *employee && d.date == *date);
                        if set && wide(ui, "Clear status", GRAY) {
                            change = Some(Change::ClearDayStatus {
                                employee_id: employee.clone(),
                                date: date.clone(),
                            });
                        }
                    }
                    Popup::Absence { employee, date } => {
                        who(ui, employee, date);
                        ui.separator();
                        let absence = || Absence {
                            id: new_id(),
                            employee_id: employee.clone(),
                            date: date.clone(),
                        };
                        if wide(ui, "📵 Mark as call-in", RED) {
                            change = Some(Change::SaveCallIn(absence()));
                        }
                        if wide(ui, "🔄 Drop shift", AMBER) {
                            change = Some(Change::SaveDrop(absence()));
                        }
                    }
                    Popup::Pickup { shift, date, chosen } => {
                        let iso = date.to_string();
                        let name = data.shift(shift).map_or("shift", |s| &s.name);
                        ui.label(bold(format!("Add to {name}"), 14.0));
                        muted(ui, &iso);
                        ui.separator();
                        let staff = schedule.available(*date);
                        if staff.is_empty() {
                            muted(ui, "Nobody is available");
                        }
                        egui::ScrollArea::vertical().max_height(200.0).show(ui, |ui| {
                            ui.set_width(240.0);
                            for e in &staff {
                                let on = chosen.as_deref() == Some(&e.id);
                                if ui.selectable_label(on, &e.name).clicked() {
                                    *chosen = Some(e.id.clone());
                                }
                            }
                        });
                        let add = colored("Add to schedule", GREEN, 13.0).min_size(vec2(240.0, 28.0));
                        if ui.add_enabled(chosen.is_some(), add).clicked()
                            && let Some(id) = chosen
                        {
                            change = Some(Change::SavePickup(Pickup {
                                id: new_id(),
                                employee_id: id.clone(),
                                shift_id: shift.clone(),
                                date: iso.clone(),
                            }));
                        }
                        let dropped: Vec<_> = data
                            .drops
                            .iter()
                            .filter(|d| d.date == iso)
                            .filter_map(|d| Some((d, data.employee(&d.employee_id)?)))
                            .filter(|(_, e)| e.shift_id == *shift)
                            .collect();
                        if !dropped.is_empty() {
                            ui.separator();
                            muted(ui, "Dropped this shift");
                            for (d, e) in dropped {
                                if wide(ui, &format!("↩ Restore {}", e.name), GRAY) {
                                    change = Some(Change::DeleteDrop(d.id.clone()));
                                }
                            }
                        }
                    }
                }
                done |= wide(ui, "Cancel", GRAY);
            });
        });
    // The click that opened the popup must not also close it.
    let outside = ctx.cumulative_frame_nr() > opened
        && ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().is_some_and(|p| !area.response.rect.contains(p))
        });
    if let Some(c) = change {
        app.commit(c);
    } else if !done && !outside {
        app.popup = Some((popup, at, opened));
    }
}
