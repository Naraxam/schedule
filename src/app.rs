//! App state and background work. Every Google call runs on its own thread and
//! reports back through a channel, so the window never freezes.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::bridge::{Bridge, Hello, parse_url};
use crate::model::*;
use crate::settings::{Link, Settings};
use crate::sheets::{Error, Result, Sheets};
use crate::{demo, publish, store, ui, update};

/// Wait this long after the last edit before publishing automatically.
const AUTO_PUBLISH_DELAY: Duration = Duration::from_secs(10);

/// How often to look for a new version while the app stays open.
const UPDATE_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Employees,
    Pto,
    CallIns,
    Config,
    Calendar,
    Google,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Book {
    Data,
    Publish,
}

pub enum Event {
    Loaded(Result<Data>),
    Saved(Change, Result<()>),
    Published(u64, Result<()>),
    Connected(Box<Result<Connected>>),
    Update(update::Outcome),
}

pub struct Connected {
    hello: Hello,
    data: Data,
    /// Month tabs already in the published spreadsheet that this app didn't make.
    foreign: Vec<String>,
}

/// Something to do once the user says yes.
#[derive(Clone)]
pub enum Action {
    Commit(Change),
    RemoveContact(String),
    Disconnect,
    UsePublishBook(Link),
    Restart,
}

pub struct Confirm {
    pub text: String,
    pub yes: &'static str,
    pub action: Action,
}

pub enum Popup {
    Status { employee: String, date: String },
    Absence { employee: String, date: String },
    Pickup { shift: String, date: jiff::civil::Date, chosen: Option<String> },
}

/// Edits on the Config page that haven't been saved.
#[derive(Default, Clone, PartialEq)]
pub struct Drafts {
    pub config: Config,
    pub statuses: Vec<Status>,
    pub directory: Vec<Contact>,
}

impl Drafts {
    fn from(d: &Data) -> Self {
        Self {
            config: d.config.clone(),
            statuses: d.statuses.clone(),
            directory: d.directory.clone(),
        }
    }
}

pub struct App {
    api: Arc<dyn Sheets>,
    /// `None` in demo mode.
    pub bridge: Option<Arc<Bridge>>,
    pub demo: bool,
    pub settings: Settings,
    pub data: Option<Arc<Data>>,

    ctx: egui::Context,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    pub loading: bool,
    pub saving: bool,
    pub publishing: bool,
    pub connecting: bool,
    /// Goes up with every saved change, to spot edits made during a publish.
    edits: u64,
    publish_due: Option<Instant>,
    pub publish_error: Option<String>,

    pub page: Page,
    pub toast: Option<(String, Instant)>,
    pub alert: Option<String>,
    pub confirm: Option<Confirm>,
    pub popup: Option<(Popup, egui::Pos2, u64)>,
    pub employee_edit: Option<Employee>,
    pub focus_editor: bool,
    pub selected_pto: Option<String>,
    pub selected_shift: Option<String>,
    pub pto_form: Option<Pto>,
    pub shift_form: Option<Shift>,
    pub drafts: Drafts,
    pub paste: Option<String>,
    pub month: (i16, i8),
    /// Bring the current week into view on the next calendar frame.
    pub scroll_to_today: bool,
    pub url_input: String,
    pub key_input: String,

    /// When to look for a new version. `None` while looking, and when there's no need.
    update_due: Option<Instant>,
    /// The result of the last look, if any.
    pub update: Option<update::Outcome>,
}

impl App {
    pub fn new(ctx: &egui::Context, demo: bool) -> Self {
        ui::style::install(ctx);
        let (api, bridge, settings): (Arc<dyn Sheets>, _, _) = if demo {
            let (api, settings) = demo::setup();
            (Arc::new(api), None, settings)
        } else {
            let bridge = Arc::new(Bridge::load());
            (bridge.clone(), Some(bridge), Settings::load())
        };
        let (tx, rx) = channel();
        let now = today();
        let mut app = Self {
            api,
            bridge,
            demo,
            settings,
            data: None,
            ctx: ctx.clone(),
            tx,
            rx,
            loading: false,
            saving: false,
            publishing: false,
            connecting: false,
            edits: 0,
            publish_due: None,
            publish_error: None,
            page: Page::Google,
            toast: None,
            alert: None,
            confirm: None,
            popup: None,
            employee_edit: None,
            focus_editor: false,
            selected_pto: None,
            selected_shift: None,
            pto_form: None,
            shift_form: None,
            drafts: Drafts::default(),
            paste: None,
            month: (now.year(), now.month()),
            scroll_to_today: true,
            url_input: String::new(),
            key_input: String::new(),
            // Development builds would replace themselves with the release.
            update_due: (!demo && !cfg!(debug_assertions)).then(Instant::now),
            update: None,
        };
        if app.connected() && app.settings.data_sheet.is_some() {
            app.page = Page::Calendar;
            app.refresh();
            // The published tabs cover this month and the next two, so a new
            // month means they are out of date even if nothing was edited.
            let month = now.to_string()[..7].to_string();
            let stale = app.settings.last_published.as_ref().is_some_and(|d| !d.starts_with(&month));
            if stale {
                app.settings.unpublished = true;
            }
            if app.settings.unpublished {
                app.schedule_publish();
            }
        }
        app
    }

    pub fn connected(&self) -> bool {
        self.bridge.as_ref().is_none_or(|b| b.connection().is_some())
    }

    pub fn busy(&self) -> bool {
        self.loading || self.saving
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now() + Duration::from_secs(4)));
    }

    fn spawn(&self, job: impl FnOnce(&dyn Sheets) -> Event + Send + 'static) {
        let (api, tx, ctx) = (self.api.clone(), self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(job(&*api));
            ctx.request_repaint();
        });
    }

    fn save_settings(&mut self) {
        if !self.demo
            && let Err(e) = self.settings.save()
        {
            self.alert = Some(e);
        }
    }

    // ── Things the user can start ──────────────────────────────────

    pub fn refresh(&mut self) {
        if self.busy() || !self.connected() {
            return;
        }
        if let Some(link) = self.settings.data_sheet.clone() {
            self.loading = true;
            self.spawn(move |api| Event::Loaded(store::load(api, &link.id)));
        }
    }

    pub fn commit(&mut self, change: Change) {
        if self.busy() {
            return;
        }
        if let Some(link) = self.settings.data_sheet.clone() {
            self.saving = true;
            self.spawn(move |api| {
                let result = store::commit(api, &link.id, &change);
                Event::Saved(change, result)
            });
        }
    }

    pub fn ask(&mut self, text: impl Into<String>, yes: &'static str, action: Action) {
        self.confirm = Some(Confirm { text: text.into(), yes, action });
    }

    pub fn publish(&mut self) {
        let (Some(data), Some(out)) = (&self.settings.data_sheet, &self.settings.publish_sheet) else {
            self.page = Page::Google;
            self.toast("Connect to a published schedule first.");
            return;
        };
        if self.publishing || !self.connected() {
            return;
        }
        let (data, out, edits) = (data.id.clone(), out.id.clone(), self.edits);
        let email = self.bridge.as_ref().and_then(|b| b.connection()).map(|c| c.email);
        self.publishing = true;
        self.publish_due = None;
        self.publish_error = None;
        self.spawn(move |api| {
            let result = publish::publish(api, &data, &out, today(), email.as_deref());
            Event::Published(edits, result)
        });
    }

    #[cfg(test)]
    pub fn publish_now_if_scheduled(&mut self) {
        self.publish_due = self.publish_due.map(|_| Instant::now());
    }

    #[cfg(test)]
    pub fn published_tabs(&self) -> Vec<String> {
        let book = &self.settings.publish_sheet.as_ref().unwrap().id;
        self.api.info(book).unwrap().sheets.into_iter().map(|s| s.title).collect()
    }

    pub fn schedule_publish(&mut self) {
        if self.settings.auto_publish && self.settings.publish_sheet.is_some() {
            self.publish_due = Some(Instant::now() + AUTO_PUBLISH_DELAY);
        }
    }

    pub fn set_auto_publish(&mut self, on: bool) {
        self.settings.auto_publish = on;
        self.publish_due = None;
        if on && self.settings.unpublished {
            self.schedule_publish();
        }
        self.save_settings();
    }

    /// Checks the typed URL and key, loads the data, and only then saves them.
    pub fn connect(&mut self) {
        let Some(bridge) = self.bridge.clone() else { return };
        if self.connecting || self.busy() {
            return;
        }
        let url = match parse_url(&self.url_input) {
            Ok(url) => url,
            Err(e) => {
                self.alert = Some(e);
                return;
            }
        };
        let key = self.key_input.trim().to_string();
        self.connecting = true;
        self.spawn(move |_| Event::Connected(Box::new(try_connect(&bridge, &url, &key))));
    }

    pub fn run(&mut self, action: Action) {
        match action {
            Action::Commit(c) => self.commit(c),
            Action::RemoveContact(id) => self.drafts.directory.retain(|c| c.id != id),
            Action::Disconnect => {
                if let Some(Err(e)) = self.bridge.as_ref().map(|b| b.forget()) {
                    self.alert = Some(e);
                }
                self.settings = Settings { auto_publish: self.settings.auto_publish, ..Default::default() };
                self.save_settings();
                self.data = None;
                self.publish_due = None;
                self.publish_error = None;
                self.page = Page::Google;
            }
            Action::UsePublishBook(link) => self.use_publish_book(link),
            Action::Restart => match update::relaunch() {
                Ok(()) => self.ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Err(e) => self.alert = Some(format!("Couldn't restart. Close the app and open it again. ({e})")),
            },
        }
    }

    fn use_publish_book(&mut self, link: Link) {
        self.settings.publish_sheet = Some(link);
        self.settings.last_published = None;
        self.settings.unpublished = true;
        self.schedule_publish();
        self.save_settings();
    }

    /// Starts the version that was just installed.
    pub fn restart(&mut self) {
        if self.has_unsaved_edits() {
            self.ask("You have edits that aren't saved. Restart and lose them?", "Restart", Action::Restart);
        } else {
            self.run(Action::Restart);
        }
    }

    fn has_unsaved_edits(&self) -> bool {
        self.employee_edit.is_some()
            || self.pto_form.is_some()
            || self.shift_form.is_some()
            || self.paste.is_some()
            || self.data.as_deref().is_some_and(|d| Drafts::from(d) != self.drafts)
    }

    // ── Results coming back ────────────────────────────────────────

    fn fail(&mut self, e: Error) {
        if matches!(e, Error::Connect(_)) {
            self.page = Page::Google;
        }
        self.alert = Some(e.to_string());
    }

    fn set_data(&mut self, data: Data) {
        // Keep Config page edits that were never saved.
        let old = self.data.as_deref().map(Drafts::from);
        let fresh = Drafts::from(&data);
        match old {
            Some(old) => {
                if self.drafts.config == old.config {
                    self.drafts.config = fresh.config;
                }
                if self.drafts.statuses == old.statuses {
                    self.drafts.statuses = fresh.statuses;
                }
                if self.drafts.directory == old.directory {
                    self.drafts.directory = fresh.directory;
                }
            }
            None => self.drafts = fresh,
        }
        self.data = Some(Arc::new(data));
    }

    fn saved(&mut self, change: Change) {
        let Some(data) = &mut self.data else { return };
        change.apply(Arc::make_mut(data));
        match &change {
            Change::SaveEmployee(e) => {
                if self.employee_edit.as_ref().is_some_and(|x| x.id == e.id) {
                    self.employee_edit = None;
                }
            }
            Change::DeleteEmployee(id) => {
                if self.employee_edit.as_ref().is_some_and(|x| x.id == *id) {
                    self.employee_edit = None;
                }
            }
            Change::SaveShift(_) => self.shift_form = None,
            Change::DeleteShift(id) => {
                self.selected_shift = None;
                if let Some(e) = self.employee_edit.as_mut().filter(|e| e.shift_id == *id) {
                    e.shift_id.clear();
                }
            }
            Change::SavePto(_) => self.pto_form = None,
            Change::DeletePto(_) => self.selected_pto = None,
            Change::SaveStatus(s) => {
                if let Some(d) = self.drafts.statuses.iter_mut().find(|d| d.id == s.id) {
                    *d = s.clone();
                }
            }
            Change::SaveConfig(c) => self.drafts.config = c.clone(),
            Change::SaveDirectory(l) => self.drafts.directory = l.clone(),
            _ => {}
        }
        self.toast(change.done_message());
        self.edits += 1;
        self.settings.unpublished = true;
        self.schedule_publish();
        self.save_settings();
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::Loaded(result) => {
                self.loading = false;
                match result {
                    Ok(d) => self.set_data(d),
                    Err(e) => self.fail(e),
                }
            }
            Event::Saved(change, result) => {
                self.saving = false;
                match result {
                    Ok(()) => self.saved(change),
                    Err(e) => self.fail(Error::prefix(e, "Not saved. ")),
                }
            }
            Event::Published(edits, result) => {
                self.publishing = false;
                match result {
                    Ok(()) => {
                        self.settings.last_published = Some(today().to_string());
                        self.settings.unpublished = self.edits != edits;
                        self.save_settings();
                        self.toast("Schedule published.");
                    }
                    Err(e) => {
                        self.publish_error = Some(e.to_string());
                        self.fail(Error::prefix(e, "Schedule not published. "));
                    }
                }
            }
            Event::Connected(result) => {
                self.connecting = false;
                match *result {
                    Ok(c) => self.finish_connecting(c),
                    Err(e) => self.fail(e),
                }
            }
            Event::Update(outcome) => {
                // Once one is installed there's nothing more to do until a restart.
                if !matches!(outcome, update::Outcome::Installed(_)) {
                    self.update_due = Some(Instant::now() + UPDATE_EVERY);
                }
                self.update = Some(outcome);
            }
        }
    }

    fn finish_connecting(&mut self, c: Connected) {
        let Some(bridge) = self.bridge.clone() else { return };
        if let Err(e) = bridge.remember(c.hello.connection) {
            self.alert = Some(e);
        }
        self.url_input.clear();
        self.key_input.clear();
        self.settings.data_sheet = Some(c.hello.data);
        self.data = None;
        self.set_data(c.data);
        self.toast("Connected.");
        let publish = c.hello.publish;
        let known = self.settings.publish_sheet.as_ref().is_some_and(|l| l.id == publish.id);
        if known {
            self.save_settings();
        } else if c.foreign.is_empty() {
            self.use_publish_book(publish);
        } else {
            self.settings.publish_sheet = None;
            self.save_settings();
            self.ask(
                format!(
                    "\"{}\" already has month tabs that this app didn't create: {}.\n\nPublishing will overwrite or delete them. Use this spreadsheet anyway?",
                    publish.title,
                    c.foreign.join(", ")
                ),
                "Use it anyway",
                Action::UsePublishBook(publish),
            );
        }
    }

    /// Handles finished work and timers. Runs even while the window is
    /// minimised, so auto-publish still fires.
    pub fn tick(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.rx.try_recv() {
            self.handle(event);
        }
        if let Some(due) = self.publish_due {
            match due.checked_duration_since(Instant::now()) {
                Some(wait) if !wait.is_zero() => ctx.request_repaint_after(wait),
                // Mid-publish or mid-save: the event that ends it wakes us.
                _ if self.publishing || self.busy() => {}
                _ => self.publish(),
            }
        }
        if let Some(due) = self.update_due {
            match due.checked_duration_since(Instant::now()) {
                Some(wait) if !wait.is_zero() => ctx.request_repaint_after(wait),
                _ => {
                    self.update_due = None;
                    self.spawn(|_| Event::Update(update::run()));
                }
            }
        }
        if let Some((_, until)) = &self.toast {
            match until.checked_duration_since(Instant::now()) {
                Some(left) if !left.is_zero() => ctx.request_repaint_after(left),
                _ => self.toast = None,
            }
        }
    }
}

fn try_connect(bridge: &Bridge, url: &str, key: &str) -> Result<Connected> {
    let hello = bridge.hello(url, key)?;
    let api = bridge.using(hello.connection.clone());
    let data = store::load(&api, &hello.data.id)?;
    let foreign = publish::foreign_months(&api.info(&hello.publish.id)?);
    Ok(Connected { hello, data, foreign })
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        ui::show(self, ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_data_is_valid() {
        let (api, s) = demo::setup();
        let (data, out) = (s.data_sheet.unwrap().id, s.publish_sheet.unwrap().id);
        assert_eq!(store::load(&api, &data).unwrap().employees.len(), 16);
        publish::publish(&api, &data, &out, today(), None).unwrap();
    }
}
