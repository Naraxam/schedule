//! Window layout: sidebar, status bar, the current page, popups and dialogs.

mod calendar;
mod config;
mod employees;
mod google;
mod lists;
pub mod style;
#[cfg(test)]
mod tests;

use eframe::egui::{self, Align, Align2, Color32, Frame, Layout, Margin, RichText, Sense, Ui, vec2};

use crate::app::{App, Book, Page};
use crate::model::*;
use crate::update::{self, Outcome};
use style::*;

pub fn show(app: &mut App, ui: &mut Ui) {
    if ui.input(|i| i.key_pressed(egui::Key::F5)) {
        app.refresh();
    }
    sidebar(app, ui);
    status_bar(app, ui);
    egui::CentralPanel::default().frame(Frame::new().fill(PAGE_BG)).show(ui, |ui| {
        let page = app.page;
        if page == Page::Google {
            return google::show(app, ui);
        }
        let Some(data) = app.data.clone() else {
            return no_data(app, ui);
        };
        ui.add_enabled_ui(!app.busy(), |ui| match page {
            Page::Employees => employees::show(app, ui, &data),
            Page::Pto => lists::pto(app, ui, &data),
            Page::CallIns => lists::call_ins(app, ui, &data),
            Page::Config => config::show(app, ui, &data),
            Page::Calendar => calendar::show(app, ui, &data),
            Page::Google => {}
        });
    });
    if let Some(data) = app.data.clone() {
        calendar::popup(app, ui.ctx(), &data);
        lists::pto_form(app, ui.ctx(), &data);
        config::shift_form(app, ui.ctx());
    }
    confirm(app, ui.ctx());
    alert(app, ui.ctx());
    toast(app, ui.ctx());
}

fn no_data(app: &mut App, ui: &mut Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.35);
        if app.loading {
            ui.spinner();
            ui.add_space(8.0);
            ui.label("Loading schedule…");
        } else {
            let linked = app.connected() && app.settings.data_sheet.is_some();
            ui.label(if linked {
                "The schedule couldn't be loaded."
            } else {
                "Connect to Google Sheets to get started."
            });
            ui.add_space(8.0);
            if linked && button(ui, "Try again", BLUE).clicked() {
                app.refresh();
            }
            if !linked && button(ui, "Set up", BLUE).clicked() {
                app.page = Page::Google;
            }
        }
    });
}

fn sidebar(app: &mut App, ui: &mut Ui) {
    egui::Panel::left("sidebar")
        .exact_size(130.0)
        .resizable(false)
        .show_separator_line(false)
        .frame(Frame::new().fill(SIDEBAR))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (page, icon, name) in [
                (Page::Employees, "👤", "Employees"),
                (Page::Pto, "📅", "PTO"),
                (Page::CallIns, "📵", "Call-ins"),
                (Page::Config, "⚙", "Config"),
                (Page::Calendar, "📆", "Calendar"),
                (Page::Google, "🔗", "Google Sheets"),
            ] {
                let size = vec2(ui.available_width(), 68.0);
                let (rect, res) = ui.allocate_exact_size(size, Sense::click());
                res.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, name)
                });
                let active = app.page == page;
                let (bg, fg) = if active {
                    (hex("#3c4460"), Color32::WHITE)
                } else if res.hovered() || res.has_focus() {
                    (hex("#2e3550"), hex("#c0cfe8"))
                } else {
                    (SIDEBAR, hex("#a3b1cc"))
                };
                let p = ui.painter();
                p.rect_filled(rect, 0.0, bg);
                p.text(rect.center() - vec2(0.0, 10.0), Align2::CENTER_CENTER, icon, font(22.0), fg);
                p.text(rect.center() + vec2(0.0, 16.0), Align2::CENTER_CENTER, name, font(12.0), fg);
                if res.clicked() {
                    app.page = page;
                    app.popup = None;
                }
            }
            ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                ui.add_space(10.0);
                version(app, ui);
            });
        });
}

/// The version, and a button when there's a new one. Laid out from the bottom up.
fn version(app: &mut App, ui: &mut Ui) {
    let text = RichText::new(format!("Version {}", update::VERSION)).size(11.0).color(hex("#a3b1cc"));
    let label = ui.label(text);
    match &app.update {
        None => {}
        Some(Outcome::Current) => {
            label.on_hover_text("This is the latest version.");
        }
        Some(Outcome::Unknown(e)) => {
            label.on_hover_text(format!("Couldn't check for a new version: {e}"));
        }
        Some(Outcome::Installed(new)) => {
            let hint = format!("Version {new} is installed. It starts the next time you open the app.");
            let idle = !app.busy() && !app.publishing && !app.connecting;
            ui.add_space(6.0);
            if ui
                .add_enabled(idle, colored("Restart to update", GREEN, 12.0))
                .on_hover_text(hint)
                .clicked()
            {
                app.restart();
            }
        }
        Some(Outcome::Failed(new, e)) => {
            let hint = format!("Version {new} couldn't be installed, so download it yourself. {e}");
            ui.add_space(6.0);
            if small_button(ui, "Get the update", AMBER).on_hover_text(hint).clicked()
                && let Err(e) = open::that_detached(update::RELEASES_PAGE)
            {
                app.alert = Some(format!("Couldn't open your browser: {e}"));
            }
        }
    }
}

fn status_bar(app: &mut App, ui: &mut Ui) {
    let frame = Frame::new().fill(Color32::WHITE).inner_margin(Margin::symmetric(12, 6));
    egui::Panel::bottom("status").frame(frame).show(ui, |ui| {
        ui.horizontal(|ui| {
            let connected = app.connected() && app.settings.data_sheet.is_some();
            if app.busy() {
                ui.spinner();
                ui.label(if app.saving { "Saving…" } else { "Loading…" });
            } else if connected {
                let text = if app.demo {
                    "Demo: nothing is saved".to_string()
                } else {
                    let title = app.settings.data_sheet.as_ref().map_or("", |l| &l.title);
                    format!("Connected to {title}")
                };
                muted(ui, text);
                if small_button(ui, "⟳ Refresh", GRAY).on_hover_text("F5").clicked() {
                    app.refresh();
                }
            } else {
                muted(ui, "Not connected");
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !connected {
                    return;
                }
                let can = !app.publishing && !app.busy();
                let label = if app.publishing { "Publishing…" } else { "📊 Publish schedule" };
                if ui.add_enabled(can, colored(label, PURPLE, 12.0)).clicked() {
                    app.publish();
                }
                let mut auto = app.settings.auto_publish;
                if ui
                    .checkbox(&mut auto, "Auto")
                    .on_hover_text("Publish by itself about 10 seconds after your last change")
                    .changed()
                {
                    app.set_auto_publish(auto);
                }
                if app.settings.publish_sheet.is_none() {
                    muted(ui, "No published schedule linked");
                } else if let Some(e) = &app.publish_error {
                    ui.colored_label(RED, "Last publish failed").on_hover_text(e);
                } else if app.settings.unpublished {
                    ui.colored_label(AMBER, "Unpublished changes");
                } else if let Some(d) = &app.settings.last_published {
                    muted(ui, format!("Published {d}"));
                }
            });
        });
    });
}

/// White bar with the page title; `extra` adds buttons after it.
fn header(ui: &mut Ui, title: &str, extra: impl FnOnce(&mut Ui)) {
    Frame::new().fill(Color32::WHITE).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height(28.0);
            ui.label(bold(title, 17.0));
            ui.add_space(8.0);
            extra(ui);
        });
    });
}

fn dialog<R>(ctx: &egui::Context, id: &str, width: f32, add: impl FnOnce(&mut Ui) -> R) -> (R, bool) {
    let frame = Frame::popup(&ctx.global_style()).inner_margin(24);
    let res = egui::Modal::new(egui::Id::unique(id)).frame(frame).show(ctx, |ui| {
        ui.set_width(width);
        add(ui)
    });
    let close = res.should_close();
    (res.inner, close)
}

fn confirm(app: &mut App, ctx: &egui::Context) {
    let Some(c) = &app.confirm else { return };
    let (text, yes) = (c.text.clone(), c.yes);
    let (choice, close) = dialog(ctx, "confirm", 400.0, |ui| {
        ui.label(text);
        ui.add_space(16.0);
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            if button(ui, yes, RED).clicked() {
                return Some(true);
            }
            button(ui, "Cancel", GRAY).clicked().then_some(false)
        })
        .inner
    });
    if choice == Some(true) {
        if let Some(c) = app.confirm.take() {
            app.run(c.action);
        }
    } else if choice == Some(false) || close {
        app.confirm = None;
    }
}

fn alert(app: &mut App, ctx: &egui::Context) {
    let Some(text) = app.alert.clone() else { return };
    let (ok, close) = dialog(ctx, "alert", 400.0, |ui| {
        ui.label(text);
        ui.add_space(16.0);
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| button(ui, "OK", BLUE).clicked())
            .inner
    });
    if ok || close {
        app.alert = None;
    }
}

fn toast(app: &App, ctx: &egui::Context) {
    let Some((text, _)) = &app.toast else { return };
    egui::Area::new(egui::Id::unique("toast"))
        .order(egui::Order::Tooltip)
        .anchor(Align2::RIGHT_BOTTOM, vec2(-24.0, -56.0))
        .interactable(false)
        .show(ctx, |ui| {
            Frame::new().fill(HEAD).corner_radius(6).inner_margin(Margin::symmetric(18, 10)).show(
                ui,
                |ui| ui.add(egui::Label::new(RichText::new(text).color(Color32::WHITE)).extend()),
            );
        });
}

/// Text box for YYYY-MM-DD plus a calendar picker.
fn date_field(ui: &mut Ui, id: &str, value: &mut String) {
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(value).hint_text("YYYY-MM-DD").desired_width(110.0));
        let mut date = parse_date(value).unwrap_or_else(today);
        let picker = egui_extras::DatePickerButton::new(&mut date);
        if ui.add(picker.id_salt(id).format("").calendar_week(false).highlight_weekends(false)).changed() {
            *value = date.to_string();
        }
    });
}

/// Colour swatch button editing a `#rrggbb` string.
fn color_field(ui: &mut Ui, value: &mut String) {
    let mut rgb = crate::publish::parse_hex(value).unwrap_or([204, 204, 204]);
    if ui.color_edit_button_srgb(&mut rgb).changed() {
        *value = format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
    }
}

fn open_book(app: &mut App, which: Book) {
    if app.demo {
        app.toast("There's no real spreadsheet in demo mode.");
        return;
    }
    let link = match which {
        Book::Data => &app.settings.data_sheet,
        Book::Publish => &app.settings.publish_sheet,
    };
    if let Some(link) = link
        && let Err(e) = open::that_detached(crate::sheets::book_url(&link.id))
    {
        app.alert = Some(format!("Couldn't open your browser: {e}"));
    }
}
