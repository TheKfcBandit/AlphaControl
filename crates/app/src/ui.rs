//! The window.
//!
//! Laid out for a camera that sits on a desk as a webcam: exposure and
//! colour first, then focus and zoom, then the camera's buttons, with the
//! stills settings that matter less for video folded away below. Every
//! setting Imaging Edge's Remote offers for the connected body is here.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use alphacontrol_core::advice::Level;
use alphacontrol_core::ble::{self, Button as BtButton, Jog};
use alphacontrol_core::props::{self, code, Group};
use alphacontrol_core::{DEMO_ID, DEMO_ZOOM_ID};
use eframe::egui::{
    self, Align, Color32, CornerRadius, Layout, Margin, Response, RichText, ScrollArea, Sense,
    Stroke, Ui,
};

use crate::bt::{BtCommand, BtSnapshot, BtState, BtWorker};
use crate::store::Store;
use crate::theme::{self, ACCENT, BLUE, GOOD, RED, WEAK};
use crate::update::{self, Updater};
use crate::worker::{Command, Note, Prop, Snapshot, Worker};

struct Toast {
    text: String,
    error: bool,
    until: Instant,
}

/// Which link carries an action that both can do.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Via {
    Usb,
    Bluetooth,
    Nothing,
}

pub struct App {
    cam: Worker,
    bt: BtWorker,
    store: Store,
    notes: Receiver<Note>,
    toasts: Vec<Toast>,
    settings_open: bool,
    preset_name: String,
    capture_dir: String,
    /// Slider positions while they are being dragged, by property code.
    dragging: HashMap<u16, i64>,
    /// When the last "still held" message for a held button went out.
    hold_sent: Option<Instant>,
    /// Lock reasons already shown in the section being drawn, so the same
    /// sentence is not repeated under every row.
    told: Vec<String>,
    demo: bool,
    updater: Updater,
    /// Apply on demand: how the camera stood when we last talked to it.
    cache: Option<Snapshot>,
    /// Apply on demand: changes waiting for the Apply button, by code.
    pending: Vec<(u16, i64)>,
    /// True while drawing the controls from `cache` instead of a live camera.
    staging: bool,
    /// A connect-apply-disconnect session is running.
    applying: bool,
}

const HOLD_REPEAT: Duration = Duration::from_millis(200);

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, store: Store) -> Self {
        theme::apply(&cc.egui_ctx);
        let demo_id = match std::env::var("ALPHACONTROL_DEMO").as_deref() {
            Ok("zoom") => Some(DEMO_ZOOM_ID.to_string()),
            Ok(v) if !v.is_empty() && v != "0" => Some(DEMO_ID.to_string()),
            _ => None,
        };
        let demo = demo_id.is_some();
        let settings = store.settings().clone();
        let (notes_tx, notes) = mpsc::channel();

        let ctx = cc.egui_ctx.clone();
        let cam = Worker::start(
            settings.auto_connect && !settings.apply_on_demand,
            Duration::from_millis(settings.poll_ms),
            demo_id,
            notes_tx.clone(),
            move || ctx.request_repaint(),
        );
        let ctx = cc.egui_ctx.clone();
        let bt = BtWorker::start(
            settings.bluetooth,
            settings.bluetooth_address,
            demo,
            notes_tx,
            move || ctx.request_repaint(),
        );
        let ctx = cc.egui_ctx.clone();
        let updater = Updater::new(move || ctx.request_repaint());
        if settings.check_updates && !demo {
            updater.check(true);
        }
        Self {
            cache: None,
            pending: Vec::new(),
            staging: false,
            applying: false,
            updater,
            cam,
            bt,
            capture_dir: settings.capture_dir.clone(),
            store,
            notes,
            toasts: Vec::new(),
            settings_open: false,
            preset_name: String::new(),
            dragging: HashMap::new(),
            hold_sent: None,
            told: Vec::new(),
            demo,
        }
    }

    /// Change a setting: now, or with the next Apply when applying on demand.
    fn set_value(&mut self, code: u16, value: i64) {
        if self.staging {
            self.pending.retain(|(c, _)| *c != code);
            let unchanged = self
                .cache
                .as_ref()
                .is_some_and(|c| c.value(code) == Some(value));
            if !unchanged {
                self.pending.push((code, value));
            }
        } else {
            self.cam.send(Command::Set { code, value });
        }
    }

    /// One notch up or down. When applying on demand there is no camera to
    /// notch, so move along the list of values the camera gave us.
    fn nudge(&mut self, view: &props::PropertyView, notches: i8) {
        if !self.staging {
            self.cam.send(Command::Nudge {
                code: view.code,
                notches,
            });
            return;
        }
        let Some(at) = view
            .options
            .iter()
            .position(|o| Some(o.value) == view.value)
        else {
            return;
        };
        let to = (at as i64 + notches as i64).clamp(0, view.options.len() as i64 - 1) as usize;
        self.set_value(view.code, view.options[to].value);
    }

    /// Run a camera action. When applying on demand it gets its own short
    /// connection.
    fn run(&mut self, command: Command) {
        if self.staging {
            self.applying = true;
            self.cam.send(Command::Session(vec![command]));
        } else {
            self.cam.send(command);
        }
    }

    /// The cached camera with the waiting changes laid over it. It has no
    /// USB buttons, so record, photo, focus and zoom fall to Bluetooth.
    fn staged_view(&self) -> Option<Snapshot> {
        let mut view = self.cache.clone()?;
        view.connected = true;
        view.controls.clear();
        view.notices.clear();
        view.zoom_problem =
            Some("Zoom needs a live link. Applying on demand only uses USB for a moment.".into());
        for (code, value) in &self.pending {
            if let Some(prop) = view.properties.iter_mut().find(|p| p.view.code == *code) {
                prop.view.value = Some(*value);
                prop.view.text = match prop.view.options.iter().find(|o| o.value == *value) {
                    Some(option) => option.label.clone(),
                    None => props::lookup(*code)
                        .map(|m| props::format_value(m.kind, *value))
                        .unwrap_or_else(|| value.to_string()),
                };
            }
        }
        Some(view)
    }

    /// The bar that replaces a live USB link when applying on demand.
    fn apply_bar(&mut self, ui: &mut Ui) {
        theme::banner(theme::TIP_BG).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let waiting: Vec<String> = self
                .pending
                .iter()
                .filter_map(|(code, _)| props::lookup(*code).map(|m| m.name.to_string()))
                .collect();
            let text = if self.applying {
                "Talking to the camera\u{2026}".to_string()
            } else if self.cache.is_none() {
                "Apply on demand: USB is only used when you press a button here. Read the \
                 camera's settings once to start."
                    .to_string()
            } else if waiting.is_empty() {
                "Apply on demand: change settings below, then send them in one go.".to_string()
            } else {
                format!("Not sent yet: {}.", waiting.join(", "))
            };
            ui.add(egui::Label::new(text).wrap());
            ui.horizontal(|ui| {
                let idle = !self.applying;
                let apply = egui::Button::new(
                    RichText::new(format!("Apply to camera ({})", self.pending.len())).strong(),
                );
                if ui
                    .add_enabled(idle && !self.pending.is_empty(), apply)
                    .on_hover_text("Connects over USB, sends the changes, and disconnects again.")
                    .clicked()
                {
                    self.applying = true;
                    let commands = self
                        .pending
                        .iter()
                        .map(|&(code, value)| Command::Set { code, value })
                        .collect();
                    self.cam.send(Command::Session(commands));
                }
                if ui
                    .add_enabled(
                        idle && !self.pending.is_empty(),
                        egui::Button::new("Discard"),
                    )
                    .clicked()
                {
                    self.pending.clear();
                }
                if ui
                    .add_enabled(idle, egui::Button::new("Read from camera"))
                    .on_hover_text("Connects for a moment to see how the camera is set now.")
                    .clicked()
                {
                    self.applying = true;
                    self.pending.clear();
                    self.cam.send(Command::Session(Vec::new()));
                }
                if self.applying {
                    ui.spinner();
                }
            });
        });
    }

    fn toast(&mut self, text: impl Into<String>, error: bool) {
        let text = text.into();
        // The same failure repeated (a held button, say) is one message.
        self.toasts.retain(|t| t.text != text);
        self.toasts.push(Toast {
            text,
            error,
            until: Instant::now() + Duration::from_secs(if error { 8 } else { 4 }),
        });
        if self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
    }

    fn save_settings(&mut self, change: impl FnOnce(&mut crate::store::Settings)) {
        if let Err(e) = self.store.update_settings(change) {
            self.toast(e, true);
        }
        let s = self.store.settings().clone();
        self.cam.send(Command::Configure {
            auto_connect: s.auto_connect && !s.apply_on_demand,
            poll: Duration::from_millis(s.poll_ms),
        });
        self.bt.send(BtCommand::Configure {
            enabled: s.bluetooth,
            address: s.bluetooth_address,
        });
    }

    fn take_notes(&mut self, ctx: &egui::Context) {
        while let Ok(note) = self.notes.try_recv() {
            match note {
                Note::Info(text) => self.toast(text, false),
                Note::Error(text) => {
                    self.applying = false;
                    self.toast(text, true)
                }
                Note::SessionDone(last) => {
                    if self.applying && !self.pending.is_empty() {
                        self.toast("Saved to the camera.", false);
                    }
                    self.applying = false;
                    self.pending.clear();
                    self.cache = Some(*last);
                }
                Note::PresetCaptured(preset) => {
                    let name = preset.name.clone();
                    match self.store.save_preset(preset) {
                        Ok(()) => {
                            self.preset_name.clear();
                            self.toast(format!("Preset \"{name}\" saved."), false);
                        }
                        Err(e) => self.toast(e, true),
                    }
                }
                Note::Report(text) => {
                    ctx.copy_text(text);
                    self.toast("Camera report copied to the clipboard.", false);
                }
                Note::BluetoothPaired { address, name } => {
                    self.save_settings(|s| {
                        s.bluetooth = true;
                        s.bluetooth_address = Some(address);
                        s.bluetooth_name = name.clone();
                    });
                    self.toast(format!("Bluetooth connected to {name}."), false);
                }
            }
        }
    }

    /// True about every 200 ms while a button is held: time to tell the
    /// worker it is still down.
    fn hold_tick(&mut self, ctx: &egui::Context) -> bool {
        ctx.request_repaint_after(HOLD_REPEAT);
        if self.hold_sent.is_none_or(|t| t.elapsed() >= HOLD_REPEAT) {
            self.hold_sent = Some(Instant::now());
            true
        } else {
            false
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.take_notes(&ctx);
        let cam = self.cam.snapshot();
        let bt = self.bt.snapshot();

        egui::Panel::top("header")
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(Margin::symmetric(16, 12)),
            )
            .show_separator_line(false)
            .show(ui, |ui| self.header(ui, &cam, &bt));

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(Margin::symmetric(0, 0)),
            )
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .inner_margin(Margin {
                                left: 16,
                                right: 16,
                                top: 0,
                                bottom: 16,
                            })
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 10.0;
                                self.update_banner(ui);
                                let on_demand = self.store.settings().apply_on_demand;
                                if on_demand && !cam.connected {
                                    self.apply_bar(ui);
                                }
                                if cam.connected {
                                    self.connected(ui, &cam, &bt);
                                } else if let (true, Some(view)) = (on_demand, self.staged_view()) {
                                    self.staging = true;
                                    self.connected(ui, &view, &bt);
                                    self.staging = false;
                                } else if bt.ready() {
                                    self.bluetooth_only(ui, &cam, &bt);
                                } else {
                                    self.disconnected(ui, &cam, &bt);
                                }
                            });
                    });
            });

        if self.updater.state() == update::State::Restart {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.settings_window(&ctx, &cam, &bt);
        self.show_toasts(&ctx);
    }
}

// ---------------------------------------------------------------- pieces

fn section<R>(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui) -> R) -> R {
    theme::card()
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(title.to_uppercase())
                    .small()
                    .color(WEAK)
                    .strong(),
            );
            ui.add_space(2.0);
            body(ui)
        })
        .inner
}

fn weak(text: impl Into<String>) -> RichText {
    RichText::new(text).color(WEAK)
}

/// The small line that says why something is greyed out.
fn lock_note(ui: &mut Ui, text: &str) {
    let response = egui::Frame::new()
        .inner_margin(Margin {
            left: 10,
            right: 0,
            top: 0,
            bottom: 0,
        })
        .show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(text).small().color(WEAK)).wrap());
        })
        .response;
    let bar = egui::Rect::from_min_max(
        response.rect.left_top() + egui::vec2(1.0, 2.0),
        response.rect.left_bottom() + egui::vec2(3.0, -2.0),
    );
    ui.painter()
        .rect_filled(bar, 1.0, ACCENT.gamma_multiply(0.8));
}

/// A little battery, filled to the given percentage.
fn battery_icon(ui: &mut Ui, percent: i64, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(24.0, 12.0), Sense::hover());
    let body = egui::Rect::from_min_max(rect.min, rect.max - egui::vec2(3.0, 0.0));
    let painter = ui.painter();
    painter.rect_stroke(body, 2.5, Stroke::new(1.2, color), egui::StrokeKind::Inside);
    painter.rect_filled(
        egui::Rect::from_min_max(
            egui::pos2(body.right() + 1.0, rect.center().y - 2.5),
            egui::pos2(rect.right(), rect.center().y + 2.5),
        ),
        1.0,
        color,
    );
    let inner = body.shrink(2.5);
    let level = percent.clamp(0, 100) as f32 / 100.0;
    painter.rect_filled(
        egui::Rect::from_min_max(
            inner.min,
            egui::pos2(inner.left() + inner.width() * level, inner.bottom()),
        ),
        1.0,
        color,
    );
}

fn chip(ui: &mut Ui, text: &str, color: Color32, hint: &str) {
    let label = egui::Frame::new()
        .fill(color.gamma_multiply(0.16))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).small().strong().color(color))
        })
        .response;
    if !hint.is_empty() {
        label.on_hover_text(hint);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hold {
    Pressed,
    Held,
    Released,
    Idle,
}

/// A button that acts for as long as it is held down.
fn hold_button(ui: &mut Ui, enabled: bool, button: egui::Button<'_>) -> (Response, Hold) {
    let response = ui.add_enabled(enabled, button.sense(Sense::drag()));
    let id = response.id.with("held");
    let was_down = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let down = enabled && response.is_pointer_button_down_on();
    ui.data_mut(|d| d.insert_temp(id, down));
    let hold = match (was_down, down) {
        (false, true) => Hold::Pressed,
        (true, true) => Hold::Held,
        (true, false) => Hold::Released,
        (false, false) => Hold::Idle,
    };
    (response, hold)
}

fn wide_button(
    text: impl Into<egui::WidgetText>,
    width: f32,
    height: f32,
) -> egui::Button<'static> {
    egui::Button::new(text).min_size(egui::vec2(width, height))
}

impl App {
    fn header(&mut self, ui: &mut Ui, cam: &Snapshot, bt: &BtSnapshot) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let title = if cam.connected {
                cam.model.as_str()
            } else if bt.ready() {
                bt.name.as_str()
            } else {
                "AlphaControl"
            };
            ui.label(RichText::new(title).heading().strong());
            if cam.demo && cam.connected {
                chip(ui, "DEMO", ACCENT, "A simulated camera, not a real one.");
            }
            if cam.connected {
                chip(ui, "USB", GOOD, &cam.link);
            } else {
                chip(ui, "USB", WEAK, "No camera connected over USB.");
            }
            match &bt.state {
                BtState::Off => {}
                BtState::Ready => chip(ui, "BT", BLUE, "Bluetooth remote link is up."),
                BtState::Connecting => chip(ui, "BT\u{2026}", WEAK, "Connecting over Bluetooth."),
                BtState::NoCamera => chip(ui, "BT", WEAK, "No camera paired yet. Open Settings."),
                BtState::Waiting(why) => chip(ui, "BT", WEAK, why),
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Settings").clicked() {
                    self.settings_open = true;
                }
                if let Some(battery) = cam.prop(code::BATTERY_LEVEL) {
                    let low = battery.view.value.is_some_and(|v| (0..=15).contains(&v));
                    let color = if low { RED } else { WEAK };
                    ui.spacing_mut().item_spacing.x = 5.0;
                    battery_icon(ui, battery.view.value.unwrap_or(0), color);
                    ui.label(RichText::new(&battery.view.text).color(color));
                    ui.add_space(4.0);
                }
                let recording = cam.value(code::MOVIE_STATE) == Some(1)
                    || (!cam.connected && bt.status.recording == Some(true));
                if recording {
                    ui.label(RichText::new("\u{25cf} REC").color(RED).strong());
                }
            });
        });
    }

    /// A line above everything else when a newer release exists.
    fn update_banner(&mut self, ui: &mut Ui) {
        let state = self.updater.state();
        let (text, update) = match &state {
            update::State::Available(u) => {
                (format!("AlphaControl {} is available.", u.version), Some(u))
            }
            update::State::Installing(u) => (
                format!("Downloading AlphaControl {}\u{2026}", u.version),
                None,
            ),
            _ => return,
        };
        theme::banner(theme::TIP_BG).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(text);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(update) = update {
                        if ui.button("Update").clicked() {
                            self.updater.install(update.clone());
                        }
                        ui.hyperlink_to("What's new", &update.page);
                    } else {
                        ui.spinner();
                    }
                });
            });
        });
    }

    /// The updates block of the settings window.
    fn update_settings(&mut self, ui: &mut Ui, settings: &crate::store::Settings) {
        ui.label(weak("UPDATES").small().strong());
        ui.label(format!(
            "AlphaControl {} \u{b7} {} \u{b7} {}",
            update::version_text(),
            update::mode().label(),
            update::arch()
        ));
        let mut check = settings.check_updates;
        if ui
            .checkbox(&mut check, "Look for a new version on start")
            .on_hover_text("Asks GitHub for the latest release. Nothing is downloaded until you choose Update.")
            .changed()
        {
            self.save_settings(|s| s.check_updates = check);
        }
        let state = self.updater.state();
        ui.horizontal(|ui| {
            let busy = matches!(
                state,
                update::State::Checking | update::State::Installing(_)
            );
            if ui
                .add_enabled(!busy, egui::Button::new("Check now"))
                .clicked()
            {
                self.updater.check(false);
            }
            match &state {
                update::State::Checking => {
                    ui.label(weak("Checking\u{2026}"));
                }
                update::State::UpToDate => {
                    ui.label(RichText::new("You have the latest release.").color(GOOD));
                }
                update::State::Available(u) => {
                    if ui.button(format!("Update to {}", u.version)).clicked() {
                        self.updater.install(u.clone());
                    }
                }
                update::State::Installing(u) => {
                    ui.label(weak(format!("Downloading {}\u{2026}", u.version)));
                }
                _ => {}
            }
        });
        if let update::State::Failed(why) = &state {
            ui.add(egui::Label::new(RichText::new(why).color(RED)).wrap());
        }
        let how = match update::mode() {
            update::Mode::Installed => {
                "Installed copy: an update downloads the new installer and runs it."
            }
            update::Mode::Portable => {
                "Portable copy: an update replaces the files in this folder and nothing else."
            }
        };
        ui.add(egui::Label::new(weak(how).small()).wrap());
    }

    fn notices(&mut self, ui: &mut Ui, cam: &Snapshot) {
        let dismissed = self.store.settings().dismissed.clone();
        for notice in &cam.notices {
            if dismissed.iter().any(|d| d == notice.id) {
                continue;
            }
            let (fill, color, icon) = match notice.level {
                Level::Warning => (theme::WARN_BG, ACCENT, "!"),
                Level::Tip => (theme::TIP_BG, BLUE, "i"),
            };
            theme::banner(fill).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    ui.label(RichText::new(icon).color(color).strong());
                    let width = ui.available_width() - 28.0;
                    ui.allocate_ui(egui::vec2(width, 0.0), |ui| {
                        ui.add(egui::Label::new(&notice.text).wrap());
                    });
                    if notice.level == Level::Tip
                        && ui
                            .add(egui::Button::new(weak("\u{d7}")).frame(false))
                            .on_hover_text("Do not show this tip again")
                            .clicked()
                    {
                        let id = notice.id.to_string();
                        self.save_settings(|s| s.dismissed.push(id));
                    }
                });
            });
        }
    }

    fn connected(&mut self, ui: &mut Ui, cam: &Snapshot, bt: &BtSnapshot) {
        self.notices(ui, cam);
        self.exposure(ui, cam);
        self.colour(ui, cam);
        self.focus(ui, cam, bt);
        self.zoom(ui, cam, bt);
        self.buttons(ui, cam, bt);
        self.presets(ui, cam);
        self.more_settings(ui, cam);
        self.everything(ui, cam);
    }

    fn bluetooth_only(&mut self, ui: &mut Ui, cam: &Snapshot, bt: &BtSnapshot) {
        theme::banner(theme::TIP_BG).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                egui::Label::new(
                    "Connected over Bluetooth only. That link works like Sony's wireless \
                     remote: zoom, focus, record and the shutter, but no settings. Connect the \
                     USB cable (USB Connection: PC Remote) for everything else.",
                )
                .wrap(),
            );
        });
        if let Some(error) = &cam.error {
            lock_note(ui, error);
        }
        self.zoom(ui, cam, bt);
        self.focus(ui, cam, bt);
        self.buttons(ui, cam, bt);
    }

    fn disconnected(&mut self, ui: &mut Ui, cam: &Snapshot, bt: &BtSnapshot) {
        section(ui, "No camera connected", |ui| {
            ui.label(RichText::new("Connect your camera").heading());
            for (n, step) in [
                "Connect the camera to this computer by USB and switch it on.",
                "On the camera, set MENU \u{203a} Setup \u{203a} USB Connection to PC Remote.",
                "Close Imaging Edge Remote if it is open: only one program can control the \
                 camera at a time.",
            ]
            .iter()
            .enumerate()
            {
                ui.horizontal_top(|ui| {
                    ui.label(RichText::new(format!("{}.", n + 1)).color(ACCENT).strong());
                    ui.add(egui::Label::new(*step).wrap());
                });
            }
            if let Some(error) = &cam.error {
                theme::banner(theme::WARN_BG).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(egui::Label::new(error).wrap());
                });
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("Look again").clicked() {
                    self.cam.send(Command::Connect(None));
                }
                if !self.demo && ui.button("Try the demo camera").clicked() {
                    self.cam.send(Command::Connect(Some(DEMO_ID.into())));
                }
            });
            ui.label(weak(
                "The HDMI picture for your Cam Link is not affected. AlphaControl never \
                 switches on USB live view.",
            ));
        });
        if bt.state != BtState::Off {
            section(ui, "Bluetooth", |ui| self.bluetooth_status(ui, bt));
        }
    }

    // ------------------------------------------------------------ exposure

    fn exposure(&mut self, ui: &mut Ui, cam: &Snapshot) {
        section(ui, "Exposure", |ui| {
            self.told.clear();
            ui.horizontal(|ui| {
                ui.label(weak("Mode"));
                ui.label(RichText::new(&cam.mode).strong())
                    .on_hover_text("The shooting mode is chosen on the camera.");
                if cam.demo {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        egui::ComboBox::from_id_salt("demo-dial")
                            .selected_text("Turn demo dial")
                            .show_ui(ui, |ui| {
                                for (value, name) in [
                                    (0x8053, "Movie (M)"),
                                    (0x8052, "Movie (S)"),
                                    (0x8051, "Movie (A)"),
                                    (0x8050, "Movie (P)"),
                                    (0x0001, "M"),
                                    (0x0003, "A"),
                                    (0x8000, "Intelligent Auto"),
                                ] {
                                    if ui.selectable_label(false, name).clicked() {
                                        alphacontrol_core::sim::turn_demo_dial(value);
                                    }
                                }
                            });
                    });
                }
            });

            let tiles = [
                code::SHUTTER_SPEED,
                code::F_NUMBER,
                code::ISO,
                code::EXPOSURE_COMP,
            ];
            let gap = 8.0;
            let width = (ui.available_width() - gap) / 2.0;
            for row in tiles.chunks(2) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for &code in row {
                        if let Some(prop) = cam.prop(code) {
                            self.exposure_tile(ui, prop, width);
                        }
                    }
                });
            }
            let locked: Vec<(&str, &str)> = tiles
                .iter()
                .filter_map(|&code| cam.prop(code))
                .filter_map(|p| Some((p.view.name.as_str(), p.locked.as_deref()?)))
                .collect();
            if locked.len() == tiles.len() {
                lock_note(
                    ui,
                    &format!(
                        "The camera sets all four itself in {}. Switch it to P, A, S or M \
                         to set them here.",
                        cam.mode
                    ),
                );
            } else {
                for (name, why) in locked {
                    lock_note(ui, &format!("{name}: {why}"));
                }
            }
            self.setting_row(ui, cam, code::METERING);
        });
    }

    fn exposure_tile(&mut self, ui: &mut Ui, prop: &Prop, width: f32) {
        let view = &prop.view;
        let label = match view.code {
            code::SHUTTER_SPEED => "Shutter",
            code::F_NUMBER => "Aperture",
            code::ISO => "ISO",
            _ => "Exposure comp.",
        };
        theme::tile().show(ui, |ui| {
            ui.set_width(width - 20.0);
            ui.vertical(|ui| self.exposure_tile_body(ui, view, label));
        });
    }

    fn exposure_tile_body(
        &mut self,
        ui: &mut Ui,
        view: &alphacontrol_core::PropertyView,
        label: &str,
    ) {
        {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(weak(label).small());
            let enabled = view.enabled;
            let value = egui::Button::new(
                RichText::new(&view.text)
                    .size(24.0)
                    .strong()
                    .color(if enabled { theme::TEXT } else { WEAK }),
            )
            .frame(false);
            let response = ui.add_enabled(enabled && !view.options.is_empty(), value);
            let response = response.on_hover_text("Choose a value");
            egui::Popup::menu(&response).show(|ui| {
                ui.set_min_width(140.0);
                ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    for option in &view.options {
                        let selected = Some(option.value) == view.value;
                        if ui.selectable_label(selected, &option.label).clicked() {
                            self.set_value(view.code, option.value);
                            ui.close();
                        }
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let half = (ui.available_width() - 6.0) / 2.0;
                for (text, notches) in [("\u{2212}", -1i8), ("+", 1)] {
                    let button = wide_button(RichText::new(text).size(18.0), half, 30.0);
                    if ui.add_enabled(enabled, button).clicked() {
                        self.nudge(view, notches);
                    }
                }
            });
        }
    }

    // ------------------------------------------------------- generic rows

    /// One setting as a labelled row: a list, a slider or plain text,
    /// whichever suits what the camera reports. Shows nothing when the
    /// camera does not have the setting.
    fn setting_row(&mut self, ui: &mut Ui, cam: &Snapshot, code: u16) {
        let Some(prop) = cam.prop(code) else {
            return;
        };
        let view = &prop.view;
        ui.horizontal(|ui| {
            let label_width = 138.0;
            ui.allocate_ui_with_layout(
                egui::vec2(label_width, 28.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_min_width(label_width);
                    ui.add(egui::Label::new(weak(&view.name)).truncate());
                },
            );
            let width = ui.available_width();
            if !view.writable {
                ui.label(&view.text);
            } else if !view.options.is_empty() {
                ui.add_enabled_ui(view.enabled, |ui| {
                    egui::ComboBox::from_id_salt(("setting", code))
                        .width(width)
                        .selected_text(&view.text)
                        .show_ui(ui, |ui| {
                            for option in &view.options {
                                let selected = Some(option.value) == view.value;
                                if ui.selectable_label(selected, &option.label).clicked()
                                    && !selected
                                {
                                    self.set_value(code, option.value);
                                }
                            }
                        });
                });
            } else if let (Some(range), Some(current)) = (&view.range, view.value) {
                let kind = props::lookup(code).map(|m| m.kind);
                let mut value = self
                    .dragging
                    .get(&code)
                    .copied()
                    .unwrap_or(current.clamp(range.min, range.max));
                let shown = if !(range.min..=range.max).contains(&current) {
                    // Off the scale, as a locked colour temperature is.
                    view.text.clone()
                } else {
                    kind.map(|k| props::format_value(k, value))
                        .unwrap_or_else(|| value.to_string())
                };
                ui.add_enabled_ui(view.enabled, |ui| {
                    ui.spacing_mut().slider_width = (width - 84.0).max(60.0);
                    let slider = egui::Slider::new(&mut value, range.min..=range.max)
                        .step_by(range.step as f64)
                        .show_value(false);
                    let response = ui.add(slider);
                    ui.label(shown);
                    if response.dragged() {
                        self.dragging.insert(code, value);
                    }
                    let released = response.drag_stopped();
                    let clicked = response.changed() && !response.dragged();
                    if released || clicked {
                        self.dragging.remove(&code);
                        if value != current {
                            self.set_value(code, value);
                        }
                    }
                });
            } else {
                ui.label(&view.text);
            }
        });
        if let Some(why) = &prop.locked {
            if !self.told.contains(why) {
                lock_note(ui, why);
                self.told.push(why.clone());
            }
        }
    }

    fn colour(&mut self, ui: &mut Ui, cam: &Snapshot) {
        section(ui, "Colour", |ui| {
            self.told.clear();
            for code in [
                code::WHITE_BALANCE,
                code::COLOR_TEMP,
                code::WB_SHIFT_AB,
                code::WB_SHIFT_GM,
                code::DRO,
                code::CREATIVE_STYLE,
                code::PICTURE_PROFILE,
                code::PICTURE_EFFECT,
            ] {
                self.setting_row(ui, cam, code);
            }
            if cam.has_control(code::AWBL_BUTTON) {
                let locked = cam.value(code::AWBL_INDICATION) == Some(2);
                self.lock_toggle(ui, "Hold auto white balance", locked, code::AWBL_BUTTON);
            }
        });
    }

    /// A camera lock button (AEL, AWB lock, FEL) shown as a switch.
    fn lock_toggle(&mut self, ui: &mut Ui, label: &str, locked: bool, button: u16) {
        let mut on = locked;
        if ui.checkbox(&mut on, label).changed() {
            self.cam.send(Command::Click(button));
        }
    }

    // --------------------------------------------------------------- focus

    fn focus(&mut self, ui: &mut Ui, cam: &Snapshot, bt: &BtSnapshot) {
        section(ui, "Focus", |ui| {
            self.told.clear();
            for code in [
                code::FOCUS_MODE,
                code::FOCUS_AREA,
                code::AF_TRACKING_SENSITIVITY,
            ] {
                self.setting_row(ui, cam, code);
            }

            let usb_af = cam.has_control(code::SHUTTER_HALF);
            ui.horizontal(|ui| {
                if usb_af || bt.ready() {
                    let button = wide_button("Autofocus (hold)", 150.0, 32.0);
                    let (response, hold) = hold_button(ui, true, button);
                    response.on_hover_text("Like half-pressing the shutter button.");
                    match hold {
                        Hold::Pressed if usb_af => self.cam.send(Command::Button {
                            code: code::SHUTTER_HALF,
                            down: true,
                        }),
                        Hold::Released if usb_af => self.cam.send(Command::Button {
                            code: code::SHUTTER_HALF,
                            down: false,
                        }),
                        Hold::Pressed => self.bt.send(BtCommand::Button(BtButton::AfOn, true)),
                        Hold::Released => self.bt.send(BtCommand::Button(BtButton::AfOn, false)),
                        _ => {}
                    }
                }
                let status = match cam.prop(code::FOCUS_STATUS) {
                    Some(p) => Some((p.view.text.clone(), matches!(p.view.value, Some(2 | 6)))),
                    None => bt
                        .status
                        .focus_acquired
                        .map(|ok| (if ok { "Focused" } else { "Not focused" }.to_string(), ok)),
                };
                if let Some((text, focused)) = status {
                    ui.label(RichText::new(text).color(if focused { GOOD } else { WEAK }));
                }
            });
            if cam.has_control(code::AF_MF_HOLD) && cam.value(code::AF_MF_HOLD_ENABLED) != Some(0) {
                let (response, hold) =
                    hold_button(ui, true, wide_button("AF/MF hold", 150.0, 28.0));
                response.on_hover_text(
                    "Switches between autofocus and manual focus for as long as it is held.",
                );
                match hold {
                    Hold::Pressed | Hold::Released => self.cam.send(Command::Button {
                        code: code::AF_MF_HOLD,
                        down: hold == Hold::Pressed,
                    }),
                    _ => {}
                }
            }

            ui.label(weak("Manual focus").small());
            let usb_steps = cam.has_control(code::FOCUS_NEAR_FAR)
                && cam.value(code::MF_ADJUST_ENABLED) != Some(0);
            if usb_steps {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    let width = (ui.available_width() - 5.0 * 5.0 - 12.0) / 6.0;
                    for (text, amount, hint) in [
                        ("\u{25c0}\u{25c0}\u{25c0}", -7i8, "Nearer: large step"),
                        ("\u{25c0}\u{25c0}", -3, "Nearer: medium step"),
                        ("\u{25c0}", -1, "Nearer: small step"),
                        ("\u{25b6}", 1, "Farther: small step"),
                        ("\u{25b6}\u{25b6}", 3, "Farther: medium step"),
                        ("\u{25b6}\u{25b6}\u{25b6}", 7, "Farther: large step"),
                    ] {
                        if amount == 1 {
                            ui.add_space(12.0 - 5.0);
                        }
                        if ui
                            .add(wide_button(RichText::new(text).small(), width, 30.0))
                            .on_hover_text(hint)
                            .clicked()
                        {
                            self.cam.send(Command::FocusNudge(amount));
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(weak("Near").small());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(weak("Far").small());
                    });
                });
            } else if bt.ready() {
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - 8.0) / 2.0;
                    for (text, jog) in [
                        ("\u{25c0}  Near (hold)", Jog::FocusNear),
                        ("Far (hold)  \u{25b6}", Jog::FocusFar),
                    ] {
                        let (_, hold) = hold_button(ui, true, wide_button(text, width, 32.0));
                        self.bluetooth_jog(ui.ctx(), hold, jog, 0.25);
                    }
                });
                lock_note(
                    ui,
                    "Over Bluetooth. The camera must be in MF (or DMF) with the lens switch on AF.",
                );
            } else if cam.connected {
                lock_note(
                    ui,
                    &alphacontrol_core::advice::why_locked(
                        code::FOCUS_NEAR_FAR,
                        alphacontrol_core::advice::Facts(&[]),
                    ),
                );
            }
        });
    }

    fn bluetooth_jog(&mut self, ctx: &egui::Context, hold: Hold, jog: Jog, speed: f32) {
        match hold {
            Hold::Pressed => {
                self.hold_sent = Some(Instant::now());
                self.bt.send(BtCommand::Jog(jog, speed));
                ctx.request_repaint_after(HOLD_REPEAT);
            }
            Hold::Held => {
                if self.hold_tick(ctx) {
                    self.bt.send(BtCommand::Jog(jog, speed));
                }
            }
            Hold::Released => self.bt.send(BtCommand::Stop(jog)),
            Hold::Idle => {}
        }
    }

    // ---------------------------------------------------------------- zoom

    fn zoom_via(&self, cam: &Snapshot, bt: &BtSnapshot) -> Via {
        // USB first: it is the faster and steadier link.
        if cam.usb_zoom() {
            Via::Usb
        } else if bt.ready() {
            Via::Bluetooth
        } else {
            Via::Nothing
        }
    }

    fn zoom(&mut self, ui: &mut Ui, cam: &Snapshot, bt: &BtSnapshot) {
        section(ui, "Zoom", |ui| {
            self.told.clear();
            let via = self.zoom_via(cam, bt);
            let speed = self.store.settings().zoom_speed;
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 8.0) / 2.0;
                for (text, direction) in [("\u{25c0}  W  Wide", -1i8), ("Tele  T  \u{25b6}", 1)] {
                    let button = wide_button(RichText::new(text).strong(), width, 40.0);
                    let (response, hold) = hold_button(ui, via != Via::Nothing, button);
                    response.on_hover_text("Hold to zoom.");
                    match via {
                        Via::Usb => match hold {
                            Hold::Pressed => {
                                self.hold_sent = Some(Instant::now());
                                self.cam.send(Command::Zoom(direction));
                                ui.ctx().request_repaint_after(HOLD_REPEAT);
                            }
                            Hold::Held => {
                                if self.hold_tick(ui.ctx()) {
                                    self.cam.send(Command::Zoom(direction));
                                }
                            }
                            Hold::Released => self.cam.send(Command::Zoom(0)),
                            Hold::Idle => {}
                        },
                        Via::Bluetooth => {
                            let jog = if direction > 0 {
                                Jog::ZoomTele
                            } else {
                                Jog::ZoomWide
                            };
                            self.bluetooth_jog(ui.ctx(), hold, jog, speed);
                        }
                        Via::Nothing => {}
                    }
                }
            });
            match via {
                Via::Usb => {
                    ui.horizontal(|ui| {
                        chip(ui, "USB", GOOD, "Zoom is sent over USB.");
                        if let Some(scale) = cam.prop(code::ZOOM_SCALE) {
                            ui.label(&scale.view.text);
                        }
                    });
                    self.setting_row(ui, cam, code::ZOOM_SETTING);
                }
                Via::Bluetooth => {
                    ui.horizontal(|ui| {
                        chip(ui, "BT", BLUE, "Zoom is sent over Bluetooth.");
                        ui.label(weak("Speed"));
                        let mut value = speed;
                        ui.spacing_mut().slider_width = (ui.available_width() - 10.0).max(60.0);
                        let response =
                            ui.add(egui::Slider::new(&mut value, 0.0..=1.0).show_value(false));
                        if response.changed() {
                            self.save_settings(|s| s.zoom_speed = value);
                        }
                    });
                    ui.add(
                        egui::Label::new(
                            weak(
                                "Zooms a power zoom lens. With other lenses, switch on Clear \
                                 Image Zoom or Digital zoom on the camera (MENU \u{203a} Zoom \
                                 Setting).",
                            )
                            .small(),
                        )
                        .wrap(),
                    );
                }
                Via::Nothing => {
                    if let Some(problem) = cam.zoom_problem.as_deref().filter(|_| cam.connected) {
                        lock_note(ui, problem);
                    }
                    match &bt.state {
                        BtState::Off | BtState::NoCamera => {
                            ui.add(
                                egui::Label::new(
                                    "Bluetooth can zoom this camera: AlphaControl then acts \
                                     as Sony's wireless remote.",
                                )
                                .wrap(),
                            );
                            if ui.button("Set up Bluetooth zoom").clicked() {
                                self.settings_open = true;
                            }
                        }
                        _ => self.bluetooth_status(ui, bt),
                    }
                }
            }
        });
    }

    fn bluetooth_status(&mut self, ui: &mut Ui, bt: &BtSnapshot) {
        match &bt.state {
            BtState::Off => {
                ui.label(weak("Bluetooth is switched off."));
            }
            BtState::NoCamera => {
                ui.label(weak("No camera is paired for Bluetooth yet."));
            }
            BtState::Connecting => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(weak("Connecting over Bluetooth\u{2026}"));
                });
            }
            BtState::Ready => {
                ui.label(RichText::new(format!("Bluetooth connected to {}.", bt.name)).color(BLUE));
            }
            BtState::Waiting(why) => {
                ui.add(egui::Label::new(weak(format!("Bluetooth is waiting: {why}"))).wrap());
            }
        }
    }

    // ------------------------------------------------------------- buttons

    fn buttons(&mut self, ui: &mut Ui, cam: &Snapshot, bt: &BtSnapshot) {
        section(ui, "Camera buttons", |ui| {
            let record_via = if cam.has_control(code::MOVIE_BUTTON) {
                Via::Usb
            } else if bt.ready() {
                Via::Bluetooth
            } else {
                Via::Nothing
            };
            let shutter_via = if cam.has_control(code::SHUTTER_FULL) {
                Via::Usb
            } else if bt.ready() {
                Via::Bluetooth
            } else {
                Via::Nothing
            };
            let recording = match record_via {
                Via::Usb => cam.value(code::MOVIE_STATE) == Some(1),
                _ => bt.status.recording == Some(true),
            };
            let cannot_record = cam.value(code::MOVIE_STATE) == Some(2);

            ui.horizontal(|ui| {
                let width = (ui.available_width() - 8.0) / 2.0;
                let text = if recording {
                    RichText::new("\u{25a0}  Stop recording").strong()
                } else {
                    RichText::new("\u{25cf}  Record").strong()
                };
                let mut button = wide_button(text, width, 40.0);
                if recording {
                    button = button.fill(RED.gamma_multiply(0.75));
                }
                let enabled = record_via != Via::Nothing && !cannot_record;
                if ui.add_enabled(enabled, button).clicked() {
                    match record_via {
                        Via::Usb => self.cam.send(Command::ToggleMovie),
                        _ => self.bt.send(BtCommand::Click(BtButton::Record)),
                    }
                }
                let photo = wide_button("Take photo", width, 40.0);
                if ui.add_enabled(shutter_via != Via::Nothing, photo).clicked() {
                    match shutter_via {
                        Via::Usb => self.cam.send(Command::Capture {
                            dir: self.store.settings().capture_dir(),
                        }),
                        _ => self.bt.send(BtCommand::Shoot),
                    }
                }
            });

            if cam.has_control(code::AEL_BUTTON) {
                let locked = cam.value(code::AEL_INDICATION) == Some(2);
                self.lock_toggle(ui, "Hold exposure (AEL)", locked, code::AEL_BUTTON);
            }
            // Flash exposure lock only means something with a flash that fires.
            let flash_on = cam.value(code::FLASH_MODE).is_some_and(|v| v != 2);
            if cam.has_control(code::FEL_BUTTON) && flash_on && !cam.mode.contains("ovie") {
                let locked = cam.value(code::FEL_INDICATION) == Some(2);
                self.lock_toggle(ui, "Hold flash level (FEL)", locked, code::FEL_BUTTON);
            }

            if bt.state != BtState::Off {
                ui.horizontal(|ui| {
                    chip(
                        ui,
                        "BT",
                        if bt.ready() { BLUE } else { WEAK },
                        "Bluetooth only",
                    );
                    let (response, hold) =
                        hold_button(ui, bt.ready(), wide_button("C1", 64.0, 30.0));
                    response.on_hover_text(
                        "Presses the camera's C1 button: whatever you assigned to it in MENU \
                         \u{203a} Custom Key.",
                    );
                    if matches!(hold, Hold::Pressed | Hold::Released) {
                        self.bt
                            .send(BtCommand::Button(BtButton::C1, hold == Hold::Pressed));
                    }
                    let (response, hold) =
                        hold_button(ui, bt.ready(), wide_button("AF-ON", 64.0, 30.0));
                    response.on_hover_text("Holds the AF-ON function.");
                    if matches!(hold, Hold::Pressed | Hold::Released) {
                        self.bt
                            .send(BtCommand::Button(BtButton::AfOn, hold == Hold::Pressed));
                    }
                });
            }
        });
    }

    // ------------------------------------------------------------- presets

    fn presets(&mut self, ui: &mut Ui, cam: &Snapshot) {
        section(ui, "Presets", |ui| {
            let presets = self.store.presets().to_vec();
            if presets.is_empty() {
                ui.add(
                    egui::Label::new(weak(
                        "Save the current look (exposure, colour, focus settings) and bring \
                         it back with one click.",
                    ))
                    .wrap(),
                );
            }
            for preset in presets {
                ui.horizontal(|ui| {
                    let summary: Vec<&str> = preset
                        .values
                        .iter()
                        .filter(|v| ["shutter", "fnumber", "iso", "wb"].contains(&v.key.as_str()))
                        .map(|v| v.label.as_str())
                        .collect();
                    if ui
                        .add_enabled(cam.connected, egui::Button::new(&preset.name))
                        .on_hover_text(summary.join("  \u{b7}  "))
                        .clicked()
                    {
                        self.run(Command::ApplyPreset(preset.clone()));
                    }
                    ui.label(weak(summary.join(" \u{b7} ")).small());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(weak("file")).frame(false))
                            .on_hover_text("Save this preset as a file in the presets folder")
                            .clicked()
                        {
                            match self.store.export_preset(&preset.name) {
                                Ok(path) => {
                                    self.toast(format!("Saved to {}", path.display()), false)
                                }
                                Err(e) => self.toast(e, true),
                            }
                        }
                        if ui
                            .add(egui::Button::new(weak("\u{d7}")).frame(false))
                            .on_hover_text("Delete this preset")
                            .clicked()
                        {
                            if let Err(e) = self.store.delete_preset(&preset.name) {
                                self.toast(e, true);
                            }
                        }
                    });
                });
            }
            ui.horizontal(|ui| {
                let name = self.preset_name.trim().to_string();
                let save = ui
                    .with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let save = ui.add_enabled(
                            cam.connected && !name.is_empty(),
                            egui::Button::new("Save current"),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.preset_name)
                                .hint_text("Preset name")
                                .desired_width(ui.available_width()),
                        );
                        save
                    })
                    .inner;
                if save.clicked() {
                    self.run(Command::CapturePreset(name));
                }
            });
            if ui
                .add(egui::Button::new(weak("Load preset files").small()).frame(false))
                .on_hover_text(format!(
                    "Reads every preset file in {}",
                    self.store.presets_dir().display()
                ))
                .clicked()
            {
                match self.store.import_presets() {
                    Ok(0) => self.toast("No preset files found in the presets folder.", false),
                    Ok(n) => self.toast(format!("{n} preset file(s) loaded."), false),
                    Err(e) => self.toast(e, true),
                }
            }
        });
    }

    // ---------------------------------------------------- stills and more

    fn more_settings(&mut self, ui: &mut Ui, cam: &Snapshot) {
        section(ui, "Stills and flash", |ui| {
            self.told.clear();
            egui::CollapsingHeader::new("Photo settings")
                .id_salt("stills")
                .show(ui, |ui| {
                    for code in [
                        code::FILE_FORMAT,
                        code::COMPRESSION,
                        code::JPEG_QUALITY,
                        code::IMAGE_SIZE,
                        code::ASPECT_RATIO,
                        code::DRIVE_MODE,
                        code::SAVE_DESTINATION,
                        code::FLASH_MODE,
                        code::FLASH_COMP,
                        code::RED_EYE,
                        code::WIRELESS_FLASH,
                        code::INTERVAL_REC,
                        code::MOVIE_FORMAT,
                        code::MOVIE_SETTING,
                    ] {
                        self.setting_row(ui, cam, code);
                    }
                });
        });
    }

    fn everything(&mut self, ui: &mut Ui, cam: &Snapshot) {
        section(ui, "Camera status", |ui| {
            egui::CollapsingHeader::new("Everything the camera reports")
                .id_salt("everything")
                .show(ui, |ui| {
                    egui::Grid::new("all-props")
                        .num_columns(2)
                        .spacing([12.0, 4.0])
                        .striped(true)
                        .show(ui, |ui| {
                            for prop in &cam.properties {
                                let group = match prop.view.group {
                                    Group::Other => weak(&prop.view.name).italics(),
                                    _ => weak(&prop.view.name),
                                };
                                ui.label(group.small());
                                let mut text = RichText::new(&prop.view.text).small();
                                if prop.locked.is_some() {
                                    text = text.color(WEAK);
                                }
                                let value = ui.label(text);
                                if let Some(why) = &prop.locked {
                                    value.on_hover_text(why);
                                }
                                ui.end_row();
                            }
                        });
                });
        });
    }

    // ------------------------------------------------------------ settings

    fn settings_window(&mut self, ctx: &egui::Context, cam: &Snapshot, bt: &BtSnapshot) {
        if !self.settings_open {
            return;
        }
        let settings = self.store.settings().clone();
        let modal = egui::Modal::new(egui::Id::unique("settings"))
            .frame(
                theme::card()
                    .inner_margin(Margin::same(18))
                    .stroke(Stroke::new(1.0, theme::LINE)),
            )
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 64.0).clamp(300.0, 400.0));
                ui.horizontal(|ui| {
                    ui.heading("Settings");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Done").clicked() {
                            self.settings_open = false;
                        }
                    });
                });
                ScrollArea::vertical()
                    .max_height(ctx.content_rect().height() - 170.0)
                    .min_scrolled_height(ctx.content_rect().height() - 170.0)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        ui.label(weak("CONNECTION").small().strong());
                        let mut auto = settings.auto_connect;
                        if ui
                            .checkbox(&mut auto, "Connect to the camera automatically")
                            .changed()
                        {
                            self.save_settings(|s| s.auto_connect = auto);
                        }
                        let mut on_demand = settings.apply_on_demand;
                        if ui
                            .checkbox(&mut on_demand, "Use USB only when I press Apply")
                            .on_hover_text(
                                "Changes are collected in the window and sent in one short USB \
                                 connection. For cameras that blank HDMI while USB is connected.",
                            )
                            .changed()
                        {
                            self.save_settings(|s| s.apply_on_demand = on_demand);
                            if on_demand {
                                if cam.connected {
                                    self.cache = Some(cam.clone());
                                }
                                self.cam.send(Command::Disconnect);
                            } else {
                                self.pending.clear();
                            }
                        }
                        ui.horizontal(|ui| {
                            ui.label("Refresh settings every");
                            egui::ComboBox::from_id_salt("poll")
                                .selected_text(format!("{:.1} s", settings.poll_ms as f32 / 1000.0))
                                .show_ui(ui, |ui| {
                                    for ms in [500u64, 1000, 2000, 5000] {
                                        let label = format!("{:.1} s", ms as f32 / 1000.0);
                                        if ui
                                            .selectable_label(settings.poll_ms == ms, label)
                                            .clicked()
                                        {
                                            self.save_settings(|s| s.poll_ms = ms);
                                        }
                                    }
                                });
                        });
                        ui.horizontal(|ui| {
                            if cam.connected {
                                if ui.button("Disconnect").clicked() {
                                    self.cam.send(Command::Disconnect);
                                }
                            } else if ui.button("Connect now").clicked() {
                                self.cam.send(Command::Connect(None));
                            }
                        });

                        ui.separator();
                        ui.label(weak("BLUETOOTH (EXTENDED MODE)").small().strong());
                        ui.add(
                            egui::Label::new(weak(
                                "USB stays the main link. Bluetooth adds what the camera's USB \
                             mode lacks, such as zoom on the a6100 and the C1 button, and \
                             works without a cable.",
                            ))
                            .wrap(),
                        );
                        let mut on = settings.bluetooth;
                        if ui.checkbox(&mut on, "Use Bluetooth").changed() {
                            self.save_settings(|s| s.bluetooth = on);
                        }
                        if settings.bluetooth {
                            self.bluetooth_setup(ui, &settings, bt);
                        }

                        ui.separator();
                        ui.label(weak("WINDOW").small().strong());
                        let mut top = settings.always_on_top;
                        if ui
                            .checkbox(&mut top, "Keep the window above other windows")
                            .changed()
                        {
                            self.save_settings(|s| s.always_on_top = top);
                            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if top {
                                egui::WindowLevel::AlwaysOnTop
                            } else {
                                egui::WindowLevel::Normal
                            }));
                        }
                        if !settings.dismissed.is_empty()
                            && ui.button("Show hidden tips again").clicked()
                        {
                            self.save_settings(|s| s.dismissed.clear());
                        }

                        ui.separator();
                        ui.label(weak("PHOTOS").small().strong());
                        ui.label("Save photos handed over by the camera to");
                        let edit = ui.add(
                            egui::TextEdit::singleline(&mut self.capture_dir)
                                .hint_text(settings.capture_dir().display().to_string())
                                .desired_width(f32::INFINITY),
                        );
                        if edit.lost_focus() && self.capture_dir != settings.capture_dir {
                            let dir = self.capture_dir.trim().to_string();
                            self.save_settings(|s| s.capture_dir = dir);
                        }

                        ui.separator();
                        self.update_settings(ui, &settings);

                        ui.separator();
                        ui.label(weak("TROUBLESHOOTING").small().strong());
                        if ui
                            .button("Copy camera report")
                            .on_hover_text(
                                "Copies what the camera reports about itself, for a bug report. \
                             It holds no serial number or personal data.",
                            )
                            .clicked()
                        {
                            self.cam.send(Command::Report);
                        }
                        ui.add(
                            egui::Label::new(
                                weak(format!(
                                    "Settings are kept in {} and nowhere else.",
                                    self.store.path().display()
                                ))
                                .small(),
                            )
                            .wrap(),
                        );
                    });
            });
        if modal.should_close() {
            self.settings_open = false;
        }
    }

    fn bluetooth_setup(&mut self, ui: &mut Ui, settings: &crate::store::Settings, bt: &BtSnapshot) {
        self.bluetooth_status(ui, bt);
        if let Some(address) = settings.bluetooth_address {
            ui.horizontal(|ui| {
                ui.label(format!(
                    "Paired with {} ({})",
                    if settings.bluetooth_name.is_empty() {
                        "camera"
                    } else {
                        &settings.bluetooth_name
                    },
                    ble::format_address(address)
                ));
                if ui
                    .button("Forget")
                    .on_hover_text("Removes the pairing so you can pair again.")
                    .clicked()
                {
                    self.bt.send(BtCommand::Forget(address));
                    self.save_settings(|s| {
                        s.bluetooth_address = None;
                        s.bluetooth_name.clear();
                    });
                }
            });
            return;
        }

        ui.label("Pair once, on the camera:");
        for (n, step) in [
            "MENU \u{203a} Network \u{203a} Bluetooth Settings \u{203a} Bluetooth Function: On",
            "MENU \u{203a} Network \u{203a} Bluetooth Rmt Ctrl: On",
            "MENU \u{203a} Network \u{203a} Bluetooth Settings \u{203a} Pairing, and leave \
             that screen open",
            "Search below and choose Pair. Confirm on the camera if it asks.",
        ]
        .iter()
        .enumerate()
        {
            ui.horizontal_top(|ui| {
                ui.label(RichText::new(format!("{}.", n + 1)).color(ACCENT).strong());
                ui.add(egui::Label::new(*step).wrap());
            });
        }
        ui.add(
            egui::Label::new(
                weak(
                    "While Bluetooth Rmt Ctrl is on, the camera cannot link to a phone for \
                     location data, and it will not sleep.",
                )
                .small(),
            )
            .wrap(),
        );
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!bt.scanning, egui::Button::new("Search for cameras"))
                .clicked()
            {
                self.bt.send(BtCommand::Scan);
            }
            if bt.scanning {
                ui.spinner();
                ui.label(weak("Searching\u{2026}"));
            }
        });
        if bt.scan_empty {
            ui.add(
                egui::Label::new(weak(
                    "No Sony camera found. Check that this computer's Bluetooth is on and \
                     the camera is on its pairing screen.",
                ))
                .wrap(),
            );
        }
        for found in &bt.found {
            ui.horizontal(|ui| {
                ui.label(&found.name);
                if !found.advert.pairing_open {
                    ui.label(weak("not on its pairing screen").small());
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Pair").clicked() {
                        self.bt.send(BtCommand::Pair(found.address));
                    }
                });
            });
        }
    }

    // -------------------------------------------------------------- toasts

    fn show_toasts(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        self.toasts.retain(|t| t.until > now);
        if self.toasts.is_empty() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(500));
        let mut dismiss = None;
        egui::Area::new(egui::Id::unique("toasts"))
            .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -14.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_max_width((ctx.content_rect().width() - 32.0).min(408.0));
                for (index, toast) in self.toasts.iter().enumerate() {
                    let color = if toast.error { RED } else { GOOD };
                    let frame = egui::Frame::new()
                        .fill(theme::TILE)
                        .stroke(Stroke::new(1.0, color.gamma_multiply(0.7)))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 9));
                    let response = frame
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(egui::Label::new(&toast.text).wrap());
                        })
                        .response;
                    if response.interact(Sense::click()).clicked() {
                        dismiss = Some(index);
                    }
                }
            });
        if let Some(index) = dismiss {
            self.toasts.remove(index);
        }
    }
}
