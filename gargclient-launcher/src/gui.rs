//! The launcher window: a dark sidebar layout with a home screen, mods, settings and log.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use anyhow::Result;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Margin, Pos2, Rect, RichText, Sense, Stroke, Vec2,
};

use crate::auth::{self, AccountStore};
use crate::config::Config;
use crate::paths::Paths;
use crate::progress::{Event, Reporter};
use crate::server::{self, WorldInfo};
use crate::{launch, net, sysinfo, updater};

// ---------- palette ----------

const BG: Color32 = Color32::from_rgb(11, 12, 18);
const SIDEBAR: Color32 = Color32::from_rgb(16, 17, 26);
const CARD: Color32 = Color32::from_rgb(22, 24, 36);
const CARD_HOVER: Color32 = Color32::from_rgb(30, 33, 48);
const BORDER: Color32 = Color32::from_rgb(38, 41, 60);
const TEXT: Color32 = Color32::from_rgb(232, 234, 245);
const MUTED: Color32 = Color32::from_rgb(140, 145, 170);
const ACCENT: Color32 = Color32::from_rgb(255, 106, 61); // ember orange
const ACCENT_HOT: Color32 = Color32::from_rgb(255, 140, 90);
const ACCENT_2: Color32 = Color32::from_rgb(255, 61, 127); // magenta
const GOOD: Color32 = Color32::from_rgb(80, 220, 150);
const BAD: Color32 = Color32::from_rgb(255, 95, 95);

/// Mods offered as one-click toggles (Modrinth slugs).
const RECOMMENDED: &[(&str, &str, &str)] = &[
    ("sodium", "Sodium", "Much faster rendering, big FPS boost"),
    ("lithium", "Lithium", "Faster game logic and physics"),
    ("ferrite-core", "FerriteCore", "Uses less memory"),
    ("entityculling", "Entity Culling", "Skips drawing hidden mobs and chests"),
    ("modmenu", "Mod Menu", "Mod list and settings in the title screen"),
];

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Home,
    Mods,
    Settings,
    Accounts,
    Log,
}

#[derive(Clone)]
enum Update {
    Idle,
    Checking,
    UpToDate,
    Available(String),
    Installing(String),
    Installed(String),
    Failed(String),
}

enum UpdMsg {
    State(Update),
    News { title: String, notes: String },
}

enum Msg {
    Event(Event),
    LoggedIn(Result<auth::Account, String>),
    Finished(Result<String, String>),
}

struct App {
    paths: Paths,
    cfg: Config,
    store: AccountStore,
    page: Page,
    rx: Option<Receiver<Msg>>,
    busy: bool,
    stage: String,
    progress: Option<(u64, u64)>,
    log: VecDeque<String>,
    device_code: Option<(String, String)>,
    offline_name: String,
    new_mod_slug: String,
    new_local_mod: String,
    error: Option<String>,
    dirty: bool,
    update: Update,
    upd_rx: Option<Receiver<UpdMsg>>,
    running: bool,
    stop: Arc<AtomicBool>,
    news: Option<(String, String)>,
    total_mb: Option<u64>,
    worlds: Vec<WorldInfo>,
    new_world: Option<WorldInfo>,
}

pub fn run(paths: Paths, cfg: Config) -> Result<()> {
    let store = AccountStore::load(&paths).unwrap_or_default();
    let mut page = if store.accounts.is_empty() { Page::Accounts } else { Page::Home };
    // Handy for screenshots/testing: GARGCLIENT_PAGE=mods|settings|accounts|log
    match std::env::var("GARGCLIENT_PAGE").as_deref() {
        Ok("mods") => page = Page::Mods,
        Ok("settings") => page = Page::Settings,
        Ok("accounts") => page = Page::Accounts,
        Ok("log") => page = Page::Log,
        _ => {}
    }
    let app = App {
        paths,
        cfg,
        store,
        page,
        rx: None,
        busy: false,
        stage: "Ready to play".into(),
        progress: None,
        log: VecDeque::new(),
        device_code: None,
        offline_name: String::new(),
        new_mod_slug: String::new(),
        new_local_mod: String::new(),
        error: None,
        dirty: false,
        update: Update::Idle,
        upd_rx: None,
        running: false,
        stop: Arc::new(AtomicBool::new(false)),
        news: None,
        total_mb: sysinfo::total_memory_mb(),
        worlds: vec![],
        new_world: None,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1000.0, 640.0])
            .with_min_inner_size([820.0, 540.0])
            .with_title("GargClient")
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
                    .unwrap_or_default(),
            ),
        ..Default::default()
    };
    eframe::run_native(
        "GargClient",
        options,
        Box::new(|cc| {
            apply_theme(&cc.egui_ctx);
            let mut app = app;
            app.worlds = server::list_worlds(&app.paths);
            if !app.cfg.update_repo.trim().is_empty() {
                let install = app.cfg.auto_update;
                app.check_updates(&cc.egui_ctx, install);
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("window error: {e}"))
}

fn apply_theme(ctx: &egui::Context) {
    let mut style = (*ctx.global_style()).clone();
    use egui::{FontFamily::Proportional, TextStyle};
    style.text_styles = [
        (TextStyle::Heading, FontId::new(26.0, Proportional)),
        (TextStyle::Body, FontId::new(14.5, Proportional)),
        (TextStyle::Button, FontId::new(14.5, Proportional)),
        (TextStyle::Small, FontId::new(11.5, Proportional)),
        (TextStyle::Monospace, FontId::new(12.5, egui::FontFamily::Monospace)),
    ]
    .into();
    style.spacing.item_spacing = Vec2::new(10.0, 10.0);
    style.spacing.button_padding = Vec2::new(14.0, 8.0);
    style.spacing.slider_width = 260.0;
    style.spacing.interact_size.y = 30.0;

    let v = &mut style.visuals;
    *v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = Color32::from_rgb(14, 15, 23);
    v.faint_bg_color = CARD;
    v.hyperlink_color = ACCENT_HOT;
    v.selection.bg_fill = ACCENT.gamma_multiply(0.55);
    v.selection.stroke = Stroke::new(1.0, TEXT);
    v.override_text_color = Some(TEXT);
    let r = CornerRadius::same(10);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = r;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.inactive.weak_bg_fill = CARD_HOVER;
    v.widgets.inactive.bg_fill = Color32::from_rgb(44, 48, 68);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(40, 44, 64);
    v.widgets.hovered.bg_fill = ACCENT_HOT;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT.gamma_multiply(0.7));
    v.widgets.active.weak_bg_fill = ACCENT;
    v.widgets.active.bg_fill = ACCENT;
    ctx.set_global_style(style);
}

// ---------- small drawing helpers ----------

fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(18))
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// A rectangle with a four-corner color gradient.
fn gradient_rect(p: &egui::Painter, r: Rect, tl: Color32, tr: Color32, bl: Color32, br: Color32) {
    let mut m = egui::Mesh::default();
    m.colored_vertex(r.left_top(), tl);
    m.colored_vertex(r.right_top(), tr);
    m.colored_vertex(r.left_bottom(), bl);
    m.colored_vertex(r.right_bottom(), br);
    m.add_triangle(0, 1, 2);
    m.add_triangle(1, 3, 2);
    p.add(egui::Shape::mesh(m));
}

/// A rounded rectangle filled with a four-corner gradient (fan-triangulated, so corners stay round).
fn gradient_rounded(p: &egui::Painter, r: Rect, radius: f32, tl: Color32, tr: Color32, bl: Color32, br: Color32) {
    let radius = radius.min(r.width() / 2.0).min(r.height() / 2.0);
    let color_at = |pos: Pos2| {
        let tx = ((pos.x - r.left()) / r.width()).clamp(0.0, 1.0);
        let ty = ((pos.y - r.top()) / r.height()).clamp(0.0, 1.0);
        lerp_color(lerp_color(tl, tr, tx), lerp_color(bl, br, tx), ty)
    };
    let corners = [
        (Pos2::new(r.right() - radius, r.bottom() - radius), 0.0f32),
        (Pos2::new(r.left() + radius, r.bottom() - radius), 90.0),
        (Pos2::new(r.left() + radius, r.top() + radius), 180.0),
        (Pos2::new(r.right() - radius, r.top() + radius), 270.0),
    ];
    let mut m = egui::Mesh::default();
    let c = r.center();
    m.colored_vertex(c, color_at(c));
    const STEPS: usize = 10;
    for (center, start) in corners {
        for i in 0..=STEPS {
            let a = (start + 90.0 * i as f32 / STEPS as f32).to_radians();
            let pt = Pos2::new(center.x + radius * a.cos(), center.y + radius * a.sin());
            m.colored_vertex(pt, color_at(pt));
        }
    }
    let n = m.vertices.len() as u32;
    for i in 1..n {
        let j = if i + 1 < n { i + 1 } else { 1 };
        m.add_triangle(0, i, j);
    }
    p.add(egui::Shape::mesh(m));
}

/// A wide gradient button. Returns true when clicked.
fn big_button(ui: &mut egui::Ui, label: &str, size: Vec2, enabled: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let hover = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    let rect = if pressed { rect.shrink(1.5) } else { rect };
    if enabled {
        // soft glow
        for i in 1..=4 {
            let g = rect.expand(i as f32 * 3.0);
            p.rect_filled(g, CornerRadius::same(14 + i * 3), ACCENT.gamma_multiply(if hover { 0.07 } else { 0.04 }));
        }
        let (a, b) = if hover { (ACCENT_HOT, ACCENT_2) } else { (ACCENT, lerp_color(ACCENT, ACCENT_2, 0.75)) };
        // clip the gradient mesh into a rounded shape by drawing it slightly inset under a rounded fill
        gradient_rounded(p, rect, 14.0, a, b, a, b);
    } else {
        p.rect_filled(rect, CornerRadius::same(14), Color32::from_rgb(48, 50, 66));
    }
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(22.0),
        if enabled { Color32::WHITE } else { MUTED },
    );
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    } else {
        false
    }
}

/// iOS-style switch.
fn switch(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let size = Vec2::new(40.0, 22.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(11), lerp_color(Color32::from_rgb(52, 56, 78), ACCENT, t));
    let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, t);
    p.circle_filled(Pos2::new(x, rect.center().y), 8.0, Color32::WHITE);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn progress_bar(ui: &mut egui::Ui, frac: Option<f32>, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 6.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(3), Color32::from_rgb(40, 43, 60));
    let frac = match frac {
        Some(f) => f.clamp(0.0, 1.0),
        None => {
            // indeterminate: a moving segment
            let t = (ui.input(|i| i.time) as f32 * 0.8).fract();
            let seg = Rect::from_min_size(
                Pos2::new(rect.left() + (rect.width() * 1.3) * t - rect.width() * 0.3, rect.top()),
                Vec2::new(rect.width() * 0.3, rect.height()),
            )
            .intersect(rect);
            p.rect_filled(seg, CornerRadius::same(3), ACCENT);
            ui.ctx().request_repaint();
            return;
        }
    };
    let fill = Rect::from_min_size(rect.min, Vec2::new(rect.width() * frac, rect.height()));
    gradient_rect(p, fill, ACCENT, ACCENT_2, ACCENT, ACCENT_2);
}

fn avatar(ui: &mut egui::Ui, name: &str, radius: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(radius * 2.0), Sense::hover());
    let hue = name.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32)) % 360;
    let color: Color32 = egui::ecolor::Hsva::new(hue as f32 / 360.0, 0.55, 0.75, 1.0).into();
    let p = ui.painter();
    p.circle_filled(rect.center(), radius, color);
    let initial = name.chars().next().unwrap_or('?').to_ascii_uppercase().to_string();
    p.text(rect.center(), Align2::CENTER_CENTER, initial, FontId::proportional(radius), Color32::WHITE);
}

fn section_title(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).size(26.0).strong());
    ui.label(RichText::new(subtitle).color(MUTED));
    ui.add_space(8.0);
}

// ---------- app ----------

impl App {
    fn reporter(&self, ctx: &egui::Context, tx: std::sync::mpsc::Sender<Msg>) -> Reporter {
        let ctx = ctx.clone();
        Arc::new(move |e| {
            let _ = tx.send(Msg::Event(e));
            ctx.request_repaint();
        })
    }

    fn save(&mut self) {
        if let Err(e) = self.cfg.save(&self.paths) {
            self.error = Some(e.to_string());
        }
        self.dirty = false;
    }

    /// Check GitHub for a newer launcher. With `install`, download it, swap the exe and restart.
    fn check_updates(&mut self, ctx: &egui::Context, install: bool) {
        if matches!(self.update, Update::Checking | Update::Installing(_)) {
            return;
        }
        let repo = self.cfg.update_repo.clone();
        let (tx, rx) = channel();
        self.upd_rx = Some(rx);
        self.update = Update::Checking;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let send = |u: Update| {
                let _ = tx.send(UpdMsg::State(u));
                ctx.request_repaint();
            };
            let http = match net::client() {
                Ok(h) => h,
                Err(e) => return send(Update::Failed(e.to_string())),
            };
            let rel = match updater::latest(&http, &repo) {
                Ok(r) => r,
                Err(e) => return send(Update::Failed(format!("{e:#}"))),
            };
            let _ = tx.send(UpdMsg::News { title: rel.title.clone(), notes: rel.notes.clone() });
            if !updater::is_newer(&rel.version, updater::CURRENT) {
                return send(Update::UpToDate);
            }
            if !install || !cfg!(windows) {
                return send(Update::Available(rel.version));
            }
            send(Update::Installing(rel.version.clone()));
            match updater::install_launcher(&http, &rel) {
                Ok(()) => send(Update::Installed(rel.version)),
                Err(e) => send(Update::Failed(format!("{e:#}"))),
            }
        });
    }

    fn drain_updates(&mut self) {
        let Some(rx) = &self.upd_rx else { return };
        while let Ok(m) = rx.try_recv() {
            match m {
                UpdMsg::State(u) => self.update = u,
                UpdMsg::News { title, notes } => self.news = Some((title, notes)),
            }
        }
        if let Update::Installed(_) = self.update {
            // Give the banner one frame, then restart into the new version.
            if !self.busy {
                updater::restart();
            }
        }
    }

    fn start_login(&mut self, ctx: &egui::Context) {
        let Some(client_id) = self.cfg.client_id() else {
            self.error = Some(
                "Microsoft sign-in needs an Azure client id. Add it under Settings (see README), \
                 or use an offline account."
                    .into(),
            );
            return;
        };
        let (tx, rx) = channel();
        let report = self.reporter(ctx, tx.clone());
        let ctx2 = ctx.clone();
        self.rx = Some(rx);
        self.busy = true;
        self.error = None;
        self.stage = "Waiting for Microsoft sign-in…".into();
        std::thread::spawn(move || {
            let res = net::client()
                .and_then(|http| auth::login_microsoft(&http, &client_id, &report))
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(Msg::LoggedIn(res));
            ctx2.request_repaint();
        });
    }

    fn start_play(&mut self, ctx: &egui::Context, launch_game: bool) {
        let Some(acc) = self.store.selected().cloned() else {
            self.error = Some("Add an account first.".into());
            self.page = Page::Accounts;
            return;
        };
        self.save();
        let (tx, rx) = channel();
        let report = self.reporter(ctx, tx.clone());
        let (paths, cfg) = (self.paths.clone(), self.cfg.clone());
        let ctx2 = ctx.clone();
        let stop = self.stop.clone();
        stop.store(false, Ordering::Relaxed);
        self.rx = Some(rx);
        self.busy = true;
        self.error = None;
        self.log.clear();
        self.stage = "Starting…".into();
        std::thread::spawn(move || {
            let res = (|| -> anyhow::Result<String> {
                let http = net::client()?;
                let acc = auth::ensure_fresh(&http, cfg.client_id().as_deref(), &acc)?;
                let mut store = AccountStore::load(&paths).unwrap_or_default();
                store.upsert(acc.clone());
                store.save(&paths)?;
                if cfg.is_rust() && launch_game {
                    return launch::run_rust(&paths, &cfg, &acc, &report, &stop);
                }
                let prepared = launch::prepare(&paths, &cfg, &report)?;
                if !launch_game {
                    return Ok("Everything is installed".into());
                }
                let code = launch::run(&prepared, &cfg, &paths, &acc, &report, &stop)?;
                Ok(if code == 0 {
                    "Ready to play".into()
                } else {
                    format!("Game exited with code {code} — check the log")
                })
            })()
            .map_err(|e| format!("{e:#}"));
            let _ = tx.send(Msg::Finished(res));
            ctx2.request_repaint();
        });
    }

    fn drain(&mut self) {
        let Some(rx) = &self.rx else { return };
        let mut done = false;
        while let Ok(msg) = rx.try_recv() {
            match msg {
                Msg::Event(Event::Stage(s)) => {
                    self.stage = s;
                    self.progress = None;
                }
                Msg::Event(Event::Progress { done, total }) => self.progress = Some((done, total)),
                Msg::Event(Event::Running(r)) => self.running = r,
                Msg::Event(Event::Log(l)) => {
                    self.log.push_back(l);
                    while self.log.len() > 3000 {
                        self.log.pop_front();
                    }
                }
                Msg::Event(Event::DeviceCode { url, code }) => {
                    let _ = open::that(&url);
                    self.device_code = Some((url, code));
                    self.page = Page::Accounts;
                }
                Msg::LoggedIn(res) => {
                    self.device_code = None;
                    match res {
                        Ok(acc) => {
                            self.stage = format!("Signed in as {}", acc.name);
                            self.store.upsert(acc);
                            let _ = self.store.save(&self.paths);
                            self.page = Page::Home;
                        }
                        Err(e) => {
                            self.stage = "Ready to play".into();
                            self.error = Some(e);
                        }
                    }
                    done = true;
                }
                Msg::Finished(res) => {
                    self.running = false;
                    match res {
                        Ok(s) => self.stage = s,
                        Err(e) => {
                            self.stage = "Launch failed".into();
                            self.error = Some(e);
                        }
                    }
                    self.progress = None;
                    done = true;
                }
            }
        }
        if done {
            self.busy = false;
            self.rx = None;
        }
    }

    // ---------- sidebar ----------

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(22.0);
        // Wordmark
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
            let p = ui.painter();
            gradient_rect(p, rect, ACCENT, ACCENT_2, ACCENT_2, ACCENT);
            p.rect_stroke(rect, CornerRadius::same(0), Stroke::new(3.0, SIDEBAR), egui::StrokeKind::Inside);
            p.text(rect.center(), Align2::CENTER_CENTER, "G", FontId::proportional(22.0), Color32::WHITE);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new("GARG").size(19.0).strong().color(TEXT));
                ui.label(RichText::new("CLIENT").size(11.0).strong().color(ACCENT));
            });
        });
        ui.add_space(26.0);

        for (page, icon, label) in [
            (Page::Home, "⌂", "Home"),
            (Page::Mods, "⚙", "Mods"),
            (Page::Settings, "☰", "Settings"),
            (Page::Accounts, "☺", "Accounts"),
            (Page::Log, "≡", "Log"),
        ] {
            let selected = self.page == page;
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 42.0), Sense::click());
            let p = ui.painter();
            let inner = rect.shrink2(Vec2::new(12.0, 2.0));
            if selected {
                p.rect_filled(inner, CornerRadius::same(10), CARD_HOVER);
                p.rect_filled(
                    Rect::from_min_size(Pos2::new(inner.left(), inner.top() + 10.0), Vec2::new(3.0, inner.height() - 20.0)),
                    CornerRadius::same(2),
                    ACCENT,
                );
            } else if resp.hovered() {
                p.rect_filled(inner, CornerRadius::same(10), CARD);
            }
            let color = if selected { TEXT } else { MUTED };
            p.text(
                Pos2::new(inner.left() + 22.0, inner.center().y),
                Align2::CENTER_CENTER,
                icon,
                FontId::proportional(16.0),
                if selected { ACCENT } else { MUTED },
            );
            p.text(
                Pos2::new(inner.left() + 42.0, inner.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(15.0),
                color,
            );
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.page = page;
            }
        }

        // Account card pinned to the bottom
        let bottom = ui.max_rect().bottom();
        let card_rect = Rect::from_min_max(
            Pos2::new(ui.max_rect().left() + 12.0, bottom - 76.0),
            Pos2::new(ui.max_rect().right() - 12.0, bottom - 14.0),
        );
        let resp = ui.interact(card_rect, ui.scope_id().with("acct_card"), Sense::click());
        ui.painter().rect(
            card_rect,
            CornerRadius::same(12),
            if resp.hovered() { CARD_HOVER } else { CARD },
            Stroke::new(1.0, BORDER),
            egui::StrokeKind::Inside,
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(card_rect.shrink(10.0)));
        child.horizontal_centered(|ui| match self.store.selected() {
            Some(a) => {
                let (name, kind) = (a.name.clone(), if a.offline { "Offline" } else { "Microsoft" });
                avatar(ui, &name, 18.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(RichText::new(name).strong());
                    ui.label(RichText::new(kind).size(11.5).color(MUTED));
                });
            }
            None => {
                ui.label(RichText::new("+  Add an account").color(ACCENT_HOT));
            }
        });
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.page = Page::Accounts;
        }
    }

    // ---------- pages ----------

    fn home(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        // Hero banner
        let width = ui.available_width();
        let (hero, _) = ui.allocate_exact_size(Vec2::new(width, 300.0), Sense::hover());
        {
            let p = ui.painter().with_clip_rect(hero);
            gradient_rounded(
                &p,
                hero,
                18.0,
                Color32::from_rgb(74, 30, 30),
                Color32::from_rgb(30, 18, 46),
                Color32::from_rgb(26, 20, 32),
                Color32::from_rgb(16, 16, 26),
            );
            p.rect_stroke(hero, CornerRadius::same(18), Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
            // decorative rings
            let c = Pos2::new(hero.right() - 150.0, hero.top() + 120.0);
            for (r, a) in [(170.0, 0.05), (120.0, 0.08), (75.0, 0.12)] {
                p.circle_stroke(c, r, Stroke::new(2.0, ACCENT.gamma_multiply(a)));
            }
            p.circle_filled(c, 38.0, ACCENT.gamma_multiply(0.18));
            p.circle_filled(Pos2::new(c.x + 120.0, c.y - 80.0), 6.0, ACCENT_2.gamma_multiply(0.6));
            p.circle_filled(Pos2::new(c.x - 140.0, c.y + 70.0), 4.0, ACCENT.gamma_multiply(0.7));

            let left = hero.left() + 34.0;
            p.text(
                Pos2::new(left, hero.top() + 40.0),
                Align2::LEFT_TOP,
                "MINECRAFT ".to_string() + self.cfg.minecraft_version.trim(),
                FontId::proportional(13.0),
                ACCENT_HOT,
            );
            let (title, sub) = if self.cfg.is_rust() {
                ("Garg Rust", "Experimental client written in Rust · chat · live world map · WASD")
            } else {
                ("Garg Normal", "Real Minecraft + PvP HUD · Keystrokes · CPS · Toggle sprint · Zoom")
            };
            p.text(Pos2::new(left, hero.top() + 62.0), Align2::LEFT_TOP, title, FontId::proportional(46.0), TEXT);
            p.text(Pos2::new(left, hero.top() + 118.0), Align2::LEFT_TOP, sub, FontId::proportional(15.0), MUTED);
        }

        // Edition switch in the top-right corner of the hero
        let sw = Rect::from_min_size(Pos2::new(hero.right() - 300.0, hero.top() + 30.0), Vec2::new(270.0, 38.0));
        {
            let p = ui.painter();
            p.rect_filled(sw, CornerRadius::same(19), Color32::from_rgba_unmultiplied(10, 10, 16, 200));
            p.rect_stroke(sw, CornerRadius::same(19), Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
        }
        for (i, (key, label)) in [("normal", "Garg Normal"), ("rust", "Garg Rust")].into_iter().enumerate() {
            let r = Rect::from_min_size(Pos2::new(sw.left() + 4.0 + i as f32 * 131.0, sw.top() + 4.0), Vec2::new(131.0, 30.0));
            let resp = ui.interact(r, ui.scope_id().with(("edition", key)), Sense::click());
            let on = self.cfg.edition == key;
            if on {
                gradient_rounded(ui.painter(), r, 15.0, ACCENT, ACCENT_2, ACCENT, ACCENT_2);
            } else if resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same(15), CARD_HOVER);
            }
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(14.0),
                if on { Color32::WHITE } else { MUTED },
            );
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !self.busy {
                self.cfg.edition = key.into();
                self.dirty = true;
            }
        }

        // Play button + status, placed over the bottom of the hero
        let play_rect = Rect::from_min_size(Pos2::new(hero.left() + 34.0, hero.bottom() - 100.0), Vec2::new(width - 68.0, 76.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(play_rect));
        child.horizontal(|ui| {
            if self.running {
                if big_button(ui, "STOP", Vec2::new(240.0, 58.0), true) {
                    self.stop.store(true, Ordering::Relaxed);
                }
            } else {
                let label = if self.busy { "LAUNCHING…" } else { "PLAY" };
                if big_button(ui, label, Vec2::new(240.0, 58.0), !self.busy) {
                    self.start_play(ctx, true);
                }
            }
            ui.add_space(14.0);
            ui.vertical(|ui| {
                ui.add_space(6.0);
                ui.label(RichText::new(&self.stage).strong());
                let w = (ui.available_width() - 10.0).clamp(120.0, 420.0);
                if self.busy {
                    let frac = self.progress.and_then(|(d, t)| (t > 0).then(|| d as f32 / t as f32));
                    progress_bar(ui, frac, w);
                    if let Some((d, t)) = self.progress {
                        ui.label(RichText::new(format!("{d} / {t} files")).size(11.5).color(MUTED));
                    }
                } else {
                    let who = self.store.selected().map(|a| a.name.clone()).unwrap_or_else(|| "no account".into());
                    let line = if self.cfg.is_rust() && self.cfg.rust_mode == "singleplayer" {
                        let w = if self.cfg.selected_world.is_empty() {
                            "no world selected".to_string()
                        } else {
                            format!("world: {}", self.cfg.selected_world)
                        };
                        format!("{who} · Singleplayer · {w}")
                    } else if self.cfg.is_rust() {
                        let server = if self.cfg.server_address.trim().is_empty() {
                            "no server set".to_string()
                        } else {
                            self.cfg.server_address.trim().to_string()
                        };
                        format!("{who} · {server}")
                    } else {
                        format!("Fabric {} · {} · {} MB RAM", self.cfg.fabric_loader, who, self.cfg.memory_mb)
                    };
                    ui.label(RichText::new(line).size(12.0).color(MUTED));
                }
            });
        });

        ui.add_space(16.0);

        if self.cfg.is_rust() {
            self.rust_card(ui);
            ui.add_space(14.0);
        }

        if !self.cfg.is_rust() {
        // Info cards
        let mods = 1 + self.cfg.modrinth_mods.len() + self.cfg.local_mods.len();
        let hud_ok = self.cfg.local_mods.iter().any(|p| p.to_string_lossy().contains("gargclient"));
        let cards: [(&str, String, &str, Page); 3] = [
            ("MODS", format!("{mods} active"), "Manage", Page::Mods),
            (
                "HUD MOD",
                if hud_ok { "Installed".into() } else { "Not added".into() },
                if hud_ok { "View" } else { "Add jar" },
                Page::Mods,
            ),
            ("MEMORY", format!("{:.1} GB", self.cfg.memory_mb as f32 / 1024.0), "Change", Page::Settings),
        ];
        let gap = 14.0;
        let cw = (width - gap * 2.0) / 3.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (title, value, action, page) in cards {
                ui.allocate_ui(Vec2::new(cw, 100.0), |ui| {
                    card().show(ui, |ui| {
                        ui.set_width(cw - 38.0);
                        ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.label(RichText::new(title).size(11.0).strong().color(MUTED));
                        let col = if value == "Not added" { BAD } else { TEXT };
                        ui.label(RichText::new(value).size(20.0).strong().color(col));
                        if ui.link(RichText::new(format!("{action} →")).color(ACCENT_HOT)).clicked() {
                            self.page = page;
                        }
                        });
                    });
                });
            }
        });

        }
        ui.add_space(14.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("IN-GAME CONTROLS").size(11.0).strong().color(MUTED));
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                let keys: &[(&str, &str)] = if self.cfg.is_rust() {
                    &[("WASD", "Walk"), ("Space", "Jump"), ("Q / E", "Turn"), ("Enter", "Chat")]
                } else {
                    &[("Right Shift", "HUD editor"), ("C", "Zoom (hold)"), ("V", "Toggle sprint")]
                };
                for &(key, what) in keys {
                    egui::Frame::new()
                        .fill(Color32::from_rgb(40, 43, 62))
                        .stroke(Stroke::new(1.0, BORDER))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(9, 4))
                        .show(ui, |ui| {
                            ui.label(RichText::new(key).strong().monospace());
                        });
                    ui.label(RichText::new(what).color(MUTED));
                    ui.add_space(18.0);
                }
            });
        });
        self.news_card(ui);
    }

    fn news_card(&mut self, ui: &mut egui::Ui) {
        let Some((title, notes)) = self.news.clone() else { return };
        ui.add_space(14.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("WHAT'S NEW").size(11.0).strong().color(MUTED));
            ui.label(RichText::new(&title).size(18.0).strong());
            let notes = notes.trim();
            if notes.is_empty() {
                ui.label(RichText::new("No release notes.").color(MUTED));
            } else {
                for line in notes.lines().take(12) {
                    let line = line.trim_start_matches(['#', '*', '-', ' ']).trim();
                    if !line.is_empty() {
                        ui.label(RichText::new(format!("• {line}")).color(Color32::from_rgb(200, 204, 222)));
                    }
                }
            }
        });
    }

    fn rust_card(&mut self, ui: &mut egui::Ui) {
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("GARG RUST").size(11.0).strong().color(MUTED));
                ui.add_space(10.0);
                for (key, label) in [("server", "Server"), ("singleplayer", "Singleplayer")] {
                    let on = self.cfg.rust_mode == key;
                    let b = egui::Button::new(RichText::new(label).color(if on { Color32::WHITE } else { MUTED }))
                        .fill(if on { ACCENT } else { CARD_HOVER });
                    if ui.add_enabled(!self.busy, b).clicked() {
                        self.cfg.rust_mode = key.into();
                        self.dirty = true;
                    }
                }
            });
            ui.add_space(4.0);

            if self.cfg.rust_mode != "singleplayer" {
                ui.horizontal(|ui| {
                    self.dirty |= ui
                        .add(
                            egui::TextEdit::singleline(&mut self.cfg.server_address)
                                .hint_text("e.g. Domuzarg.exaroton.me")
                                .desired_width(320.0),
                        )
                        .changed();
                    ui.label(
                        RichText::new("Offline accounts only work on servers with online-mode off.")
                            .size(12.0)
                            .color(MUTED),
                    );
                });
                return;
            }

            // --- Singleplayer ---
            if !self.cfg.eula_accepted {
                ui.label("Singleplayer runs Mojang's official Minecraft server on your PC for your world.");
                ui.horizontal_wrapped(|ui| {
                    ui.label("To run it you must agree to the");
                    ui.hyperlink_to("Minecraft EULA", server::EULA_URL);
                    ui.label(".");
                });
                if ui.button("I have read and agree to the Minecraft EULA").clicked() {
                    self.cfg.eula_accepted = true;
                    self.dirty = true;
                }
                return;
            }

            if self.worlds.is_empty() && self.new_world.is_none() {
                ui.label(RichText::new("No worlds yet.").color(MUTED));
            }
            let mut delete = None;
            for w in &self.worlds {
                let selected = self.cfg.selected_world == w.name;
                egui::Frame::new()
                    .fill(if selected { CARD_HOVER } else { Color32::TRANSPARENT })
                    .stroke(if selected { Stroke::new(1.0, ACCENT.gamma_multiply(0.6)) } else { Stroke::NONE })
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let resp = ui.add(
                                egui::Label::new(RichText::new(&w.name).strong()).sense(Sense::click()),
                            );
                            let mut info = format!("{} · {}", w.gamemode, w.difficulty);
                            if w.cheats {
                                info.push_str(" · cheats");
                            }
                            ui.label(RichText::new(info).size(12.0).color(MUTED));
                            if resp.clicked() && !self.busy {
                                self.cfg.selected_world = w.name.clone();
                                self.dirty = true;
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.add_enabled(!self.busy, egui::Button::new("Delete")).clicked() {
                                    delete = Some(w.name.clone());
                                }
                                if selected {
                                    ui.label(RichText::new("✔ Selected").color(GOOD));
                                } else if ui.add_enabled(!self.busy, egui::Button::new("Select")).clicked() {
                                    self.cfg.selected_world = w.name.clone();
                                    self.dirty = true;
                                }
                            });
                        });
                    });
            }
            if let Some(name) = delete {
                // A second click within the same session is the confirmation.
                if self.error.as_deref() == Some(&format!("Click Delete again to delete '{name}' forever.")) {
                    if let Err(e) = server::delete_world(&self.paths, &name) {
                        self.error = Some(e.to_string());
                    } else {
                        self.error = None;
                        if self.cfg.selected_world == name {
                            self.cfg.selected_world.clear();
                            self.dirty = true;
                        }
                    }
                    self.worlds = server::list_worlds(&self.paths);
                } else {
                    self.error = Some(format!("Click Delete again to delete '{name}' forever."));
                }
            }

            ui.add_space(4.0);
            if let Some(nw) = &mut self.new_world {
                let mut create = false;
                let mut cancel = false;
                egui::Frame::new()
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::Grid::new("new_world").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                            ui.label("Name");
                            ui.add(egui::TextEdit::singleline(&mut nw.name).desired_width(220.0));
                            ui.end_row();
                            ui.label("Seed");
                            ui.add(egui::TextEdit::singleline(&mut nw.seed).hint_text("random").desired_width(220.0));
                            ui.end_row();
                            ui.label("Game mode");
                            egui::ComboBox::from_id_salt("gm").selected_text(nw.gamemode.clone()).show_ui(ui, |ui| {
                                for m in ["survival", "creative", "adventure"] {
                                    ui.selectable_value(&mut nw.gamemode, m.to_string(), m);
                                }
                            });
                            ui.end_row();
                            ui.label("Difficulty");
                            egui::ComboBox::from_id_salt("diff").selected_text(nw.difficulty.clone()).show_ui(ui, |ui| {
                                for d in ["peaceful", "easy", "normal", "hard"] {
                                    ui.selectable_value(&mut nw.difficulty, d.to_string(), d);
                                }
                            });
                            ui.end_row();
                            ui.label("Cheats (/commands)");
                            switch(ui, &mut nw.cheats);
                            ui.end_row();
                        });
                        ui.horizontal(|ui| {
                            create = ui.button("Create world").clicked();
                            cancel = ui.button("Cancel").clicked();
                        });
                    });
                if create {
                    let info = nw.clone();
                    match server::create_world(&self.paths, &info) {
                        Ok(()) => {
                            self.cfg.selected_world = info.name.clone();
                            self.dirty = true;
                            self.new_world = None;
                            self.worlds = server::list_worlds(&self.paths);
                        }
                        Err(e) => self.error = Some(e.to_string()),
                    }
                } else if cancel {
                    self.new_world = None;
                }
            } else if ui.add_enabled(!self.busy, egui::Button::new("+ New world")).clicked() {
                self.new_world = Some(WorldInfo {
                    name: format!("New World {}", self.worlds.len() + 1),
                    gamemode: "survival".into(),
                    difficulty: "normal".into(),
                    cheats: false,
                    seed: String::new(),
                });
            }
            ui.label(
                RichText::new("The first start of a world takes a minute while it's generated. It saves when you close Garg Rust.")
                    .size(12.0)
                    .color(MUTED),
            );
        });
    }

    fn mods_page(&mut self, ui: &mut egui::Ui) {
        section_title(ui, "Mods", "Installed automatically from Modrinth when you press Play.");

        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("PERFORMANCE & EXTRAS").size(11.0).strong().color(MUTED));
            ui.add_space(4.0);
            mod_row(ui, "Fabric API", "Required by most mods", None);
            for (slug, name, desc) in RECOMMENDED {
                let mut on = self.cfg.modrinth_mods.iter().any(|m| m == slug);
                if mod_row(ui, name, desc, Some(&mut on)) {
                    if on {
                        self.cfg.modrinth_mods.push(slug.to_string());
                    } else {
                        self.cfg.modrinth_mods.retain(|m| m != slug);
                    }
                    self.dirty = true;
                }
            }
        });

        ui.add_space(6.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("YOUR MOD JARS").size(11.0).strong().color(MUTED));
            ui.label(RichText::new("Paste the full path to a .jar — like gargclient-1.0.0.jar from gargclient-mod\\build\\libs.").color(MUTED));
            let mut remove = None;
            for (i, p) in self.cfg.local_mods.iter().enumerate() {
                ui.horizontal(|ui| {
                    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let ok = p.exists();
                    ui.label(RichText::new(if ok { "●" } else { "○" }).color(if ok { GOOD } else { BAD }));
                    ui.label(RichText::new(name).strong()).on_hover_text(p.to_string_lossy());
                    if !ok {
                        ui.label(RichText::new("file not found").color(BAD).size(11.5));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Remove").clicked() {
                            remove = Some(i);
                        }
                    });
                });
            }
            if let Some(i) = remove {
                self.cfg.local_mods.remove(i);
                self.dirty = true;
            }
            ui.horizontal(|ui| {
                let w = ui.available_width() - 110.0;
                ui.add(egui::TextEdit::singleline(&mut self.new_local_mod).hint_text("C:\\path\\to\\mod.jar").desired_width(w));
                if ui.button("Add jar").clicked() {
                    let raw = self.new_local_mod.trim().trim_matches('"');
                    if !raw.is_empty() {
                        self.cfg.local_mods.push(PathBuf::from(raw));
                        self.new_local_mod.clear();
                        self.dirty = true;
                    }
                }
            });
        });

        ui.add_space(6.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("OTHER MODRINTH MODS").size(11.0).strong().color(MUTED));
            let custom: Vec<String> = self
                .cfg
                .modrinth_mods
                .iter()
                .filter(|m| !RECOMMENDED.iter().any(|(s, _, _)| s == m))
                .cloned()
                .collect();
            if custom.is_empty() {
                ui.label(RichText::new("None yet. Add one by its Modrinth slug (the name in its modrinth.com link).").color(MUTED));
            }
            for slug in custom {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&slug).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Remove").clicked() {
                            self.cfg.modrinth_mods.retain(|m| m != &slug);
                            self.dirty = true;
                        }
                    });
                });
            }
            ui.horizontal(|ui| {
                let w = ui.available_width() - 110.0;
                ui.add(egui::TextEdit::singleline(&mut self.new_mod_slug).hint_text("e.g. zoomify").desired_width(w));
                if ui.button("Add").clicked() && !self.new_mod_slug.trim().is_empty() {
                    let s = self.new_mod_slug.trim().to_lowercase();
                    if !self.cfg.modrinth_mods.contains(&s) {
                        self.cfg.modrinth_mods.push(s);
                    }
                    self.new_mod_slug.clear();
                    self.dirty = true;
                }
            });
        });

        ui.add_space(6.0);
        if ui.button("Open mods folder").clicked() {
            let dir = self.paths.mods_dir(&self.cfg.instance);
            let _ = std::fs::create_dir_all(&dir);
            let _ = open::that(dir);
        }
    }

    fn settings_page(&mut self, ui: &mut egui::Ui) {
        section_title(ui, "Settings", "Changes are saved automatically.");
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("GAME").size(11.0).strong().color(MUTED));
            egui::Grid::new("game").num_columns(2).spacing([24.0, 12.0]).show(ui, |ui| {
                ui.label("Memory");
                ui.vertical(|ui| {
                    let max_gb = self
                        .total_mb
                        .map(|t| ((t as f32 / 1024.0) - 1.5).clamp(2.0, 32.0))
                        .unwrap_or(16.0);
                    let mut gb = self.cfg.memory_mb as f32 / 1024.0;
                    if ui.add(egui::Slider::new(&mut gb, 1.0..=max_gb).step_by(0.5).suffix(" GB")).changed() {
                        self.cfg.memory_mb = (gb * 1024.0) as u32;
                        self.dirty = true;
                    }
                    if let Some(t) = self.total_mb {
                        let rec = sysinfo::recommended_mb(t);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "Your PC has {:.0} GB · recommended {:.1} GB",
                                    t as f32 / 1024.0,
                                    rec as f32 / 1024.0
                                ))
                                .size(12.0)
                                .color(MUTED),
                            );
                            if self.cfg.memory_mb != rec && ui.small_button("Use").clicked() {
                                self.cfg.memory_mb = rec;
                                self.dirty = true;
                            }
                        });
                    }
                });
                ui.end_row();

                ui.label("Window size");
                ui.horizontal(|ui| {
                    let mut custom = self.cfg.resolution.is_some();
                    if switch(ui, &mut custom).changed() {
                        self.cfg.resolution = custom.then_some((1280, 720));
                        self.dirty = true;
                    }
                    if let Some((w, h)) = &mut self.cfg.resolution {
                        self.dirty |= ui.add(egui::DragValue::new(w).range(640..=7680)).changed();
                        ui.label("×");
                        self.dirty |= ui.add(egui::DragValue::new(h).range(480..=4320)).changed();
                    } else {
                        ui.label(RichText::new("Game default").color(MUTED));
                    }
                });
                ui.end_row();

                ui.label("Minecraft version");
                self.dirty |= ui.add(egui::TextEdit::singleline(&mut self.cfg.minecraft_version).desired_width(160.0)).changed();
                ui.end_row();

                ui.label("Fabric loader");
                self.dirty |= ui
                    .add(egui::TextEdit::singleline(&mut self.cfg.fabric_loader).hint_text("newest").desired_width(160.0))
                    .changed();
                ui.end_row();
            });
        });

        ui.add_space(6.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("UPDATES").size(11.0).strong().color(MUTED));
            egui::Grid::new("upd").num_columns(2).spacing([24.0, 12.0]).show(ui, |ui| {
                ui.label("Version");
                ui.label(RichText::new(format!("GargClient {}", updater::CURRENT)).strong());
                ui.end_row();

                ui.label("GitHub repo");
                self.dirty |= ui
                    .add(egui::TextEdit::singleline(&mut self.cfg.update_repo).hint_text("yourname/GargClient").desired_width(260.0))
                    .changed();
                ui.end_row();

                ui.label("Update automatically");
                self.dirty |= switch(ui, &mut self.cfg.auto_update).changed();
                ui.end_row();
            });
            ui.horizontal(|ui| {
                let can = !self.cfg.update_repo.trim().is_empty()
                    && !matches!(self.update, Update::Checking | Update::Installing(_));
                if ui.add_enabled(can, egui::Button::new("Check for updates")).clicked() {
                    let ctx = ui.ctx().clone();
                    self.check_updates(&ctx, false);
                }
                if let Update::Available(v) = &self.update {
                    let v = v.clone();
                    if cfg!(windows) && ui.button(format!("Install {v} now")).clicked() {
                        let ctx = ui.ctx().clone();
                        self.update = Update::Idle;
                        self.check_updates(&ctx, true);
                    }
                }
                let (text, color) = match &self.update {
                    Update::Idle => (String::new(), MUTED),
                    Update::Checking => ("Checking…".into(), MUTED),
                    Update::UpToDate => ("You're on the newest version".into(), GOOD),
                    Update::Available(v) => (format!("Version {v} is available"), ACCENT_HOT),
                    Update::Installing(v) => (format!("Installing {v}…"), ACCENT_HOT),
                    Update::Installed(v) => (format!("Updated to {v}, restarting…"), GOOD),
                    Update::Failed(e) => (e.clone(), BAD),
                };
                ui.label(RichText::new(text).color(color));
            });
        });

        ui.add_space(6.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("ADVANCED").size(11.0).strong().color(MUTED));
            egui::Grid::new("adv").num_columns(2).spacing([24.0, 12.0]).show(ui, |ui| {
                ui.label("Java");
                let mut java = self.cfg.java_path.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                if ui
                    .add(egui::TextEdit::singleline(&mut java).hint_text("Downloaded automatically").desired_width(360.0))
                    .changed()
                {
                    let j = java.trim().trim_matches('"');
                    self.cfg.java_path = if j.is_empty() { None } else { Some(PathBuf::from(j)) };
                    self.dirty = true;
                }
                ui.end_row();

                ui.label("Microsoft client id");
                self.dirty |= ui
                    .add(egui::TextEdit::singleline(&mut self.cfg.msa_client_id).hint_text("Azure app id (see README)").desired_width(360.0))
                    .changed();
                ui.end_row();

                ui.label("Download threads");
                self.dirty |= ui.add(egui::Slider::new(&mut self.cfg.download_threads, 1..=32)).changed();
                ui.end_row();
            });
        });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let game = self.paths.instance(&self.cfg.instance);
            for (label, dir) in [
                ("Game folder", game.clone()),
                ("Screenshots", game.join("screenshots")),
                ("Logs", game.join("logs")),
                ("Worlds (Garg Rust)", server::worlds_dir(&self.paths)),
            ] {
                if ui.button(label).clicked() {
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = open::that(dir);
                }
            }
            if ui.add_enabled(!self.busy, egui::Button::new("Reinstall / verify files")).clicked() {
                let ctx = ui.ctx().clone();
                self.start_play(&ctx, false);
                self.page = Page::Home;
            }
        });
    }

    fn accounts_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        section_title(ui, "Accounts", "Pick who you play as.");

        if let Some((url, code)) = self.device_code.clone() {
            card().stroke(Stroke::new(1.5, ACCENT)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("SIGN IN WITH MICROSOFT").size(11.0).strong().color(ACCENT_HOT));
                ui.label("A browser page opened. Enter this code there:");
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&code).size(30.0).strong().monospace());
                    if ui.button("Copy").clicked() {
                        ui.ctx().copy_text(code.clone());
                    }
                });
                ui.hyperlink_to("Open the sign-in page again", url);
            });
            ui.add_space(6.0);
        }

        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            if self.store.accounts.is_empty() {
                ui.label(RichText::new("No accounts yet.").color(MUTED));
            }
            let mut select = None;
            let mut remove = None;
            for a in &self.store.accounts {
                let selected = self.store.selected.as_deref() == Some(a.uuid.as_str());
                let frame = egui::Frame::new()
                    .fill(if selected { CARD_HOVER } else { Color32::TRANSPARENT })
                    .stroke(if selected { Stroke::new(1.0, ACCENT.gamma_multiply(0.6)) } else { Stroke::NONE })
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(10));
                frame.show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        avatar(ui, &a.name, 18.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(RichText::new(&a.name).strong());
                            ui.label(
                                RichText::new(if a.offline { "Offline account" } else { "Microsoft account" })
                                    .size(11.5)
                                    .color(MUTED),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Remove").clicked() {
                                remove = Some(a.uuid.clone());
                            }
                            if selected {
                                ui.label(RichText::new("✔ Playing").color(GOOD));
                            } else if ui.button("Use").clicked() {
                                select = Some(a.uuid.clone());
                            }
                        });
                    });
                });
            }
            if let Some(id) = select {
                self.store.selected = Some(id);
                let _ = self.store.save(&self.paths);
            }
            if let Some(id) = remove {
                self.store.remove(&id);
                let _ = self.store.save(&self.paths);
            }
        });

        ui.add_space(6.0);
        ui.columns(2, |cols| {
            card().show(&mut cols[0], |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("MICROSOFT").size(11.0).strong().color(MUTED));
                ui.label(RichText::new("For online servers. Needs an Azure client id (README).").color(MUTED));
                if ui.add_enabled(!self.busy, egui::Button::new("Sign in with Microsoft")).clicked() {
                    self.start_login(ctx);
                }
            });
            card().show(&mut cols[1], |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("OFFLINE").size(11.0).strong().color(MUTED));
                ui.label(RichText::new("Singleplayer and offline-mode servers.").color(MUTED));
                ui.horizontal(|ui| {
                    let w = ui.available_width() - 70.0;
                    let edit = ui.add(egui::TextEdit::singleline(&mut self.offline_name).hint_text("Username").desired_width(w));
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.button("Add").clicked() || enter {
                        match auth::offline(self.offline_name.trim()) {
                            Ok(a) => {
                                self.store.upsert(a);
                                let _ = self.store.save(&self.paths);
                                self.offline_name.clear();
                                self.error = None;
                            }
                            Err(e) => self.error = Some(e.to_string()),
                        }
                    }
                });
            });
        });
    }

    fn log_page(&mut self, ui: &mut egui::Ui) {
        section_title(ui, "Log", "Launcher and game output from the last launch.");
        ui.horizontal(|ui| {
            if ui.button("Copy all").clicked() {
                let text: Vec<&str> = self.log.iter().map(String::as_str).collect();
                ui.ctx().copy_text(text.join("\n"));
            }
            if ui.button("Clear").clicked() {
                self.log.clear();
            }
        });
        egui::Frame::new()
            .fill(Color32::from_rgb(8, 9, 14))
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                    if self.log.is_empty() {
                        ui.label(RichText::new("Nothing yet — press Play.").color(MUTED));
                    }
                    for l in &self.log {
                        let c = if l.contains("ERROR") || l.contains("Exception") {
                            BAD
                        } else if l.contains("WARN") {
                            Color32::from_rgb(240, 200, 100)
                        } else {
                            Color32::from_rgb(190, 195, 215)
                        };
                        ui.label(RichText::new(l).monospace().color(c));
                    }
                });
            });
    }
}

/// A mod row with a switch. Returns true if toggled. `None` = always on (no switch).
fn mod_row(ui: &mut egui::Ui, name: &str, desc: &str, on: Option<&mut bool>) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new(name).strong());
            ui.label(RichText::new(desc).size(12.0).color(MUTED));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match on {
            Some(on) => changed = switch(ui, on).changed(),
            None => {
                ui.label(RichText::new("Always on").size(12.0).color(MUTED));
            }
        });
    });
    ui.separator();
    changed
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.drain();
        self.drain_updates();
        let ctx = ui.ctx().clone();
        let ctx = &ctx;

        egui::Panel::left("nav")
            .exact_size(220.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(SIDEBAR))
            .show(ui, |ui| self.sidebar(ui));

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin::same(26)))
            .show(ui, |ui| {
                let banner = match &self.update {
                    Update::Available(v) => Some(format!("GargClient {v} is available — see Settings → Updates")),
                    Update::Installing(v) => Some(format!("Updating GargClient to {v}…")),
                    Update::Installed(v) => Some(format!("Updated to {v} — restarting…")),
                    _ => None,
                };
                if let Some(text) = banner {
                    egui::Frame::new()
                        .fill(Color32::from_rgb(54, 30, 22))
                        .stroke(Stroke::new(1.0, ACCENT.gamma_multiply(0.6)))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                if matches!(self.update, Update::Installing(_)) {
                                    ui.spinner();
                                } else {
                                    ui.label(RichText::new("⬆").color(ACCENT_HOT));
                                }
                                ui.label(RichText::new(text).color(Color32::from_rgb(255, 220, 200)));
                            });
                        });
                    ui.add_space(10.0);
                }
                if let Some(err) = self.error.clone() {
                    egui::Frame::new()
                        .fill(Color32::from_rgb(60, 22, 26))
                        .stroke(Stroke::new(1.0, BAD.gamma_multiply(0.6)))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("⚠").color(BAD));
                                ui.add(egui::Label::new(RichText::new(&err).color(Color32::from_rgb(255, 200, 200))).wrap());
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                                    if ui.small_button("✕").clicked() {
                                        self.error = None;
                                    }
                                    if ui.small_button("Log").clicked() {
                                        self.page = Page::Log;
                                    }
                                });
                            });
                        });
                    ui.add_space(10.0);
                }
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.page {
                    Page::Home => self.home(ui, ctx),
                    Page::Mods => self.mods_page(ui),
                    Page::Settings => self.settings_page(ui),
                    Page::Accounts => self.accounts_page(ui, ctx),
                    Page::Log => self.log_page(ui),
                });
            });

        if self.dirty && !self.busy {
            self.save();
        }
    }
}
