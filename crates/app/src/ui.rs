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

/// A change made in the window that the camera has not confirmed yet.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    /// A value picked from a list or a slider.
    Value(i64),
    /// Presses of the minus and plus buttons, added up.
    Notches(i32),
}

struct Pending {
    change: Change,
    /// When the user last touched it. It is sent once they pause.
    at: Instant,
    /// When it went to the camera, and what the camera read then.
    sent: Option<(Instant, Option<i64>)>,
}

/// Changes are sent once the user has paused for this long, so a burst of
/// clicks becomes one command.
const SEND_AFTER: Duration = Duration::from_millis(350);
/// A sent change stops being shown after this long without confirmation.
const CONFIRM_WITHIN: Duration = Duration::from_secs(4);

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
    /// Changes shown in the window ahead of the camera, by property code.
    pending: HashMap<u16, Pending>,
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
            settings.auto_connect,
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
            pending: HashMap::new(),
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

    /// Change a setting. The window shows it at once; the camera gets it
    /// when the user pauses.
    fn set_value(&mut self, code: u16, value: i64) {
        self.pending.insert(
            code,
            Pending {
                change: Change::Value(value),
                at: Instant::now(),
                sent: None,
            },
        );
    }

    /// One press of minus or plus. Presses in quick succession add up.
    fn nudge(&mut self, code: u16, notches: i8) {
        let mut total = notches as i32;
        match self.pending.get(&code) {
            Some(Pending {
                change: Change::Notches(n),
                sent: None,
                ..
            }) => total += n,
            Some(Pending {
                change: Change::Value(value),
                sent: None,
                ..
            }) => self.cam.send(Command::Set {
                code,
                value: *value,
            }),
            _ => {}
        }
        if total == 0 {
            self.pending.remove(&code);
            return;
        }
        self.pending.insert(
            code,
            Pending {
                change: Change::Notches(total.clamp(-100, 100)),
                at: Instant::now(),
                sent: None,
            },
        );
    }

    /// Send what the user has finished adjusting, and forget what the
    /// camera has taken.
    fn flush_pending(&mut self, ctx: &egui::Context, cam: &Snapshot) {
        if self.pending.is_empty() {
            return;
        }
        if !cam.connected {
            self.pending.clear();
            return;
        }
        self.pending.retain(|code, p| match p.sent {
            Some((at, before)) => at.elapsed() < CONFIRM_WITHIN && cam.value(*code) == before,
            None => true,
        });
        let mut wake = CONFIRM_WITHIN;
        for (&code, p) in self.pending.iter_mut() {
            if p.sent.is_some() {
                wake = wake.min(Duration::from_millis(200));
                continue;
            }
            let waited = p.at.elapsed();
            if waited < SEND_AFTER {
                wake = wake.min(SEND_AFTER - waited);
                continue;
            }
            match p.change {
                Change::Value(value) => self.cam.send(Command::Set { code, value }),
                Change::Notches(notches) => self.cam.send(Command::Nudge {
                    code,
                    notches: notches as i8,
                }),
            }
            p.sent = Some((Instant::now(), cam.value(code)));
            wake = wake.min(Duration::from_millis(200));
        }
        // A value the camera already has needs no confirmation.
        self.pending.retain(|code, p| match (p.change, p.sent) {
            (Change::Value(value), Some((_, before))) => {
                !before.is_some_and(|b| props::values_equal(*code, b, value))
            }
            _ => true,
        });
        if !self.pending.is_empty() {
            ctx.request_repaint_after(wake);
        }
    }

    /// The setting as the window should show it: the camera's report, with
    /// a change that is still on its way laid over it. The second part is a
    /// count of button presses not yet confirmed, such as "+2".
    fn shown(&self, view: &props::PropertyView) -> (props::PropertyView, Option<String>) {
        let mut view = view.clone();
        match self.pending.get(&view.code).map(|p| p.change) {
            Some(Change::Value(value)) => {
                view.text = match view.options.iter().find(|o| o.value == value) {
                    Some(option) => option.label.clone(),
                    None => props::lookup(view.code)
                        .map(|m| props::format_value(m.kind, value))
                        .unwrap_or_else(|| value.to_string()),
                };
                view.value = Some(value);
                (view, None)
            }
            Some(Change::Notches(n)) => (view, Some(format!("{n:+}"))),
            None => (view, None),
        }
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
            auto_connect: s.auto_connect,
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
                Note::Error(text) => self.toast(text, true),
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
                    self.toast("Report copied to the clipboard.", false);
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
        self.flush_pending(&ctx, &cam);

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
                                if cam.connected {
                                    self.connected(ui, &cam, &bt);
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

/// A section that starts folded: the title row opens and closes it.
fn folding_section(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui)) {
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        let id = ui.make_persistent_id(("section", title));
        let mut state =
            egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
        let row = ui
            .horizontal(|ui| {
                ui.label(
                    RichText::new(title.to_uppercase())
                        .small()
                        .color(WEAK)
                        .strong(),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (rect, response) =
                        ui.allocate_exact_size(egui::vec2(14.0, 14.0), Sense::hover());
                    let openness = state.openness(ui.ctx());
                    egui::collapsing_header::paint_default_icon(
                        ui,
                        openness,
                        &response.with_new_rect(rect),
                    );
                });
            })
            .response;
        let row = ui
            .interact(row.rect, id.with("row"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if row.clicked() {
            state.toggle(ui);
        }
        state.show_body_unindented(ui, |ui| {
            ui.add_space(2.0);
            body(ui)
        });
    });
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

fn chip(ui: &mut Ui, text: &str, color: Color32, hint: &str) -> Response {
    let label = egui::Frame::new()
        .fill(color.gamma_multiply(0.16))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).small().strong().color(color))
        })
        .response;
    if hint.is_empty() {
        label
    } else {
        label.on_hover_text(hint)
    }
}

/// A chip that can be clicked.
fn chip_button(ui: &mut Ui, text: &str, color: Color32, hint: &str) -> bool {
    let rect = chip(ui, text, color, "").rect;
    ui.interact(rect, ui.scope_id().with(("chip", text)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(hint)
        .clicked()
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
                chip(ui, "DEMO", ACCENT, "Simulated camera.");
            }
            if cam.connected {
                let hint = format!("{} Click to disconnect.", cam.link);
                if chip_button(ui, "USB", GOOD, &hint) {
                    self.cam.send(Command::Disconnect);
                }
            } else if chip_button(ui, "USB", WEAK, "USB not connected. Click to connect.") {
                self.cam.send(Command::Connect(None));
            }
            let _ = match &bt.state {
                BtState::Off => None,
                BtState::Ready => Some(chip(ui, "BT", BLUE, "Bluetooth connected.")),
                BtState::Connecting => {
                    Some(chip(ui, "BT\u{2026}", WEAK, "Connecting over Bluetooth."))
                }
                BtState::NoCamera => Some(chip(ui, "BT", WEAK, "No camera paired.")),
                BtState::Waiting(why) => Some(chip(ui, "BT", WEAK, why)),
            };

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
                        if update::SELF_UPDATE && ui.button("Update").clicked() {
                            self.updater.install(update.clone());
                        }
                        ui.hyperlink_to("Release notes", &update.page);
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
            "AlphaControl {} \u{b7} {} \u{b7} {} {}",
            update::version_text(),
            update::mode().label(),
            update::os_label(),
            update::arch()
        ));
        let mut check = settings.check_updates;
        if ui
            .checkbox(&mut check, "Check for updates on start")
            .on_hover_text(
                "Queries GitHub for the latest release. Updates are installed on request.",
            )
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
                    ui.label(RichText::new("Up to date.").color(GOOD));
                }
                update::State::Available(u) if update::SELF_UPDATE => {
                    if ui.button(format!("Update to {}", u.version)).clicked() {
                        self.updater.install(u.clone());
                    }
                }
                update::State::Available(u) => {
                    ui.hyperlink_to(format!("Download {}", u.version), &u.page);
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
            _ if !update::SELF_UPDATE => "Updates are downloaded from the release page.",
            update::Mode::Installed => "Installed copy. Updates run the new installer.",
            update::Mode::Portable => "Portable copy. Updates replace the files in this folder.",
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
                            .on_hover_text("Dismiss")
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
        self.zoom(ui, cam, bt);
        self.focus(ui, cam, bt);
        self.buttons(ui, cam, bt);
        section(ui, "Camera settings", |ui| {
            ui.add(
                egui::Label::new(weak(
                    "Exposure, colour and other settings require USB. On some cameras, HDMI \
                     output is off in Movie mode while USB is connected.",
                ))
                .wrap(),
            );
            if ui.button("Connect USB").clicked() {
                self.cam.send(Command::Connect(None));
            }
            if let Some(error) = &cam.error {
                lock_note(ui, error);
            }
        });
    }

    fn disconnected(&mut self, ui: &mut Ui, cam: &Snapshot, bt: &BtSnapshot) {
        section(ui, "No camera connected", |ui| {
            ui.label(RichText::new("Connect a camera").heading());
            for (n, step) in [
                "Connect the camera by USB and switch it on.",
                "Camera: MENU \u{203a} Setup \u{203a} USB Connection \u{203a} PC Remote.",
                "Camera: MENU \u{203a} Network \u{203a} Ctrl w/ Smartphone \u{203a} Off.",
                "Close Imaging Edge Remote. Only one program can control the camera.",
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
                if ui.button("Retry").clicked() {
                    self.cam.send(Command::Connect(None));
                }
                if !self.demo && ui.button("Demo camera").clicked() {
                    self.cam.send(Command::Connect(Some(DEMO_ID.into())));
                }
            });
            ui.label(weak(
                "USB live view is never enabled. On the a6100 in Movie mode, HDMI output is \
                 black while USB is connected.",
            ));
        });
        if ble::SUPPORTED || self.demo {
            section(ui, "Bluetooth", |ui| {
                if matches!(bt.state, BtState::Off | BtState::NoCamera) {
                    ui.add(
                        egui::Label::new(weak(
                            "Zoom, focus, record and shutter without USB. HDMI output is not \
                             affected.",
                        ))
                        .wrap(),
                    );
                    if ui.button("Set up Bluetooth").clicked() {
                        self.settings_open = true;
                    }
                } else {
                    self.bluetooth_status(ui, bt);
                }
            });
        }
    }

    // ------------------------------------------------------------ exposure

    fn exposure(&mut self, ui: &mut Ui, cam: &Snapshot) {
        section(ui, "Exposure", |ui| {
            self.told.clear();
            ui.horizontal(|ui| {
                ui.label(weak("Mode"));
                ui.label(RichText::new(&cam.mode).strong())
                    .on_hover_text("Set on the camera.");
                if cam.demo {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        egui::ComboBox::from_id_salt("demo-dial")
                            .selected_text("Demo mode dial")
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
                        "Set automatically in {}. Available in P, A, S and M.",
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
        let (view, waiting) = self.shown(view);
        theme::tile().show(ui, |ui| {
            ui.set_width(width - 20.0);
            ui.vertical(|ui| self.exposure_tile_body(ui, &view, label, waiting.as_deref()));
        });
    }

    fn exposure_tile_body(
        &mut self,
        ui: &mut Ui,
        view: &alphacontrol_core::PropertyView,
        label: &str,
        waiting: Option<&str>,
    ) {
        {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.horizontal(|ui| {
                ui.label(weak(label).small());
                if let Some(waiting) = waiting {
                    ui.label(RichText::new(waiting).small().strong().color(ACCENT));
                }
            });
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
                        self.nudge(view.code, notches);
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
        let (view, _) = self.shown(&prop.view);
        let view = &view;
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
                self.lock_toggle(ui, "AWB lock", locked, code::AWBL_BUTTON);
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
                    response.on_hover_text("Shutter half-press.");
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
                response.on_hover_text("Switches between AF and MF while held.");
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
                lock_note(ui, "Requires MF or DMF, with the lens switch on AF.");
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
                for (text, direction) in [("\u{25c0}  Wide", -1i8), ("Tele  \u{25b6}", 1)] {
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
                                "Requires a power zoom lens, or Clear Image Zoom or Digital \
                                 Zoom (MENU \u{203a} Zoom Setting).",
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
                        BtState::Off | BtState::NoCamera if ble::SUPPORTED || self.demo => {
                            ui.label("Zoom is available over Bluetooth.");
                            if ui.button("Set up Bluetooth").clicked() {
                                self.settings_open = true;
                            }
                        }
                        BtState::Off | BtState::NoCamera => {}
                        _ => self.bluetooth_status(ui, bt),
                    }
                }
            }
        });
    }

    fn bluetooth_status(&mut self, ui: &mut Ui, bt: &BtSnapshot) {
        match &bt.state {
            BtState::Off => {
                ui.label(weak("Bluetooth is off."));
            }
            BtState::NoCamera => {
                ui.label(weak("No camera paired."));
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
                ui.add(egui::Label::new(weak(format!("Bluetooth: {why}"))).wrap());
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
                self.lock_toggle(ui, "AE lock (AEL)", locked, code::AEL_BUTTON);
            }
            // Flash exposure lock only means something with a flash that fires.
            let flash_on = cam.value(code::FLASH_MODE).is_some_and(|v| v != 2);
            if cam.has_control(code::FEL_BUTTON) && flash_on && !cam.mode.contains("ovie") {
                let locked = cam.value(code::FEL_INDICATION) == Some(2);
                self.lock_toggle(ui, "Flash lock (FEL)", locked, code::FEL_BUTTON);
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
                        "Camera C1 button, as assigned in MENU \u{203a} Custom Key.",
                    );
                    if matches!(hold, Hold::Pressed | Hold::Released) {
                        self.bt
                            .send(BtCommand::Button(BtButton::C1, hold == Hold::Pressed));
                    }
                    // Without USB, "Autofocus (hold)" above is this button.
                    if cam.has_control(code::SHUTTER_HALF) {
                        let (response, hold) =
                            hold_button(ui, bt.ready(), wide_button("AF-ON", 64.0, 30.0));
                        response.on_hover_text("AF-ON button.");
                        if matches!(hold, Hold::Pressed | Hold::Released) {
                            self.bt
                                .send(BtCommand::Button(BtButton::AfOn, hold == Hold::Pressed));
                        }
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
                        "Stores the current exposure, colour and focus settings for recall.",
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
                        self.cam.send(Command::ApplyPreset(preset.clone()));
                    }
                    ui.label(weak(summary.join(" \u{b7} ")).small());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(weak("file")).frame(false))
                            .on_hover_text("Export to the presets folder")
                            .clicked()
                        {
                            match self.store.export_preset(&preset.name) {
                                Ok(path) => {
                                    self.toast(format!("Exported to {}.", path.display()), false)
                                }
                                Err(e) => self.toast(e, true),
                            }
                        }
                        if ui
                            .add(egui::Button::new(weak("\u{d7}")).frame(false))
                            .on_hover_text("Delete")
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
                            egui::Button::new("Save"),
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
                    self.cam.send(Command::CapturePreset(name));
                }
            });
            if ui
                .add(egui::Button::new(weak("Import preset files").small()).frame(false))
                .on_hover_text(format!(
                    "Imports all preset files in {}",
                    self.store.presets_dir().display()
                ))
                .clicked()
            {
                match self.store.import_presets() {
                    Ok(0) => self.toast("No preset files found.", false),
                    Ok(n) => self.toast(format!("{n} preset file(s) imported."), false),
                    Err(e) => self.toast(e, true),
                }
            }
        });
    }

    // ---------------------------------------------------- stills and more

    fn more_settings(&mut self, ui: &mut Ui, cam: &Snapshot) {
        folding_section(ui, "Photo and recording", |ui| {
            self.told.clear();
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
    }

    fn everything(&mut self, ui: &mut Ui, cam: &Snapshot) {
        folding_section(ui, "All properties", |ui| {
            egui::Grid::new("all-props")
                .num_columns(2)
                .spacing([12.0, 4.0])
                .striped(true)
                .show(ui, |ui| {
                    for prop in &cam.properties {
                        let name = match prop.view.group {
                            Group::Other => weak(&prop.view.name).italics(),
                            _ => weak(&prop.view.name),
                        };
                        ui.label(name.small());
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
                        if ui.checkbox(&mut auto, "Connect automatically").changed() {
                            self.save_settings(|s| s.auto_connect = auto);
                        }
                        ui.horizontal(|ui| {
                            ui.label("Refresh interval");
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
                            } else if ui.button("Connect").clicked() {
                                self.cam.send(Command::Connect(None));
                            }
                        });

                        ui.separator();
                        ui.label(weak("BLUETOOTH").small().strong());
                        ui.add(
                            egui::Label::new(weak(
                                "Adds zoom, held manual focus, C1 and AF-ON. USB remains the \
                                 primary link.",
                            ))
                            .wrap(),
                        );
                        let mut on = settings.bluetooth;
                        let available = ble::SUPPORTED || self.demo;
                        if ui
                            .add_enabled(
                                available,
                                egui::Checkbox::new(&mut on, "Enable Bluetooth"),
                            )
                            .changed()
                        {
                            self.save_settings(|s| s.bluetooth = on);
                        }
                        if !available {
                            ui.label(weak("Available on Windows only.").small());
                        } else if settings.bluetooth {
                            self.bluetooth_setup(ui, &settings, bt);
                        }

                        ui.separator();
                        ui.label(weak("WINDOW").small().strong());
                        let mut top = settings.always_on_top;
                        if ui.checkbox(&mut top, "Always on top").changed() {
                            self.save_settings(|s| s.always_on_top = top);
                            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if top {
                                egui::WindowLevel::AlwaysOnTop
                            } else {
                                egui::WindowLevel::Normal
                            }));
                        }
                        if !settings.dismissed.is_empty()
                            && ui.button("Restore dismissed tips").clicked()
                        {
                            self.save_settings(|s| s.dismissed.clear());
                        }

                        ui.separator();
                        ui.label(weak("PHOTOS").small().strong());
                        ui.label("Folder for transferred photos");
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
                                "Copies the camera's reported state for a bug report. Contains \
                                 no serial number.",
                            )
                            .clicked()
                        {
                            self.cam.send(Command::Report);
                        }
                        ui.add(
                            egui::Label::new(
                                weak(format!("Settings file: {}", self.store.path().display()))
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
                    .on_hover_text("Removes the pairing.")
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

        ui.label("Pairing, required once:");
        for (n, step) in [
            "MENU \u{203a} Network \u{203a} Bluetooth Settings \u{203a} Bluetooth Function: On",
            "MENU \u{203a} Network \u{203a} Bluetooth Rmt Ctrl: On",
            "MENU \u{203a} Network \u{203a} Bluetooth Settings \u{203a} Pairing (keep the screen open)",
            "Search for cameras, then Pair. Confirm on the camera if prompted.",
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
                    "With Bluetooth Rmt Ctrl on, the camera does not enter power save and \
                     cannot use the phone location link.",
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
                    "No camera found. Check that Bluetooth is on and the camera shows its \
                     Pairing screen.",
                ))
                .wrap(),
            );
        }
        for found in &bt.found {
            ui.horizontal(|ui| {
                ui.label(&found.name);
                if !found.advert.pairing_open {
                    ui.label(weak("Pairing screen not open").small());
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
