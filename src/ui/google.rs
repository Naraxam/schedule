//! Connecting to the Apps Script bridge.

use eframe::egui::{self, Color32, Frame, Ui};

use super::{header, open_book, style::*};
use crate::app::{Action, App, Book};
use crate::sheets::book_url;

/// Built in, so the app and the script it hands out always match.
const SCRIPT: &str = include_str!("../../bridge/Code.js");

fn card(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    Frame::new().fill(Color32::WHITE).corner_radius(6).inner_margin(16).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(bold(title, 14.0));
        ui.separator();
        add(ui);
    });
    ui.add_space(10.0);
}

pub fn show(app: &mut App, ui: &mut Ui) {
    header(ui, "Google Sheets", |_| {});
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        Frame::new().inner_margin(16).show(ui, |ui| {
            if app.demo {
                card(ui, "Demo mode", |ui| {
                    ui.label("This is made-up data held in memory. Start the app without --demo to connect your own Google Sheets.");
                });
            } else if let Some(c) = app.bridge.as_ref().and_then(|b| b.connection()) {
                connected(app, ui, &c.email);
            } else {
                setup(app, ui);
            }
        });
    });
}

fn setup(app: &mut App, ui: &mut Ui) {
    card(ui, "1. Create the bridge script", |ui| {
        ui.label("A small Apps Script in your Google account gives this app access to your two spreadsheets, and nothing else.");
        ui.horizontal_wrapped(|ui| {
            ui.label("Open");
            ui.hyperlink_to("a new Apps Script project", "https://script.google.com/home/projects/create");
            ui.label("and replace everything in Code.gs with the script.");
            if small_button(ui, "Copy script", BLUE).clicked() {
                ui.ctx().copy_text(SCRIPT.into());
                app.toast("Script copied.");
            }
        });
        ui.label("Beside Services, choose +, then Google Sheets API, then Add.");
        ui.label("To use spreadsheets you already have, paste their links between the quotes at the top. Otherwise new ones are made.");
        ui.label("Save, choose \"setup\" in the toolbar, and select Run. Allow access, then copy the bridge key from the log.");
    });
    card(ui, "2. Deploy it", |ui| {
        ui.label("Deploy > New deployment > Web app. Set \"Execute as\" to \"Me\" and \"Who has access\" to \"Anyone\", then copy the web app URL.");
        muted(ui, "\"Anyone\" lets this app reach the script. Without the key, the script refuses every request.");
    });
    card(ui, "3. Connect", |ui| {
        ui.add_enabled_ui(!app.connecting, |ui| {
            egui::Grid::new("bridge").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                ui.label("Web app URL");
                ui.add(
                    egui::TextEdit::singleline(&mut app.url_input)
                        .hint_text("https://script.google.com/macros/s/…/exec")
                        .desired_width(520.0),
                );
                ui.end_row();
                ui.label("Bridge key");
                ui.add(egui::TextEdit::singleline(&mut app.key_input).password(true).desired_width(520.0));
                ui.end_row();
            });
        });
        ui.add_space(4.0);
        if app.connecting {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Connecting…");
            });
        } else {
            let ready = !app.url_input.trim().is_empty() && !app.key_input.trim().is_empty();
            if ui.add_enabled(ready, colored("Connect", GREEN, 13.0)).clicked() {
                app.connect();
            }
        }
    });
}

fn connected(app: &mut App, ui: &mut Ui, email: &str) {
    card(ui, "Bridge script", |ui| {
        ui.horizontal(|ui| {
            ui.label(if email.is_empty() { "Connected".into() } else { format!("Connected, running as {email}") });
            if small_button(ui, "Disconnect", GRAY).clicked() {
                app.ask(
                    "Disconnect this PC from the bridge script? Your spreadsheets aren't changed. You'll need the URL and key to connect again.",
                    "Disconnect",
                    Action::Disconnect,
                );
            }
        });
        muted(ui, "To use different spreadsheets, change the links in the script and run setup again. Then disconnect and connect again here.");
    });
    card(ui, "Data sheet", |ui| {
        ui.label("Holds employees, shifts, PTO and settings.");
        book(app, ui, Book::Data);
    });
    card(ui, "Published schedule", |ui| {
        ui.label("The view-only schedule for employees: this month and the next two.");
        book(app, ui, Book::Publish);
    });
}

fn book(app: &mut App, ui: &mut Ui, which: Book) {
    let link = match which {
        Book::Data => app.settings.data_sheet.clone(),
        Book::Publish => app.settings.publish_sheet.clone(),
    };
    ui.add_space(4.0);
    let Some(link) = link else {
        muted(ui, "Not in use. Disconnect and connect again to choose it.");
        return;
    };
    ui.horizontal(|ui| {
        ui.label(bold(&link.title, 14.0));
        if small_button(ui, "Open", BLUE).clicked() {
            open_book(app, which);
        }
        if which == Book::Publish && small_button(ui, "Copy link", BLUE).clicked() {
            ui.ctx().copy_text(book_url(&link.id));
            app.toast("Link copied.");
        }
    });
    if which == Book::Publish {
        muted(ui, "To let employees see it, open it and use Share > Anyone with the link > Viewer.");
        let mut auto = app.settings.auto_publish;
        if ui.checkbox(&mut auto, "Publish automatically after each change").changed() {
            app.set_auto_publish(auto);
        }
    }
}
