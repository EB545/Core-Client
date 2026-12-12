//! Garg Rust — an experimental Minecraft 26.1.2 client written entirely in Rust.
//!
//! Joins a server (or your singleplayer world) with the launcher's account and shows the world
//! in first-person 3D using the block models and textures from your own Minecraft files.
//! Also: chat, player list, health/hunger, WASD, mining and a top-down map (M).

#![cfg_attr(windows, windows_subsystem = "windows")]

mod account;
mod assets;
mod demo;
mod mesh;
mod net;
mod palette;
mod render;
mod world_view;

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
    // 3D view
    feed: Option<Arc<render::Feed>>,
    mesher_slot: Arc<Mutex<Option<Arc<world_view::Mesher>>>>,
    assets_msg: Arc<Mutex<String>>,
    show_map: bool,
    captured: bool,
    look: (f32, f32),
    look_sent: (f32, f32),
    mining: bool,
    demo: bool,
    chat_open: bool,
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
    let demo = std::env::args().any(|a| a == "--demo");
    let assets_path = arg("--assets").map(std::path::PathBuf::from).or_else(|| {
        account::data_dir().map(|d| d.join("versions").join("26.1.2").join("26.1.2.jar"))
    });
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
        feed: None,
        mesher_slot: Arc::new(Mutex::new(None)),
        assets_msg: Arc::new(Mutex::new(String::new())),
        show_map: false,
        captured: false,
        look: (0.0, 0.0),
        look_sent: (0.0, 0.0),
        mining: false,
        demo,
        chat_open: false,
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
        Box::new(move |cc| {
            theme(&cc.egui_ctx);
            let mut app = app;
            if let Some(rs) = cc.wgpu_render_state.as_ref() {
                rs.renderer.write().callback_resources.insert(render::Resources::new(&rs.device, rs.target_format));
            }
            app.load_world_view(&cc.egui_ctx, assets_path.clone());
            if app.demo {
                let mut s = app.shared.lock();
                s.status = Status::Online("demo world".into());
                s.pos = [8.5, 78.0, 8.5];
                s.prev_pos = s.pos;
                app.look = (215.0, 18.0);
            } else if !app.server.trim().is_empty() {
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

impl App {
    /// Load block models/textures in the background and start the mesher.
    fn load_world_view(&mut self, ctx: &egui::Context, path: Option<std::path::PathBuf>) {
        let slot = self.mesher_slot.clone();
        let msg = self.assets_msg.clone();
        let shared = self.shared.clone();
        let demo = self.demo;
        let ctx = ctx.clone();
        *msg.lock() = "Loading your Minecraft textures…".into();
        std::thread::spawn(move || {
            let src = if demo {
                demo::write_demo_pack(&std::env::temp_dir())
                    .map_err(|e| e.to_string())
                    .and_then(|p| assets::Source::open(&p))
            } else {
                match &path {
                    Some(p) if p.exists() => assets::Source::open(p),
                    _ => Err("Your Minecraft 26.1.2 files aren't downloaded yet. Start Garg Rust from the GargClient launcher (it downloads them), or press M for the map.".into()),
                }
            };
            match src {
                Ok(src) => {
                    let cache = mesh::ModelCache::new(assets::Assets::new(src));
                    let mesher = world_view::Mesher::start(cache);
                    if demo {
                        *mesher.source.lock() = Some(Arc::new(demo::DemoWorld));
                    }
                    shared.lock().mesher = Some(mesher.clone());
                    *slot.lock() = Some(mesher);
                    msg.lock().clear();
                }
                Err(e) => *msg.lock() = e,
            }
            ctx.request_repaint();
        });
    }

    fn set_capture(&mut self, ctx: &egui::Context, on: bool) {
        if self.captured == on {
            return;
        }
        self.captured = on;
        ctx.send_viewport_cmd(egui::ViewportCommand::CursorGrab(if on { egui::CursorGrab::Confined } else { egui::CursorGrab::None }));
        ctx.send_viewport_cmd(egui::ViewportCommand::CursorVisible(!on));
        if !on && self.mining {
            self.mining = false;
            self.send(Command::Mine(false));
        }
    }

    fn world_3d(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let rect = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(rect, Sense::click());
        if self.feed.is_none() {
            if let Some(m) = self.mesher_slot.lock().clone() {
                self.feed = Some(Arc::new(render::Feed { meshes: m.out.clone(), atlas: m.atlas.clone() }));
            }
        }

        // Input while the mouse is captured.
        if resp.clicked() && !self.captured {
            self.set_capture(ctx, true);
        }
        if self.captured {
            let (motion, esc, pressed, released, use_click, scroll) = ctx.input(|i| {
                (
                    i.pointer.motion(),
                    i.key_pressed(egui::Key::Escape),
                    i.pointer.primary_pressed(),
                    i.pointer.primary_released(),
                    i.pointer.secondary_pressed(),
                    i.smooth_scroll_delta.y,
                )
            });
            if esc {
                self.set_capture(ctx, false);
            } else {
                if let Some(d) = motion {
                    self.look.0 = (self.look.0 + d.x * 0.15).rem_euclid(360.0);
                    self.look.1 = (self.look.1 + d.y * 0.15).clamp(-90.0, 90.0);
                }
                if pressed && !self.mining {
                    self.mining = true;
                    self.send(Command::Mine(true));
                }
                if released && self.mining {
                    self.mining = false;
                    self.send(Command::Mine(false));
                }
                if use_click {
                    self.send(Command::Use);
                }
                let cur = self.shared.lock().hotbar;
                if scroll.abs() > 20.0 {
                    let n = if scroll < 0.0 { (cur + 1) % 9 } else { (cur + 8) % 9 };
                    self.send(Command::Hotbar(n));
                }
                for (i, k) in [
                    egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4, egui::Key::Num5,
                    egui::Key::Num6, egui::Key::Num7, egui::Key::Num8, egui::Key::Num9,
                ]
                .into_iter()
                .enumerate()
                {
                    if ctx.input(|inp| inp.key_pressed(k)) {
                        self.send(Command::Hotbar(i as u8));
                    }
                }
                if self.look != self.look_sent && !self.demo {
                    self.look_sent = self.look;
                    self.send(Command::Look(self.look.0, self.look.1));
                }
            }
        }

        let s = self.shared.lock();
        if !self.captured && !self.demo {
            // Follow the server's direction when not steering ourselves.
            self.look = (s.yaw, s.pitch);
            self.look_sent = self.look;
        }
        let t = (s.pos_at.elapsed().as_secs_f64() / 0.05).clamp(0.0, 1.0);
        let lerp = |a: f64, b: f64| a + (b - a) * t;
        let eye_h = if s.sneaking { 1.27 } else { 1.62 };
        let eye = [lerp(s.prev_pos[0], s.pos[0]), lerp(s.prev_pos[1], s.pos[1]) + eye_h, lerp(s.prev_pos[2], s.pos[2])];
        let hotbar = s.hotbar;
        let (health, food) = (s.health, s.food);
        drop(s);

        let p = ui.painter_at(rect);
        if let Some(feed) = &self.feed {
            let ppp = ctx.pixels_per_point();
            let cb = render::WorldCallback {
                feed: feed.clone(),
                camera: render::Camera { eye, yaw: self.look.0, pitch: self.look.1, fov: 75.0, sky: [0.47, 0.65, 1.0] },
                size_px: [(rect.width() * ppp) as u32, (rect.height() * ppp) as u32],
            };
            p.add(eframe::egui_wgpu::Callback::new_paint_callback(rect, cb));
            ctx.request_repaint();
        } else {
            p.rect_filled(rect, CornerRadius::ZERO, Color32::from_rgb(20, 22, 30));
            let msg = self.assets_msg.lock().clone();
            p.text(rect.center(), egui::Align2::CENTER_CENTER, msg, FontId::proportional(15.0), MUTED);
        }

        // HUD: crosshair, hotbar, health/food, hint.
        let c = rect.center();
        for (a, b) in [(Vec2::new(-9.0, 0.0), Vec2::new(9.0, 0.0)), (Vec2::new(0.0, -9.0), Vec2::new(0.0, 9.0))] {
            p.line_segment([c + a, c + b], Stroke::new(3.5, Color32::from_black_alpha(140)));
            p.line_segment([c + a, c + b], Stroke::new(1.5, Color32::WHITE));
        }
        let slot = 40.0;
        let bar_w = slot * 9.0;
        let bar = Rect::from_min_size(Pos2::new(rect.center().x - bar_w / 2.0, rect.bottom() - slot - 14.0), Vec2::new(bar_w, slot));
        p.rect_filled(bar, CornerRadius::same(4), Color32::from_black_alpha(120));
        for i in 0..9 {
            let r = Rect::from_min_size(Pos2::new(bar.left() + i as f32 * slot, bar.top()), Vec2::splat(slot)).shrink(2.0);
            let on = i as u8 == hotbar;
            p.rect_stroke(r, CornerRadius::same(3), Stroke::new(if on { 2.5 } else { 1.0 }, if on { Color32::WHITE } else { Color32::from_white_alpha(70) }), egui::StrokeKind::Inside);
            p.text(r.left_top() + Vec2::new(4.0, 2.0), egui::Align2::LEFT_TOP, format!("{}", i + 1), FontId::proportional(10.0), Color32::from_white_alpha(150));
        }
        let stat = |p: &egui::Painter, x: f32, v: f32, col: Color32| {
            let r = Rect::from_min_size(Pos2::new(x, bar.top() - 14.0), Vec2::new(bar_w / 2.0 - 6.0, 7.0));
            p.rect_filled(r, CornerRadius::same(3), Color32::from_black_alpha(140));
            p.rect_filled(Rect::from_min_size(r.min, Vec2::new(r.width() * (v / 20.0).clamp(0.0, 1.0), r.height())), CornerRadius::same(3), col);
        };
        stat(&p, bar.left(), health, Color32::from_rgb(220, 60, 70));
        stat(&p, bar.center().x + 6.0, food as f32, Color32::from_rgb(214, 150, 60));
        p.text(
            rect.left_top() + Vec2::new(10.0, 8.0),
            egui::Align2::LEFT_TOP,
            format!("XYZ {:.1} / {:.1} / {:.1}", eye[0], eye[1] - eye_h, eye[2]),
            FontId::monospace(12.0),
            Color32::WHITE,
        );
        if !self.captured {
            let hint = Rect::from_center_size(Pos2::new(rect.center().x, rect.top() + 40.0), Vec2::new(430.0, 32.0));
            p.rect_filled(hint, CornerRadius::same(6), Color32::from_black_alpha(160));
            p.text(hint.center(), egui::Align2::CENTER_CENTER, "Click to play  ·  Esc frees the mouse  ·  M shows the map", FontId::proportional(13.0), Color32::WHITE);
        }
    }
}

impl App {
    /// Chat, player list and connection controls drawn over the 3D view.
    fn overlays(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, full: Rect) {
        // Open chat with Enter or "/".
        if !self.chat_open && !ctx.egui_wants_keyboard_input() {
            let (enter, slash) = ctx.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Slash)));
            if enter || slash {
                self.chat_open = true;
                if slash {
                    self.chat_input = "/".into();
                }
                self.set_capture(ctx, false);
            }
        }

        // Chat lines (recent ones fade out unless chat is open).
        let s = self.shared.lock();
        let lines: Vec<(String, f32)> = s
            .chat
            .iter()
            .zip(s.chat_times.iter())
            .rev()
            .take(if self.chat_open { 14 } else { 8 })
            .map(|(l, t)| {
                let age = t.elapsed().as_secs_f32();
                let a = if self.chat_open { 1.0 } else { (1.0 - (age - 8.0) / 2.0).clamp(0.0, 1.0) };
                (l.clone(), a)
            })
            .filter(|(_, a)| *a > 0.0)
            .collect();
        let players = s.players.clone();
        let status = s.status.clone();
        drop(s);
        let chat_w = (full.width() * 0.45).clamp(320.0, 620.0);
        let mut y = full.bottom() - 120.0;
        let p = ui.painter_at(full);
        for (line, a) in &lines {
            let galley = p.layout(line.clone(), FontId::proportional(14.0), Color32::WHITE, chat_w - 16.0);
            let h = galley.size().y + 6.0;
            y -= h;
            let r = Rect::from_min_size(Pos2::new(full.left() + 10.0, y), Vec2::new(chat_w, h));
            p.rect_filled(r, CornerRadius::ZERO, Color32::from_black_alpha((110.0 * a) as u8));
            let col = if line.starts_with('»') { ACCENT } else { Color32::WHITE };
            p.galley(r.min + Vec2::new(8.0, 3.0), galley, col.gamma_multiply(*a));
        }
        if !lines.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }

        // Chat input
        if self.chat_open {
            let r = Rect::from_min_size(Pos2::new(full.left() + 10.0, full.bottom() - 112.0), Vec2::new(full.width() - 20.0, 30.0));
            let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(r));
            egui::Frame::new().fill(Color32::from_black_alpha(170)).inner_margin(Margin::symmetric(8, 4)).show(&mut cui, |ui| {
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.chat_input)
                        .hint_text("Type a message or /command, Enter to send, Esc to close")
                        .frame(egui::Frame::NONE)
                        .desired_width(f32::INFINITY),
                );
                edit.request_focus();
                let (enter, esc) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
                if enter {
                    let text = std::mem::take(&mut self.chat_input);
                    if !text.trim().is_empty() && text.trim() != "/" {
                        self.send(Command::Chat(text.trim().to_string()));
                    }
                    self.chat_open = false;
                } else if esc {
                    self.chat_input.clear();
                    self.chat_open = false;
                }
            });
        }

        // Player list while Tab is held
        if ctx.input(|i| i.key_down(egui::Key::Tab)) && !self.chat_open {
            let w = 320.0;
            let h = 34.0 + players.len().min(20) as f32 * 22.0;
            let r = Rect::from_min_size(Pos2::new(full.center().x - w / 2.0, full.top() + 60.0), Vec2::new(w, h));
            p.rect_filled(r, CornerRadius::same(6), Color32::from_black_alpha(170));
            p.text(r.center_top() + Vec2::new(0.0, 10.0), egui::Align2::CENTER_TOP, format!("Players ({})", players.len()), FontId::proportional(14.0), Color32::WHITE);
            for (i, (name, ping)) in players.iter().take(20).enumerate() {
                let yy = r.top() + 34.0 + i as f32 * 22.0;
                p.text(Pos2::new(r.left() + 14.0, yy), egui::Align2::LEFT_TOP, name, FontId::proportional(13.5), Color32::WHITE);
                let c = if *ping < 80 { GOOD } else if *ping < 200 { ACCENT } else { BAD };
                p.text(Pos2::new(r.right() - 14.0, yy), egui::Align2::RIGHT_TOP, format!("{ping} ms"), FontId::proportional(12.0), c);
            }
        }

        // Connection controls when the mouse is free
        if !self.captured && !self.chat_open {
            let r = Rect::from_min_size(Pos2::new(full.right() - 330.0, full.top() + 10.0), Vec2::new(320.0, 34.0));
            let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::right_to_left(egui::Align::Center)));
            egui::Frame::new().fill(Color32::from_black_alpha(160)).corner_radius(CornerRadius::same(6)).inner_margin(Margin::symmetric(8, 4)).show(&mut bui, |ui| {
                ui.horizontal(|ui| {
                    let label = match &status {
                        Status::Online(_) if self.world.is_some() => format!("{} · singleplayer", self.world.clone().unwrap_or_default()),
                        Status::Online(a) => a.clone(),
                        _ => String::new(),
                    };
                    ui.label(RichText::new(format!("● {label}")).color(GOOD).size(12.5));
                    if ui.small_button("Map").clicked() {
                        self.show_map = true;
                    }
                    let leave = if self.world.is_some() { "Save & quit" } else { "Disconnect" };
                    if ui.small_button(leave).clicked() {
                        if self.world.is_some() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        } else {
                            self.send(Command::Disconnect);
                        }
                    }
                });
            });
        }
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

        // Playing: the world fills the window, like the real game.
        if online && !self.show_map {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(Color32::BLACK)).show(ui, |ui| {
                if ctx.input(|i| i.key_pressed(egui::Key::M)) && !ctx.egui_wants_keyboard_input() {
                    self.show_map = true;
                    self.set_capture(&ctx, false);
                }
                let full = ui.max_rect();
                self.world_3d(ui, &ctx);
                self.overlays(ui, &ctx, full);
            });
            return;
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
                if busy && self.show_map && ui.button("Back to 3D (M)").clicked() {
                    self.show_map = false;
                }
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
            ui.label(RichText::new("Click the view to play · Mouse look · WASD walk · Space jump · Shift sneak · Left click mine · Right click use · 1-9 hotbar · M map · Enter chat").size(11.0).color(MUTED));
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
            if ctx.input(|i| i.key_pressed(egui::Key::M)) && !ctx.egui_wants_keyboard_input() {
                self.show_map = !self.show_map;
                self.set_capture(&ctx, false);
            }
            let online_now = matches!(self.shared.lock().status, Status::Online(_));
            if online_now && !self.show_map {
                self.world_3d(ui, &ctx);
                return;
            }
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
