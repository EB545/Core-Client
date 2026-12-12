//! Garg Rust — an experimental Minecraft 26.1.2 client written entirely in Rust.
//!
//! Stage 1: join a server with the launcher's account, chat, see players, health and hunger,
//! walk around with WASD, and see the world as a live top-down map.

#![cfg_attr(windows, windows_subsystem = "windows")]

mod account;
mod net;
mod palette;

use std::sync::Arc;

use azalea::physics::local_player::WalkDirection;
use eframe::egui::{self, Color32, CornerRadius, FontId, Margin, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use parking_lot::Mutex;

use net::{Command, Shared, SharedRef, Status, MAP_RADIUS, MAP_SIZE};

const BG: Color32 = Color32::from_rgb(11, 12, 18);
const PANEL: Color32 = Color32::from_rgb(16, 17, 26);
const CARD: Color32 = Color32::from_rgb(22, 24, 36);
const BORDER: Color32 = Color32::from_rgb(38, 41, 60);
const TEXT: Color32 = Color32::from_rgb(232, 234, 245);
const MUTED: Color32 = Color32::from_rgb(140, 145, 170);
const ACCENT: Color32 = Color32::from_rgb(255, 106, 61);
const GOOD: Color32 = Color32::from_rgb(80, 220, 150);
const BAD: Color32 = Color32::from_rgb(255, 95, 95);

struct App {
    shared: SharedRef,
    server: String,
    account_uuid: Option<String>,
    account_label: String,
    /// Set when started by the launcher for a singleplayer world.
    world: Option<String>,
    chat_input: String,
    last_walk: WalkDirection,
    jumping: bool,
    sneaking: bool,
    error: Option<String>,
}

fn arg(name: &str) -> Option<String> {
    let mut it = std::env::args();
    while let Some(a) = it.next() {
        if a == name {
            return it.next();
        }
        if let Some(v) = a.strip_prefix(&format!("{name}=")) {
            return Some(v.to_string());
        }
    }
    None
}

fn main() -> eframe::Result<()> {
    let server = arg("--server").unwrap_or_default();
    let account_uuid = arg("--account");
    let world = arg("--singleplayer");
    let account_label = match account::load(account_uuid.as_deref()) {
        Ok(a) => format!("{}{}", a.name, if a.offline { " (offline)" } else { "" }),
        Err(_) => "no account".into(),
    };
    let app = App {
        shared: Arc::new(Mutex::new(Shared::default())),
        server,
        account_uuid,
        account_label,
        world,
        chat_input: String::new(),
        last_walk: WalkDirection::None,
        jumping: false,
        sneaking: false,
        error: None,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 700.0])
            .with_min_inner_size([860.0, 560.0])
            .with_title("Garg Rust")
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default()),
        ..Default::default()
    };
    eframe::run_native(
        "Garg Rust",
        options,
        Box::new(|cc| {
            theme(&cc.egui_ctx);
            let mut app = app;
            if !app.server.trim().is_empty() {
                app.connect(&cc.egui_ctx);
            }
            Ok(Box::new(app))
        }),
    )
}

fn theme(ctx: &egui::Context) {
    let mut style = (*ctx.global_style()).clone();
    style.visuals = egui::Visuals::dark();
    let v = &mut style.visuals;
    v.panel_fill = BG;
    v.extreme_bg_color = Color32::from_rgb(14, 15, 23);
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = ACCENT.gamma_multiply(0.55);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
        w.corner_radius = CornerRadius::same(8);
    }
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(30, 33, 48);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(40, 44, 64);
    v.widgets.active.weak_bg_fill = ACCENT;
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    ctx.set_global_style(style);
}

fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(14))
}

fn bar(ui: &mut egui::Ui, label: &str, value: f32, max: f32, color: Color32) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(MUTED).size(12.0));
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width() - 40.0, 10.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(5), Color32::from_rgb(40, 43, 60));
        let f = (value / max).clamp(0.0, 1.0);
        p.rect_filled(Rect::from_min_size(rect.min, Vec2::new(rect.width() * f, rect.height())), CornerRadius::same(5), color);
        ui.label(RichText::new(format!("{value:.0}")).strong());
    });
}

impl App {
    fn connect(&mut self, ctx: &egui::Context) {
        self.error = None;
        let addr = self.server.trim().to_string();
        if addr.is_empty() {
            self.error = Some("Type a server address first.".into());
            return;
        }
        let acc = match account::load(self.account_uuid.as_deref()).and_then(|a| account::to_azalea(&a)) {
            Ok(a) => a,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        let ctx = ctx.clone();
        net::connect(self.shared.clone(), acc, addr, move || ctx.request_repaint());
    }

    fn send(&self, c: Command) {
        self.shared.lock().cmds.push_back(c);
    }

    /// Keyboard movement, only while the chat box isn't being typed in.
    fn controls(&mut self, ctx: &egui::Context, online: bool) {
        if !online || ctx.egui_wants_keyboard_input() {
            if self.last_walk != WalkDirection::None && online {
                self.last_walk = WalkDirection::None;
                self.send(Command::Walk(WalkDirection::None));
            }
            return;
        }
        let (w, a, s, d, space, shift, q, e) = ctx.input(|i| {
            (
                i.key_down(egui::Key::W),
                i.key_down(egui::Key::A),
                i.key_down(egui::Key::S),
                i.key_down(egui::Key::D),
                i.key_down(egui::Key::Space),
                i.modifiers.shift,
                i.key_pressed(egui::Key::Q),
                i.key_pressed(egui::Key::E),
            )
        });
        let f = w as i8 - s as i8;
        let r = d as i8 - a as i8;
        let dir = match (f, r) {
            (1, 0) => WalkDirection::Forward,
            (-1, 0) => WalkDirection::Backward,
            (0, 1) => WalkDirection::Right,
            (0, -1) => WalkDirection::Left,
            (1, 1) => WalkDirection::ForwardRight,
            (1, -1) => WalkDirection::ForwardLeft,
            (-1, 1) => WalkDirection::BackwardRight,
            (-1, -1) => WalkDirection::BackwardLeft,
            _ => WalkDirection::None,
        };
        if dir != self.last_walk {
            self.last_walk = dir;
            self.send(Command::Walk(dir));
        }
        if space != self.jumping {
            self.jumping = space;
            self.send(Command::Jump(space));
        }
        if shift != self.sneaking {
            self.sneaking = shift;
            self.send(Command::Sneak(shift));
        }
        if q {
            self.send(Command::Turn(-22.5));
        }
        if e {
            self.send(Command::Turn(22.5));
        }
    }

    fn map(&self, ui: &mut egui::Ui, s: &Shared) {
        let avail = ui.available_size();
        let side = avail.x.min(avail.y).max(200.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
        let p = ui.painter().with_clip_rect(rect);
        p.rect_filled(rect, CornerRadius::same(12), Color32::from_rgb(8, 9, 14));
        let cell = side / MAP_SIZE as f32;
        for (i, c) in s.map.iter().enumerate() {
            if !c.known {
                continue;
            }
            let (gx, gz) = ((i % MAP_SIZE) as f32, (i / MAP_SIZE) as f32);
            let shade = (1.0 + c.dy as f32 * 0.025).clamp(0.55, 1.35);
            let col = Color32::from_rgb(
                (c.color[0] as f32 * shade).min(255.0) as u8,
                (c.color[1] as f32 * shade).min(255.0) as u8,
                (c.color[2] as f32 * shade).min(255.0) as u8,
            );
            let min = Pos2::new(rect.left() + gx * cell, rect.top() + gz * cell);
            p.rect_filled(Rect::from_min_size(min, Vec2::splat(cell + 0.6)), CornerRadius::ZERO, col);
        }
        // Player marker: the map refreshes twice a second, the marker every frame.
        let off_x = (s.pos[0] - (s.map_center.0 as f64 + 0.5)) as f32;
        let off_z = (s.pos[2] - (s.map_center.1 as f64 + 0.5)) as f32;
        let c = Pos2::new(
            rect.left() + (MAP_RADIUS as f32 + 0.5 + off_x) * cell,
            rect.top() + (MAP_RADIUS as f32 + 0.5 + off_z) * cell,
        );
        let yaw = s.yaw.to_radians();
        let fwd = Vec2::new(-yaw.sin(), yaw.cos());
        let side_v = Vec2::new(-fwd.y, fwd.x);
        let tip = c + fwd * cell * 2.6;
        let l = c - fwd * cell * 1.4 + side_v * cell * 1.5;
        let r = c - fwd * cell * 1.4 - side_v * cell * 1.5;
        p.add(egui::Shape::convex_polygon(vec![tip, l, r], Color32::WHITE, Stroke::new(1.5, Color32::BLACK)));
        p.rect_stroke(rect, CornerRadius::same(12), Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
        p.text(rect.left_top() + Vec2::new(10.0, 8.0), egui::Align2::LEFT_TOP, "N ↑", FontId::proportional(12.0), MUTED);
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let online = matches!(self.shared.lock().status, Status::Online(_));
        self.controls(&ctx, online);
        if online {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }

        // Top bar
        egui::Panel::top("top").frame(egui::Frame::new().fill(PANEL).inner_margin(Margin::symmetric(16, 10))).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("GARG").size(18.0).strong());
                ui.label(RichText::new("RUST").size(18.0).strong().color(ACCENT));
                ui.label(RichText::new("experimental").size(11.0).color(MUTED));
                ui.add_space(16.0);
                let status = self.shared.lock().status.clone();
                let busy = matches!(status, Status::Connecting(_) | Status::Online(_));
                if let Some(world) = &self.world {
                    ui.label(RichText::new(format!("Singleplayer · {world}")).strong());
                    if !busy && ui.button("Rejoin").clicked() {
                        self.connect(&ctx);
                    }
                } else {
                    ui.add_enabled(
                        !busy,
                        egui::TextEdit::singleline(&mut self.server).hint_text("server address").desired_width(240.0),
                    );
                    if busy {
                        if ui.button("Disconnect").clicked() {
                            self.send(Command::Disconnect);
                        }
                    } else if ui.button("Connect").clicked() {
                        self.connect(&ctx);
                    }
                }
                let single = self.world.is_some();
                let (txt, col) = match &status {
                    Status::Idle => ("Not connected".to_string(), MUTED),
                    Status::Connecting(_) if single => ("Joining your world…".to_string(), ACCENT),
                    Status::Online(_) if single => ("● Playing — close this window to save and quit".to_string(), GOOD),
                    Status::Connecting(a) => (format!("Connecting to {a}…"), ACCENT),
                    Status::Online(a) => (format!("● Online on {a}"), GOOD),
                    Status::Disconnected(why) => (format!("Disconnected: {why}"), BAD),
                };
                ui.label(RichText::new(txt).color(col));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(&self.account_label).color(MUTED));
                });
            });
            if let Some(e) = &self.error {
                ui.label(RichText::new(e).color(BAD));
            }
        });

        // Right: stats + players
        egui::Panel::right("side").exact_size(280.0).frame(egui::Frame::new().fill(PANEL).inner_margin(Margin::same(14))).show(ui, |ui| {
            let s = self.shared.lock();
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("YOU").size(11.0).strong().color(MUTED));
                bar(ui, "Health", s.health, 20.0, Color32::from_rgb(230, 70, 80));
                bar(ui, "Food  ", s.food as f32, 20.0, Color32::from_rgb(220, 150, 60));
                ui.label(RichText::new(format!("X {:.1}   Y {:.1}   Z {:.1}", s.pos[0], s.pos[1], s.pos[2])).monospace());
                let facing = ["South", "West", "North", "East"][(((s.yaw.rem_euclid(360.0) + 45.0) / 90.0) as usize) % 4];
                ui.label(RichText::new(format!("Facing {facing}")).color(MUTED));
            });
            ui.add_space(4.0);
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(format!("PLAYERS ({})", s.players.len())).size(11.0).strong().color(MUTED));
                egui::ScrollArea::vertical().max_height(ui.available_height() - 90.0).show(ui, |ui| {
                    for (name, ping) in &s.players {
                        ui.horizontal(|ui| {
                            ui.label(name);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let c = if *ping < 80 { GOOD } else if *ping < 200 { ACCENT } else { BAD };
                                ui.label(RichText::new(format!("{ping} ms")).size(11.0).color(c));
                            });
                        });
                    }
                });
            });
            ui.add_space(4.0);
            ui.label(RichText::new("WASD walk · Space jump · Shift sneak · Q/E turn · Enter chat · /commands work").size(11.0).color(MUTED));
        });

        // Bottom: chat
        egui::Panel::bottom("chat").exact_size(210.0).frame(egui::Frame::new().fill(PANEL).inner_margin(Margin::same(14))).show(ui, |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgb(8, 9, 14))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical().stick_to_bottom(true).max_height(130.0).auto_shrink([false, false]).show(ui, |ui| {
                        for l in &self.shared.lock().chat {
                            let c = if l.starts_with('»') { ACCENT } else { TEXT };
                            ui.label(RichText::new(l).color(c));
                        }
                    });
                });
            ui.horizontal(|ui| {
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.chat_input)
                        .hint_text("Press Enter to chat")
                        .desired_width(ui.available_width() - 80.0),
                );
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                if enter && !edit.has_focus() && !edit.lost_focus() {
                    edit.request_focus();
                }
                let send = (edit.lost_focus() && enter) || ui.button("Send").clicked();
                if send && !self.chat_input.trim().is_empty() {
                    let text = std::mem::take(&mut self.chat_input);
                    if online {
                        self.send(Command::Chat(text.trim().to_string()));
                    }
                }
            });
        });

        // Center: map
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(Margin::same(16))).show(ui, |ui| {
            let s = self.shared.lock();
            ui.vertical_centered(|ui| {
                if matches!(s.status, Status::Online(_)) {
                    self.map(ui, &s);
                } else {
                    ui.add_space(ui.available_height() / 3.0);
                    ui.label(RichText::new("Garg Rust").size(30.0).strong());
                    ui.label(RichText::new("A Minecraft 26.1.2 client written in Rust. Connect to a server to see the world map.").color(MUTED));
                }
            });
        });
    }
}
