//! The launcher window: an icon rail on the left, a thin top bar, a home screen with an art card,
//! a launch button with a version picker and release-note cards, and pages for versions, mods,
//! settings, accounts and the log.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use anyhow::Result;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Margin, Pos2, Rect, RichText, Sense, Stroke, Vec2,
};

use crate::auth::{self, AccountStore};
use crate::config::Config;
use crate::paths::Paths;
use crate::progress::{Event, Reporter};
use crate::{launch, net, sysinfo, updater};

// ---------- palette ----------

const BG: Color32 = Color32::from_rgb(16, 17, 19);
const CARD: Color32 = Color32::from_rgb(24, 25, 28);
const CARD_HOVER: Color32 = Color32::from_rgb(31, 32, 36);
const BORDER: Color32 = Color32::from_rgb(38, 40, 44);
const TEXT: Color32 = Color32::from_rgb(236, 237, 239);
const MUTED: Color32 = Color32::from_rgb(140, 143, 150);
/// The one accent: a calm blue, used for the launch button and whatever is selected.
const ACCENT: Color32 = Color32::from_rgb(76, 139, 245);
const ACCENT_HOT: Color32 = Color32::from_rgb(102, 158, 248);
const GOOD: Color32 = Color32::from_rgb(74, 180, 120);
const BAD: Color32 = Color32::from_rgb(220, 80, 72);
const RAIL: Color32 = Color32::from_rgb(12, 13, 14);
const PANEL: Color32 = Color32::from_rgb(22, 23, 26);
const ACCENT_SOFT: Color32 = Color32::from_rgba_premultiplied(9, 17, 29, 30);

fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}
fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
fn rt_semibold(t: impl Into<String>, size: f32) -> RichText {
    RichText::new(t).font(semibold(size))
}
fn rt_bold(t: impl Into<String>, size: f32) -> RichText {
    RichText::new(t).font(bold(size))
}
/// Small all-caps section label.
fn eyebrow(t: &str) -> RichText {
    RichText::new(t.to_uppercase()).font(semibold(11.0)).color(MUTED)
}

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
    Versions,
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
    Recent(Vec<updater::NewsItem>),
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
    new_local_mod: String,
    error: Option<String>,
    dirty: bool,
    update: Update,
    upd_rx: Option<Receiver<UpdMsg>>,
    running: bool,
    stop: Arc<AtomicBool>,
    news: Option<(String, String)>,
    total_mb: Option<u64>,
    bg: Option<egui::TextureHandle>,
    logo: Option<egui::TextureHandle>,
    /// Minecraft releases (newest first), loaded in the background.
    versions: Vec<String>,
    ver_rx: Option<Receiver<Vec<String>>>,
    recent_versions: Vec<String>,
    ver_search: String,
    ver_popup: bool,
    news_items: Vec<updater::NewsItem>,
    /// Modrinth search box and results (for the version in `mr_for`).
    mr_query: String,
    mr_results: Vec<crate::mods::SearchHit>,
    mr_rx: Option<Receiver<Result<Vec<crate::mods::SearchHit>, String>>>,
    mr_status: String,
    mr_for: String,
    /// Import from other launchers.
    import_sources: Option<Vec<crate::importer::Source>>,
    import_sel: Option<usize>,
    import_path: String,
    import_what: crate::importer::What,
    import_msg: Option<(bool, String)>,
    opt_msg: Option<(bool, String)>,
}

pub fn run(paths: Paths, cfg: Config) -> Result<()> {
    let store = AccountStore::load(&paths).unwrap_or_default();
    let mut page = if store.accounts.is_empty() { Page::Accounts } else { Page::Home };
    // Handy for screenshots/testing: CORECLIENT_PAGE=mods|settings|accounts|log
    match std::env::var("CORECLIENT_PAGE").as_deref() {
        Ok("mods") => page = Page::Mods,
        Ok("versions") => page = Page::Versions,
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
        new_local_mod: String::new(),
        error: None,
        dirty: false,
        update: Update::Idle,
        upd_rx: None,
        running: false,
        stop: Arc::new(AtomicBool::new(false)),
        news: None,
        total_mb: sysinfo::total_memory_mb(),
        bg: None,
        logo: None,
        versions: vec![],
        ver_rx: None,
        recent_versions: vec![],
        ver_search: String::new(),
        ver_popup: false,
        news_items: vec![],
        mr_query: String::new(),
        mr_results: vec![],
        mr_rx: None,
        mr_status: String::new(),
        mr_for: String::new(),
        import_sources: None,
        import_sel: None,
        import_path: String::new(),
        import_what: crate::importer::What { options: true, servers: true, resource_packs: true, shader_packs: true },
        import_msg: None,
        opt_msg: None,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 720.0])
            .with_min_inner_size([960.0, 600.0])
            .with_title("CoreClient")
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
                    .unwrap_or_default(),
            ),
        ..Default::default()
    };
    eframe::run_native(
        "CoreClient",
        options,
        Box::new(|cc| {
            apply_theme(&cc.egui_ctx);
            let mut app = app;
            app.bg = load_texture(&cc.egui_ctx, "bg", include_bytes!("../assets/bg.jpg"));
            app.logo = load_texture(&cc.egui_ctx, "logo", include_bytes!("../assets/icon.png"));
            app.load_versions(&cc.egui_ctx);
            if !app.cfg.update_repo.trim().is_empty() {
                let install = app.cfg.auto_update;
                app.check_updates(&cc.egui_ctx, install);
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("window error: {e}"))
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let add = |fonts: &mut egui::FontDefinitions, name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_static(bytes)));
    };
    add(&mut fonts, "inter", include_bytes!("../assets/fonts/Inter-Regular.otf"));
    add(&mut fonts, "inter-medium", include_bytes!("../assets/fonts/Inter-Medium.otf"));
    add(&mut fonts, "inter-semibold", include_bytes!("../assets/fonts/Inter-SemiBold.otf"));
    add(&mut fonts, "inter-bold", include_bytes!("../assets/fonts/Inter-Bold.otf"));
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut body = vec!["inter".to_string()];
    body.extend(fallback.iter().cloned());
    fonts.families.insert(FontFamily::Proportional, body);
    for (fam, file) in [("medium", "inter-medium"), ("semibold", "inter-semibold"), ("bold", "inter-bold")] {
        let mut v = vec![file.to_string()];
        v.extend(fallback.iter().cloned());
        fonts.families.insert(FontFamily::Name(fam.into()), v);
    }
    ctx.set_fonts(fonts);
}

fn load_texture(ctx: &egui::Context, name: &str, bytes: &[u8]) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture(name, color, egui::TextureOptions::LINEAR))
}

fn apply_theme(ctx: &egui::Context) {
    install_fonts(ctx);
    let mut style = (*ctx.global_style()).clone();
    use egui::{FontFamily::Proportional, TextStyle};
    style.text_styles = [
        (TextStyle::Heading, FontId::new(24.0, FontFamily::Name("bold".into()))),
        (TextStyle::Body, FontId::new(14.0, Proportional)),
        (TextStyle::Button, FontId::new(13.5, FontFamily::Name("medium".into()))),
        (TextStyle::Small, FontId::new(11.5, Proportional)),
        (TextStyle::Monospace, FontId::new(12.5, egui::FontFamily::Monospace)),
    ]
    .into();
    style.spacing.item_spacing = Vec2::new(10.0, 10.0);
    style.spacing.button_padding = Vec2::new(14.0, 7.0);
    style.spacing.slider_width = 260.0;
    style.spacing.interact_size.y = 30.0;

    let v = &mut style.visuals;
    *v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = Color32::from_rgb(12, 13, 14);
    v.faint_bg_color = CARD;
    v.hyperlink_color = ACCENT_HOT;
    v.selection.bg_fill = ACCENT.gamma_multiply(0.45);
    v.selection.stroke = Stroke::new(1.0, TEXT);
    v.override_text_color = Some(TEXT);
    let r = CornerRadius::same(8);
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
    v.widgets.inactive.bg_fill = Color32::from_rgb(44, 46, 51);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(38, 40, 45);
    v.widgets.hovered.bg_fill = ACCENT_HOT;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(62, 65, 72));
    v.widgets.active.weak_bg_fill = ACCENT;
    v.widgets.active.bg_fill = ACCENT;
    ctx.set_global_style(style);
}

// ---------- small drawing helpers ----------

fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(10))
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

#[derive(Clone, Copy)]
enum Icon {
    Home,
    Cube,
    Gear,
    Terminal,
    Chevron,
    Layers,
}

/// Simple line icons drawn with the painter (no emoji, no icon font).
fn icon(p: &egui::Painter, kind: Icon, r: Rect, color: Color32) {
    let st = Stroke::new(1.6, color);
    let c = r.center();
    let w = r.width();
    let at = |x: f32, y: f32| Pos2::new(r.left() + x * w, r.top() + y * w);
    match kind {
        Icon::Home => {
            p.line_segment([at(0.1, 0.5), at(0.5, 0.12)], st);
            p.line_segment([at(0.5, 0.12), at(0.9, 0.5)], st);
            p.rect_stroke(Rect::from_min_max(at(0.22, 0.45), at(0.78, 0.9)), CornerRadius::same(1), st, egui::StrokeKind::Middle);
        }
        Icon::Cube => {
            let top = [at(0.5, 0.08), at(0.9, 0.28), at(0.5, 0.48), at(0.1, 0.28)];
            p.add(egui::Shape::closed_line(top.to_vec(), st));
            p.line_segment([at(0.1, 0.28), at(0.1, 0.72)], st);
            p.line_segment([at(0.9, 0.28), at(0.9, 0.72)], st);
            p.line_segment([at(0.5, 0.48), at(0.5, 0.92)], st);
            p.line_segment([at(0.1, 0.72), at(0.5, 0.92)], st);
            p.line_segment([at(0.9, 0.72), at(0.5, 0.92)], st);
        }
        Icon::Gear => {
            p.circle_stroke(c, w * 0.17, st);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let d = Vec2::new(a.cos(), a.sin());
                p.line_segment([c + d * w * 0.3, c + d * w * 0.44], Stroke::new(2.2, color));
            }
            p.circle_stroke(c, w * 0.31, st);
        }
        Icon::Terminal => {
            p.rect_stroke(Rect::from_min_max(at(0.06, 0.14), at(0.94, 0.86)), CornerRadius::same(2), st, egui::StrokeKind::Middle);
            p.line_segment([at(0.24, 0.38), at(0.4, 0.5)], st);
            p.line_segment([at(0.4, 0.5), at(0.24, 0.62)], st);
            p.line_segment([at(0.48, 0.64), at(0.72, 0.64)], st);
        }
        Icon::Chevron => {
            p.line_segment([at(0.25, 0.38), at(0.5, 0.62)], st);
            p.line_segment([at(0.5, 0.62), at(0.75, 0.38)], st);
        }
        Icon::Layers => {
            let diamond = |y: f32| vec![at(0.5, y), at(0.92, y + 0.2), at(0.5, y + 0.4), at(0.08, y + 0.2)];
            p.add(egui::Shape::closed_line(diamond(0.1), st));
            p.line_segment([at(0.08, 0.5), at(0.5, 0.7)], st);
            p.line_segment([at(0.5, 0.7), at(0.92, 0.5)], st);
            p.line_segment([at(0.08, 0.7), at(0.5, 0.9)], st);
            p.line_segment([at(0.5, 0.9), at(0.92, 0.7)], st);
        }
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
    p.rect_filled(rect, CornerRadius::same(11), lerp_color(Color32::from_rgb(52, 54, 60), ACCENT, t));
    let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, t);
    p.circle_filled(Pos2::new(x, rect.center().y), 8.0, Color32::WHITE);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn progress_bar(ui: &mut egui::Ui, frac: Option<f32>, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 4.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(2), Color32::from_rgb(44, 46, 51));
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
            p.rect_filled(seg, CornerRadius::same(2), ACCENT);
            ui.ctx().request_repaint();
            return;
        }
    };
    let fill = Rect::from_min_size(rect.min, Vec2::new(rect.width() * frac, rect.height()));
    p.rect_filled(fill, CornerRadius::same(3), ACCENT);
}

fn avatar(ui: &mut egui::Ui, name: &str, radius: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(radius * 2.0), Sense::hover());
    let hue = name.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32)) % 360;
    let color: Color32 = egui::ecolor::Hsva::new(hue as f32 / 360.0, 0.35, 0.55, 1.0).into();
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(6), color);
    let initial = name.chars().next().unwrap_or('?').to_ascii_uppercase().to_string();
    p.text(rect.center(), Align2::CENTER_CENTER, initial, bold(radius), Color32::WHITE);
}

/// 1234567 -> "1.2M"
fn short_count(n: u64) -> String {
    match n {
        0..=999 => n.to_string(),
        1_000..=999_999 => format!("{:.1}K", n as f64 / 1_000.0),
        _ => format!("{:.1}M", n as f64 / 1_000_000.0),
    }
}

fn section_title(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.label(rt_bold(title, 26.0));
    ui.add_space(-4.0);
    ui.label(RichText::new(subtitle).color(MUTED));
    ui.add_space(12.0);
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
            if let Ok(items) = updater::recent(&http, &repo, 4) {
                let _ = tx.send(UpdMsg::Recent(items));
                ctx.request_repaint();
            }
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
                UpdMsg::Recent(items) => self.news_items = items,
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

    fn mods_page(&mut self, ui: &mut egui::Ui) {
        let mc = self.cfg.minecraft_version.trim().to_string();
        section_title(
            ui,
            &format!("Mods for {mc}"),
            "Installed from Modrinth when you press Launch. Each version has its own list.",
        );
        if self.cfg.vanilla || !fabric_version(&mc) {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                let why = if self.cfg.vanilla {
                    "\"Launch without mods\" is on, so this version starts as plain Minecraft."
                } else {
                    "Fabric doesn't support this version, so it starts as plain Minecraft without mods."
                };
                ui.label(RichText::new(why).color(MUTED));
                if ui.button("Pick another version").clicked() {
                    self.page = Page::Versions;
                }
            });
            return;
        }

        // Installed
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(eyebrow("Installed"));
            ui.add_space(4.0);
            mod_row(ui, "Fabric API", "Required by most mods, always installed", None);
            if self.cfg.has_coreclient_mod() {
                mod_row(ui, "CoreClient", "The HUD mod, from your GitHub releases", None);
            }
            let list = self.cfg.mods_for_version();
            if list.is_empty() {
                ui.label(RichText::new("No other mods yet. Search Modrinth below to add some.").color(MUTED));
            }
            let mut remove = None;
            for slug in &list {
                let name = RECOMMENDED
                    .iter()
                    .find(|(s, _, _)| s == slug)
                    .map(|(_, n, _)| n.to_string())
                    .or_else(|| self.mr_results.iter().find(|h| &h.slug == slug).map(|h| h.title.clone()))
                    .unwrap_or_else(|| slug.clone());
                ui.horizontal(|ui| {
                    ui.label(rt_semibold(name, 14.0).color(TEXT));
                    ui.label(RichText::new(slug.as_str()).size(12.0).color(MUTED));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Remove").clicked() {
                            remove = Some(slug.clone());
                        }
                    });
                });
            }
            if let Some(slug) = remove {
                self.cfg.mods_for_version_mut().retain(|m| m != &slug);
                self.dirty = true;
            }
        });

        // Modrinth search
        ui.add_space(6.0);
        if self.mr_for != mc && self.mr_rx.is_none() {
            let ctx = ui.ctx().clone();
            self.start_search(&ctx);
        }
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(eyebrow("Add from Modrinth"));
            ui.add_space(4.0);
            let mut go = false;
            ui.horizontal(|ui| {
                let w = ui.available_width() - 100.0;
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.mr_query)
                        .hint_text(format!("Search Fabric mods for {mc}"))
                        .desired_width(w),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    go = true;
                }
                if ui.add_sized([90.0, 24.0], egui::Button::new("Search")).clicked() {
                    go = true;
                }
            });
            if go {
                let ctx = ui.ctx().clone();
                self.start_search(&ctx);
            }
            ui.add_space(6.0);
            if self.mr_rx.is_some() {
                ui.label(RichText::new("Searching…").color(MUTED));
            } else if !self.mr_status.is_empty() {
                ui.label(RichText::new(&self.mr_status).color(MUTED));
            }

            let installed = self.cfg.mods_for_version();
            let mut add = None;
            let mut remove = None;
            for hit in &self.mr_results {
                ui.separator();
                ui.horizontal(|ui| {
                    avatar(ui, &hit.title, 14.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.horizontal(|ui| {
                            ui.label(rt_semibold(&hit.title, 14.0).color(TEXT));
                            ui.label(
                                RichText::new(format!("by {} · {} downloads", hit.author, short_count(hit.downloads)))
                                    .size(11.5)
                                    .color(MUTED),
                            );
                        });
                        ui.add(egui::Label::new(RichText::new(&hit.description).size(12.5).color(MUTED)).truncate());
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let have = installed.iter().any(|m| m == &hit.slug) || hit.slug == "fabric-api";
                        if have {
                            if hit.slug != "fabric-api" && ui.button("Remove").clicked() {
                                remove = Some(hit.slug.clone());
                            }
                            ui.label(RichText::new("Added").color(GOOD));
                        } else if ui.add(egui::Button::new(RichText::new("Add").color(Color32::WHITE)).fill(ACCENT)).clicked() {
                            add = Some(hit.slug.clone());
                        }
                    });
                });
            }
            if let Some(slug) = add {
                self.cfg.mods_for_version_mut().push(slug);
                self.dirty = true;
            }
            if let Some(slug) = remove {
                self.cfg.mods_for_version_mut().retain(|m| m != &slug);
                self.dirty = true;
            }
        });

        if self.cfg.has_coreclient_mod() {
            ui.add_space(6.0);
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(eyebrow("Your mod jars"));
                ui.label(RichText::new("Paste the full path to a .jar file to copy it into this version's mods folder.").color(MUTED));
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
        }

        ui.add_space(6.0);
        if ui.button("Open mods folder").clicked() {
            let dir = self.paths.mods_dir(&self.cfg.instance_for_version());
            let _ = std::fs::create_dir_all(&dir);
            let _ = open::that(dir);
        }
    }

    fn start_search(&mut self, ctx: &egui::Context) {
        let mc = self.cfg.minecraft_version.trim().to_string();
        let query = self.mr_query.clone();
        self.mr_for = mc.clone();
        self.mr_status.clear();
        let (tx, rx) = channel();
        self.mr_rx = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let res = net::client()
                .and_then(|http| crate::mods::search(&http, &query, &mc))
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(res);
            ctx.request_repaint();
        });
    }

    fn drain_search(&mut self) {
        let Some(rx) = &self.mr_rx else { return };
        if let Ok(res) = rx.try_recv() {
            match res {
                Ok(hits) => {
                    self.mr_status = if hits.is_empty() { "No Fabric mods found for this version.".into() } else { String::new() };
                    self.mr_results = hits;
                }
                Err(e) => {
                    self.mr_results.clear();
                    self.mr_status = "Couldn't reach Modrinth. Check your connection and press Search to try again.".into();
                    self.log.push_back(format!("[mods] Modrinth search failed: {e}"));
                }
            }
            self.mr_rx = None;
        }
    }

    fn settings_page(&mut self, ui: &mut egui::Ui) {
        section_title(ui, "Settings", "Changes are saved automatically.");
        self.optimizer_card(ui);
        ui.add_space(6.0);
        self.import_card(ui);
        ui.add_space(6.0);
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
                ui.label(RichText::new(format!("CoreClient {}", updater::CURRENT)).strong());
                ui.end_row();

                ui.label("GitHub repo");
                self.dirty |= ui
                    .add(egui::TextEdit::singleline(&mut self.cfg.update_repo).hint_text("yourname/CoreClient").desired_width(260.0))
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
            let game = self.paths.instance(&self.cfg.instance_for_version());
            for (label, dir) in [
                ("Game folder", game.clone()),
                ("Screenshots", game.join("screenshots")),
                ("Logs", game.join("logs")),
                ("Worlds", game.join("saves")),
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
        self.drain_versions();
        self.drain_search();
        let ctx = ui.ctx().clone();
        let ctx = &ctx;

        egui::Panel::top("top")
            .exact_size(44.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(RAIL))
            .show(ui, |ui| self.top_bar(ui));

        egui::Panel::left("rail")
            .exact_size(64.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(RAIL))
            .show(ui, |ui| self.rail(ui));

        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG)).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let page_w = if self.page == Page::Home || self.page == Page::Versions { 1240.0 } else { 880.0 };
                let w = (ui.available_width() - 48.0).min(page_w);
                let side = ((ui.available_width() - w) / 2.0).max(0.0);
                ui.horizontal(|ui| {
                    ui.add_space(side);
                    ui.vertical(|ui| {
                        ui.set_width(w);
                        ui.add_space(20.0);
                        self.notices(ui);
                        match self.page {
                            Page::Home => self.home(ui, ctx),
                            Page::Versions => self.versions_page(ui),
                            Page::Mods => self.mods_page(ui),
                            Page::Settings => self.settings_page(ui),
                            Page::Accounts => self.accounts_page(ui, ctx),
                            Page::Log => self.log_page(ui),
                        }
                        ui.add_space(28.0);
                    });
                });
            });
        });

        if self.dirty && !self.busy {
            self.save();
        }
    }
}

impl App {
    /// Update and error notices: flat bars with a colored edge.
    fn notices(&mut self, ui: &mut egui::Ui) {
        let update = match &self.update {
            Update::Available(v) => Some(format!("CoreClient {v} is available. Install it from Settings → Updates.")),
            Update::Installing(v) => Some(format!("Updating CoreClient to {v}…")),
            Update::Installed(v) => Some(format!("Updated to {v}. Restarting…")),
            _ => None,
        };
        let mut close = false;
        let mut open_log = false;
        let mut bar = |ui: &mut egui::Ui, edge: Color32, text: &str, actions: bool| {
            let resp = egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(26, 27, 30, 245))
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin { left: 16, right: 10, top: 10, bottom: 10 })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.add(egui::Label::new(RichText::new(text).size(13.0).color(TEXT)).wrap());
                        if actions {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("Dismiss").clicked() {
                                    close = true;
                                }
                                if ui.small_button("Open log").clicked() {
                                    open_log = true;
                                }
                            });
                        }
                    });
                });
            let r = resp.response.rect;
            ui.painter().rect_filled(
                Rect::from_min_max(r.left_top() + Vec2::new(0.0, 6.0), Pos2::new(r.left() + 3.0, r.bottom() - 6.0)),
                CornerRadius::same(1),
                edge,
            );
            ui.add_space(8.0);
        };
        if let Some(t) = update {
            bar(ui, ACCENT, &t, false);
        }
        if let Some(e) = self.error.clone() {
            bar(ui, BAD, &e, true);
        }
        if close {
            self.error = None;
        }
        if open_log {
            self.error = None;
            self.page = Page::Log;
        }
    }
}

// ---------- shell: left rail + top bar (2.0 layout) ----------

/// Rounded "card" frame used across the home screen.
fn panel_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(16))
}

/// Whether Fabric supports a Minecraft version, judged from the number: 1.14+ and the
/// year-numbered releases (26.x and up). The launcher double-checks with Fabric before launching.
fn fabric_version(mc: &str) -> bool {
    let mut it = mc.split('.').filter_map(|p| p.parse::<u32>().ok());
    match (it.next(), it.next()) {
        (Some(1), Some(minor)) => minor >= 14,
        (Some(major), _) => major >= 20,
        _ => false,
    }
}

impl App {
    fn version_label(&self) -> String {
        let mc = self.cfg.minecraft_version.trim();
        if self.cfg.vanilla || !fabric_version(mc) {
            format!("Minecraft {mc} · Vanilla")
        } else if self.cfg.has_coreclient_mod() {
            format!("CoreClient {mc} · Fabric")
        } else {
            format!("Minecraft {mc} · Fabric")
        }
    }

    fn set_version(&mut self, v: &str) {
        if self.cfg.minecraft_version != v {
            self.cfg.minecraft_version = v.to_string();
            if !self.recent_versions.iter().any(|r| r == v) {
                self.recent_versions.insert(0, v.to_string());
                self.recent_versions.truncate(5);
            }
            self.dirty = true;
        }
    }

    fn load_versions(&mut self, ctx: &egui::Context) {
        let (tx, rx) = channel();
        self.ver_rx = Some(rx);
        let paths = self.paths.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let list = net::client()
                .and_then(|http| crate::version::release_versions(&http, &paths))
                .unwrap_or_default();
            let _ = tx.send(list);
            ctx.request_repaint();
        });
    }

    fn drain_versions(&mut self) {
        let Some(rx) = &self.ver_rx else { return };
        if let Ok(list) = rx.try_recv() {
            self.versions = list;
            self.ver_rx = None;
        }
    }

    /// Slim icon rail on the left.
    fn rail(&mut self, ui: &mut egui::Ui) {
        let bar = ui.max_rect();
        let p = ui.painter().clone();
        p.rect_filled(bar, CornerRadius::ZERO, RAIL);
        p.line_segment([bar.right_top(), bar.right_bottom()], Stroke::new(1.0, BORDER));

        let mut y = bar.top() + 14.0;
        for (page, ic, label) in [
            (Page::Home, Icon::Home, "Home"),
            (Page::Versions, Icon::Layers, "Versions"),
            (Page::Mods, Icon::Cube, "Mods"),
            (Page::Log, Icon::Terminal, "Log"),
        ] {
            self.rail_button(ui, &p, bar, &mut y, page, ic, label);
        }
        let mut y_bottom = bar.bottom() - 14.0 - 44.0;
        self.rail_button(ui, &p, bar, &mut y_bottom, Page::Settings, Icon::Gear, "Settings");
    }

    #[allow(clippy::too_many_arguments)]
    fn rail_button(&mut self, ui: &mut egui::Ui, p: &egui::Painter, bar: Rect, y: &mut f32, page: Page, ic: Icon, label: &str) {
        let r = Rect::from_min_size(Pos2::new(bar.left() + 10.0, *y), Vec2::new(bar.width() - 20.0, 44.0));
        let resp = ui.interact(r, ui.scope_id().with(("rail", label)), Sense::click());
        let on = self.page == page;
        if on {
            p.rect_filled(r, CornerRadius::same(10), ACCENT_SOFT);
            p.rect_filled(
                Rect::from_min_max(Pos2::new(bar.left(), r.top() + 10.0), Pos2::new(bar.left() + 3.0, r.bottom() - 10.0)),
                CornerRadius::same(2),
                ACCENT,
            );
        } else if resp.hovered() {
            p.rect_filled(r, CornerRadius::same(10), CARD_HOVER);
        }
        let col = if on { ACCENT } else if resp.hovered() { TEXT } else { MUTED };
        icon(p, ic, Rect::from_center_size(r.center(), Vec2::splat(20.0)), col);
        if resp.on_hover_text(label).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.page = page;
        }
        *y += 50.0;
    }

    /// Thin bar across the top: wordmark, current page, account.
    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let bar = ui.max_rect();
        let p = ui.painter().clone();
        p.rect_filled(bar, CornerRadius::ZERO, RAIL);
        p.line_segment([bar.left_bottom(), bar.right_bottom()], Stroke::new(1.0, BORDER));

        let mut x = bar.left() + 14.0;
        if let Some(logo) = &self.logo {
            let r = Rect::from_min_size(Pos2::new(x, bar.center().y - 11.0), Vec2::splat(22.0));
            p.image(logo.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            x += 30.0;
        }
        let g = p.layout_no_wrap("CoreClient".into(), bold(14.0), TEXT);
        p.galley(Pos2::new(x, bar.center().y - g.size().y / 2.0), g.clone(), TEXT);
        x += g.size().x + 14.0;
        p.line_segment([Pos2::new(x, bar.center().y - 8.0), Pos2::new(x, bar.center().y + 8.0)], Stroke::new(1.0, BORDER));
        x += 14.0;
        let page_name = match self.page {
            Page::Home => "Home",
            Page::Versions => "Versions",
            Page::Mods => "Mods",
            Page::Settings => "Settings",
            Page::Accounts => "Accounts",
            Page::Log => "Log",
        };
        let g = p.layout_no_wrap(page_name.into(), semibold(13.0), MUTED);
        p.galley(Pos2::new(x, bar.center().y - g.size().y / 2.0), g, MUTED);

        // Account chip
        let (name, kind) = match self.store.selected() {
            Some(a) => (a.name.clone(), if a.offline { "Offline" } else { "Microsoft" }),
            None => ("Add account".to_string(), "Not signed in"),
        };
        let chip_w = 190.0;
        let chip = Rect::from_min_size(Pos2::new(bar.right() - chip_w - 12.0, bar.center().y - 15.0), Vec2::new(chip_w, 30.0));
        let resp = ui.interact(chip, ui.scope_id().with("chip"), Sense::click());
        p.rect_filled(chip, CornerRadius::same(8), if resp.hovered() || self.page == Page::Accounts { CARD_HOVER } else { CARD });
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(chip.shrink2(Vec2::new(6.0, 3.0))));
        child.horizontal_centered(|ui| {
            avatar(ui, &name, 11.0);
            ui.add_space(2.0);
            ui.label(rt_semibold(&name, 12.5).color(TEXT));
            ui.label(RichText::new(kind).size(11.0).color(MUTED));
        });
        icon(&p, Icon::Chevron, Rect::from_min_size(Pos2::new(chip.right() - 20.0, chip.center().y - 6.0), Vec2::splat(12.0)), MUTED);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.page = Page::Accounts;
        }
    }

    // ---------- home ----------

    fn home(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let full = ui.available_width();
        let side_w = 300.0;
        let two_cols = full > 940.0;
        let main_w = if two_cols { full - side_w - 20.0 } else { full };

        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(main_w);
                self.greeting(ui);
                ui.add_space(12.0);
                self.hero(ui, ctx, main_w);
                ui.add_space(22.0);
                self.news_cards(ui, main_w);
            });
            if two_cols {
                ui.add_space(20.0);
                ui.vertical(|ui| {
                    ui.set_width(side_w);
                    self.side_panel(ui);
                });
            }
        });
    }

    fn greeting(&mut self, ui: &mut egui::Ui) {
        let name = self.store.selected().map(|a| a.name.clone()).unwrap_or_else(|| "player".into());
        ui.horizontal(|ui| {
            ui.label(RichText::new("Welcome back,").size(17.0).color(MUTED));
            ui.label(rt_bold(&name, 17.0).color(TEXT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (text, dot) = if self.running {
                    ("In game".to_string(), GOOD)
                } else if self.busy {
                    (self.stage.clone(), ACCENT)
                } else {
                    ("Ready".to_string(), GOOD)
                };
                ui.label(rt_semibold(text, 13.0).color(TEXT));
                let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.5, dot);
            });
        });
    }

    /// The art card with the launch button in the middle.
    fn hero(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, width: f32) {
        let height = 300.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        let p = ui.painter().with_clip_rect(rect);

        if let Some(bg) = &self.bg {
            let [tw, th] = bg.resolution();
            let (tw, th) = (tw as f32, th as f32);
            let scale = (rect.width() / tw).max(rect.height() / th);
            let (vw, vh) = (rect.width() / scale / tw, rect.height() / scale / th);
            let uv = Rect::from_min_max(
                Pos2::new((1.0 - vw) / 2.0, (1.0 - vh) * 0.45),
                Pos2::new((1.0 + vw) / 2.0, (1.0 - vh) * 0.45 + vh),
            );
            egui::Image::from_texture(bg)
                .uv(uv)
                .corner_radius(CornerRadius::same(16))
                .paint_at(ui, rect);
        } else {
            p.rect_filled(rect, CornerRadius::same(16), CARD);
        }
        // Soft darkening so the button pops, stronger at the bottom.
        p.rect_filled(rect, CornerRadius::same(16), Color32::from_rgba_unmultiplied(10, 11, 12, 90));
        let shade = |a: u8| Color32::from_rgba_unmultiplied(10, 11, 12, a);
        let lower = Rect::from_min_max(Pos2::new(rect.left(), rect.center().y), rect.max);
        gradient_rect(&p, lower.shrink2(Vec2::new(0.0, 0.0)), shade(0), shade(0), shade(150), shade(150));
        p.rect_stroke(rect, CornerRadius::same(16), Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);

        // Launch button: main part + a version dropdown segment.
        let bw = 320.0;
        let bh = 66.0;
        let btn = Rect::from_center_size(rect.center() - Vec2::new(0.0, 10.0), Vec2::new(bw, bh));
        let main = Rect::from_min_max(btn.min, Pos2::new(btn.right() - 52.0, btn.bottom()));
        let drop = Rect::from_min_max(Pos2::new(btn.right() - 52.0, btn.top()), btn.max);
        let enabled = !self.busy || self.running;
        let main_resp = ui.interact(main, ui.scope_id().with("launch"), if enabled { Sense::click() } else { Sense::hover() });
        let drop_resp = ui.interact(drop, ui.scope_id().with("launch_drop"), if self.busy { Sense::hover() } else { Sense::click() });

        let base = if self.running { BAD } else if !enabled { Color32::from_rgb(64, 66, 72) } else { ACCENT };
        let hot = if self.running { Color32::from_rgb(232, 104, 96) } else { ACCENT_HOT };
        p.rect_filled(main, CornerRadius { nw: 14, sw: 14, ne: 0, se: 0 }, if main_resp.hovered() && enabled { hot } else { base });
        p.rect_filled(drop, CornerRadius { nw: 0, sw: 0, ne: 14, se: 14 }, if drop_resp.hovered() && !self.busy { hot } else { base });
        p.line_segment(
            [Pos2::new(drop.left(), drop.top() + 12.0), Pos2::new(drop.left(), drop.bottom() - 12.0)],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 60)),
        );
        let fg = Color32::WHITE;
        let title = if self.running {
            "STOP GAME"
        } else if self.busy {
            "LAUNCHING…"
        } else {
            "LAUNCH GAME"
        };
        p.text(main.center() - Vec2::new(0.0, 9.0), Align2::CENTER_CENTER, title, bold(21.0), fg);
        p.text(
            main.center() + Vec2::new(0.0, 14.0),
            Align2::CENTER_CENTER,
            self.version_label(),
            semibold(12.0),
            Color32::from_rgba_unmultiplied(255, 255, 255, 190),
        );
        icon(&p, Icon::Chevron, Rect::from_center_size(drop.center(), Vec2::splat(16.0)), fg);

        if enabled && main_resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            if self.running {
                self.stop.store(true, Ordering::Relaxed);
            } else {
                self.start_play(ctx, true);
            }
        }
        if !self.busy && drop_resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.ver_popup = !self.ver_popup;
        }

        // Progress under the button while preparing.
        if self.busy && !self.running {
            let frac = self.progress.and_then(|(d, t)| (t > 0).then(|| d as f32 / t as f32));
            let pr = Rect::from_min_size(Pos2::new(btn.left(), btn.bottom() + 16.0), Vec2::new(bw, 22.0));
            let mut pui = ui.new_child(egui::UiBuilder::new().max_rect(pr));
            progress_bar(&mut pui, frac, bw);
            let extra = self.progress.map(|(d, t)| format!("  {d}/{t}")).unwrap_or_default();
            p.text(
                Pos2::new(btn.center().x, btn.bottom() + 36.0),
                Align2::CENTER_CENTER,
                format!("{}{extra}", self.stage),
                FontId::proportional(12.0),
                Color32::from_rgb(220, 224, 232),
            );
        }

        // Settings cog in the corner.
        let cog = Rect::from_min_size(rect.right_bottom() - Vec2::new(46.0, 46.0), Vec2::splat(32.0));
        let cog_resp = ui.interact(cog, ui.scope_id().with("hero_cog"), Sense::click());
        p.rect_filled(cog, CornerRadius::same(8), Color32::from_rgba_unmultiplied(12, 13, 14, if cog_resp.hovered() { 230 } else { 170 }));
        icon(&p, Icon::Gear, cog.shrink(8.0), TEXT);
        if cog_resp.on_hover_text("Launch settings").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.page = Page::Settings;
        }

        // Badge in the top-left corner: what will start.
        let badge_text = if self.cfg.has_coreclient_mod() && !self.cfg.vanilla { "CoreClient HUD on" } else { "No CoreClient HUD on this version" };
        let g = p.layout_no_wrap(badge_text.into(), semibold(11.5), TEXT);
        let badge = Rect::from_min_size(rect.min + Vec2::new(16.0, 16.0), g.size() + Vec2::new(18.0, 10.0));
        p.rect_filled(badge, CornerRadius::same(8), Color32::from_rgba_unmultiplied(12, 13, 14, 180));
        p.circle_filled(Pos2::new(badge.left() + 9.0, badge.center().y), 3.0, if self.cfg.has_coreclient_mod() && !self.cfg.vanilla { GOOD } else { MUTED });
        p.galley(Pos2::new(badge.left() + 15.0, badge.top() + 5.0), g, TEXT);

        if self.ver_popup {
            self.version_popup(ctx, Pos2::new(drop.right() - 240.0, btn.bottom() + 8.0));
        }
    }

    /// Quick version picker under the launch button.
    fn version_popup(&mut self, ctx: &egui::Context, at: Pos2) {
        let mut close = false;
        let mut pick: Option<String> = None;
        let area = egui::Area::new(egui::Id::unique("ver_popup"))
            .order(egui::Order::Foreground)
            .fixed_pos(at)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(Color32::from_rgb(26, 27, 30))
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(224.0);
                        ui.label(eyebrow("Recent"));
                        let mut quick: Vec<String> = vec![crate::config::DEFAULT_MC_VERSION.to_string()];
                        for v in self.recent_versions.iter().chain(self.versions.iter().take(4)) {
                            if !quick.contains(v) {
                                quick.push(v.clone());
                            }
                        }
                        if !quick.iter().any(|v| v == "1.8.9") {
                            quick.push("1.8.9".into());
                        }
                        for v in quick.iter().take(8) {
                            let on = self.cfg.minecraft_version == *v;
                            let tag = if v.starts_with("26.1") { "CoreClient" } else if fabric_version(v) { "Fabric" } else { "Vanilla" };
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(224.0, 30.0), Sense::click());
                            let p = ui.painter();
                            if on {
                                p.rect_filled(r, CornerRadius::same(8), ACCENT_SOFT);
                            } else if resp.hovered() {
                                p.rect_filled(r, CornerRadius::same(8), CARD_HOVER);
                            }
                            p.text(r.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, v, semibold(13.0), if on { ACCENT } else { TEXT });
                            p.text(r.right_center() - Vec2::new(10.0, 0.0), Align2::RIGHT_CENTER, tag, FontId::proportional(11.0), MUTED);
                            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                pick = Some(v.clone());
                            }
                        }
                        ui.add_space(4.0);
                        if ui.add_sized([224.0, 28.0], egui::Button::new("All versions…")).clicked() {
                            close = true;
                            self.page = Page::Versions;
                        }
                    });
            });
        if let Some(v) = pick {
            self.set_version(&v);
            close = true;
        }
        if area.response.clicked_elsewhere() && !close {
            // A click outside closes it (the dropdown button toggles it itself).
            let pointer = ctx.input(|i| i.pointer.interact_pos());
            if pointer.is_some_and(|pos| !area.response.rect.expand(40.0).contains(pos)) {
                close = true;
            }
        }
        if close {
            self.ver_popup = false;
        }
    }

    /// Release notes from GitHub as cards.
    fn news_cards(&mut self, ui: &mut egui::Ui, width: f32) {
        ui.horizontal(|ui| {
            ui.label(rt_bold("What's new", 17.0).color(TEXT));
            if let Some(repo) = updater::normalize_repo(&self.cfg.update_repo) {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.link(RichText::new("All releases").size(12.5).color(MUTED)).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(format!("https://github.com/{repo}/releases")));
                    }
                });
            }
        });
        ui.add_space(8.0);

        let items: Vec<updater::NewsItem> = if self.news_items.is_empty() {
            let (title, notes) = self.news.clone().unwrap_or_else(|| {
                (
                    format!("CoreClient {}", updater::CURRENT),
                    "Set your GitHub repo in Settings to see release notes here.".into(),
                )
            });
            vec![updater::NewsItem { version: updater::CURRENT.into(), title, notes, date: String::new() }]
        } else {
            self.news_items.clone()
        };

        let gap = 14.0;
        let cols = if width > 620.0 { 2 } else { 1 };
        let card_w = (width - gap * (cols as f32 - 1.0)) / cols as f32;
        let repo = updater::normalize_repo(&self.cfg.update_repo);
        for row in items.chunks(cols) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (i, item) in row.iter().enumerate() {
                    let resp = news_card(ui, item, card_w, i);
                    if let Some(repo) = &repo
                        && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
                    {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(format!(
                            "https://github.com/{repo}/releases/tag/v{}",
                            item.version
                        )));
                    }
                }
            });
            ui.add_space(gap);
        }
    }

    /// Right column: what's about to launch, controls, folders.
    fn side_panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(42.0);
        panel_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(eyebrow("Your setup"));
            ui.add_space(6.0);
            let mc = self.cfg.minecraft_version.clone();
            let loader = if self.cfg.vanilla || !fabric_version(&mc) { "Vanilla".to_string() } else { "Fabric".to_string() };
            let mods = if loader == "Vanilla" {
                "None".to_string()
            } else {
                let n = 1 + self.cfg.modrinth_mods.len() + usize::from(self.cfg.has_coreclient_mod());
                format!("{n} mods")
            };
            let rows = [
                ("Version", mc.clone()),
                ("Loader", loader),
                ("Mods", mods),
                ("Memory", format!("{:.1} GB", self.cfg.memory_mb as f32 / 1024.0)),
                ("HUD", if self.cfg.has_coreclient_mod() && !self.cfg.vanilla { "CoreClient".into() } else { "Not on this version".into() }),
                ("Optimizer", crate::optimizer::Preset::from_config(&self.cfg.optimizer).label().to_string()),
            ];
            for (k, v) in rows {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(k).size(13.0).color(MUTED));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(rt_semibold(v, 13.0).color(TEXT));
                    });
                });
            }
            ui.add_space(6.0);
            if ui.add_sized([ui.available_width(), 30.0], egui::Button::new("Change version")).clicked() {
                self.page = Page::Versions;
            }
        });
        ui.add_space(14.0);
        panel_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mc = self.cfg.minecraft_version.clone();
            ui.label(eyebrow(&format!("Mods for {mc}")));
            ui.add_space(4.0);
            if self.cfg.vanilla || !fabric_version(&mc) {
                ui.label(RichText::new("This version starts without mods.").size(13.0).color(MUTED));
            } else {
                let list = self.cfg.mods_for_version();
                let mut remove = None;
                let mut names: Vec<(String, Option<String>)> = vec![("Fabric API".into(), None)];
                if self.cfg.has_coreclient_mod() {
                    names.push(("CoreClient".into(), None));
                }
                for slug in &list {
                    let name = RECOMMENDED
                        .iter()
                        .find(|(s, _, _)| s == slug)
                        .map(|(_, n, _)| n.to_string())
                        .unwrap_or_else(|| slug.clone());
                    names.push((name, Some(slug.clone())));
                }
                for (name, slug) in names {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(name).size(13.0).color(TEXT));
                        if let Some(slug) = slug {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui
                                    .add(egui::Button::new(RichText::new("×").size(13.0).color(MUTED)).frame(false))
                                    .on_hover_text("Remove")
                                    .clicked()
                                {
                                    remove = Some(slug);
                                }
                            });
                        }
                    });
                }
                if let Some(slug) = remove {
                    self.cfg.mods_for_version_mut().retain(|m| m != &slug);
                    self.dirty = true;
                }
                ui.add_space(6.0);
                if ui
                    .add_sized([ui.available_width(), 30.0], egui::Button::new(RichText::new("Add mods from Modrinth").color(Color32::WHITE)).fill(ACCENT))
                    .clicked()
                {
                    self.page = Page::Mods;
                }
            }
        });
        ui.add_space(14.0);
        panel_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(eyebrow("Folders"));
            ui.add_space(4.0);
            let game = self.paths.instance(&self.cfg.instance_for_version());
            ui.horizontal_wrapped(|ui| {
                for (label, dir) in [
                    ("Game", game.clone()),
                    ("Screenshots", game.join("screenshots")),
                    ("Worlds", game.join("saves")),
                    ("Mods", game.join("mods")),
                ] {
                    if ui.button(label).clicked() {
                        let _ = std::fs::create_dir_all(&dir);
                        let _ = open::that(dir);
                    }
                }
            });
        });
    }

    // ---------- versions page ----------

    fn versions_page(&mut self, ui: &mut egui::Ui) {
        section_title(ui, "Versions", "Pick the Minecraft version to launch. Each version keeps its own mods and settings.");
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.ver_search)
                    .hint_text("Search, e.g. 1.21 or 1.8.9")
                    .desired_width(260.0),
            );
            ui.add_space(16.0);
            if switch(ui, &mut self.cfg.vanilla).changed() {
                self.dirty = true;
            }
            ui.label(RichText::new("Launch without mods (vanilla)").color(TEXT));
        });
        ui.add_space(12.0);

        if self.versions.is_empty() {
            ui.label(RichText::new(if self.ver_rx.is_some() { "Loading the version list…" } else { "Couldn't load the version list. Check your connection." }).color(MUTED));
            if self.ver_rx.is_none() && ui.button("Try again").clicked() {
                let ctx = ui.ctx().clone();
                self.load_versions(&ctx);
            }
            return;
        }

        let q = self.ver_search.trim().to_lowercase();
        let list: Vec<String> = self.versions.iter().filter(|v| q.is_empty() || v.contains(&q)).cloned().collect();
        let mut pick = None;
        let w = ui.available_width();
        let cols = if w > 760.0 { 3 } else { 2 };
        let gap = 10.0;
        let cell_w = (w - gap * (cols as f32 - 1.0)) / cols as f32;
        for row in list.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for v in row {
                    let on = self.cfg.minecraft_version == *v;
                    let (tag, tag_col) = if v.starts_with("26.1") {
                        ("CoreClient HUD", ACCENT)
                    } else if fabric_version(v) {
                        ("Fabric", GOOD)
                    } else {
                        ("Vanilla", MUTED)
                    };
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(cell_w, 48.0), Sense::click());
                    let p = ui.painter();
                    p.rect_filled(r, CornerRadius::same(10), if on { ACCENT_SOFT } else if resp.hovered() { CARD_HOVER } else { CARD });
                    p.rect_stroke(r, CornerRadius::same(10), Stroke::new(1.0, if on { ACCENT } else { BORDER }), egui::StrokeKind::Inside);
                    p.text(r.left_center() + Vec2::new(14.0, 0.0), Align2::LEFT_CENTER, v, bold(15.0), if on { ACCENT } else { TEXT });
                    let g = p.layout_no_wrap(tag.into(), semibold(11.0), tag_col);
                    let pill = Rect::from_min_size(
                        Pos2::new(r.right() - 14.0 - g.size().x - 14.0, r.center().y - 10.0),
                        Vec2::new(g.size().x + 14.0, 20.0),
                    );
                    p.rect_filled(pill, CornerRadius::same(10), tag_col.gamma_multiply(0.18));
                    p.galley(Pos2::new(pill.left() + 7.0, pill.center().y - g.size().y / 2.0), g, tag_col);
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        pick = Some(v.clone());
                    }
                }
            });
            ui.add_space(gap);
        }
        if let Some(v) = pick {
            self.set_version(&v);
            self.page = Page::Home;
        }
    }
}

/// One news card: version pill, title, date and the first line of the notes. Flat, no banner.
fn news_card(ui: &mut egui::Ui, item: &updater::NewsItem, width: f32, index: usize) -> egui::Response {
    let height = 112.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let p = ui.painter().with_clip_rect(rect);
    p.rect_filled(rect, CornerRadius::same(12), if resp.hovered() { CARD_HOVER } else { CARD });
    p.rect_stroke(rect, CornerRadius::same(12), Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);

    let x = rect.left() + 16.0;
    let mut y = rect.top() + 16.0;
    // Version pill; the newest release gets the accent.
    let pill_col = if index == 0 { ACCENT } else { MUTED };
    let g = p.layout_no_wrap(format!("v{}", item.version), semibold(11.5), pill_col);
    let pill = Rect::from_min_size(Pos2::new(x, y), g.size() + Vec2::new(14.0, 6.0));
    p.rect_filled(pill, CornerRadius::same(6), pill_col.gamma_multiply(0.16));
    p.galley(Pos2::new(pill.left() + 7.0, pill.top() + 3.0), g, pill_col);
    if !item.date.is_empty() {
        p.text(
            Pos2::new(rect.right() - 16.0, pill.center().y),
            Align2::RIGHT_CENTER,
            &item.date,
            FontId::proportional(12.0),
            MUTED,
        );
    }
    y = pill.bottom() + 10.0;

    let title = p.layout_no_wrap(item.title.clone(), semibold(15.0), TEXT);
    p.galley(Pos2::new(x, y), title, TEXT);
    y += 22.0;
    let first = item
        .notes
        .lines()
        .map(|l| l.trim_start_matches(['#', '*', '-', ' ']).trim())
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let g = p.layout(first.to_string(), FontId::proportional(12.5), MUTED, width - 32.0);
    p.galley(Pos2::new(x, y), g, MUTED);
    resp
}

// ---------- optimizer + import ----------

impl App {
    fn optimizer_card(&mut self, ui: &mut egui::Ui) {
        use crate::optimizer::{self, Preset};
        let game = self.paths.instance(&self.cfg.instance_for_version());
        let preset = Preset::from_config(&self.cfg.optimizer);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(eyebrow("Optimizer"));
            ui.label(
                RichText::new(
                    "Works like the optimizers in other clients: performance mods, tuned Java, higher game priority and lighter video settings.",
                )
                .color(MUTED),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                for p in [Preset::Off, Preset::Balanced, Preset::MaxFps] {
                    let on = preset == p;
                    let btn = egui::Button::new(RichText::new(p.label()).color(if on { Color32::WHITE } else { TEXT }))
                        .fill(if on { ACCENT } else { CARD_HOVER })
                        .min_size(Vec2::new(110.0, 30.0));
                    if ui.add(btn).clicked() && !on {
                        self.cfg.optimizer = p.as_config().into();
                        self.opt_msg = None;
                        self.dirty = true;
                    }
                }
            });
            ui.add_space(8.0);
            if preset == Preset::Off {
                ui.label(RichText::new("Off: the game starts with only your own mods and settings.").color(MUTED));
                return;
            }
            let mods: Vec<&str> = optimizer::PERF_MODS.iter().map(|(_, n, _)| *n).collect();
            for line in [
                format!("Adds performance mods: {}", mods.join(", ")),
                "Tunes Java's memory cleanup and starts the game at above-normal priority".to_string(),
                if preset == Preset::MaxFps {
                    "Video: render distance 8, fast graphics, minimal particles, no clouds, no smooth lighting".to_string()
                } else {
                    "Video: render distance 12, fewer particles, fast clouds, no entity shadows".to_string()
                },
            ] {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("✓").color(GOOD));
                    ui.add(egui::Label::new(RichText::new(line).size(13.0).color(TEXT)).wrap());
                });
            }
            if !fabric_version(&self.cfg.minecraft_version) || self.cfg.vanilla {
                ui.label(RichText::new("This version runs without Fabric, so only the Java and video parts apply.").size(12.0).color(MUTED));
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let label = format!("Apply {} video settings", preset.label());
                if ui.add(egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(ACCENT)).clicked() {
                    self.opt_msg = Some(match optimizer::apply(&game, preset) {
                        Ok(n) => (true, format!("Applied {n} video settings to Minecraft {}. Your old settings are backed up.", self.cfg.minecraft_version)),
                        Err(e) => (false, format!("Couldn't apply: {e:#}")),
                    });
                }
                if optimizer::has_backup(&game) && ui.button("Restore my old video settings").clicked() {
                    self.opt_msg = Some(match optimizer::restore(&game) {
                        Ok(_) => (true, "Restored your settings from before the optimizer.".into()),
                        Err(e) => (false, format!("Couldn't restore: {e:#}")),
                    });
                }
            });
            if let Some((ok, msg)) = &self.opt_msg {
                ui.label(RichText::new(msg).size(12.5).color(if *ok { GOOD } else { BAD }));
            }
            ui.label(RichText::new("Video settings change only when you press Apply, never on their own.").size(12.0).color(MUTED));
        });
    }

    fn import_card(&mut self, ui: &mut egui::Ui) {
        use crate::importer;
        if self.import_sources.is_none() {
            self.import_sources = Some(importer::find_sources(&self.paths.root));
        }
        let mc = self.cfg.minecraft_version.clone();
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(eyebrow("Import from another launcher"));
            ui.label(
                RichText::new(format!(
                    "Copy your keybinds, video settings, server list and packs into Minecraft {mc}. Your current files are backed up first."
                ))
                .color(MUTED),
            );
            ui.add_space(8.0);

            let sources = self.import_sources.clone().unwrap_or_default();
            if sources.is_empty() {
                ui.label(RichText::new("No other launchers found. You can paste a game folder below.").color(MUTED));
            }
            for (i, s) in sources.iter().enumerate() {
                let on = self.import_sel == Some(i);
                let mut bits = vec![];
                if s.has_options {
                    bits.push("settings".to_string());
                }
                if s.has_servers {
                    bits.push("servers".to_string());
                }
                if s.resource_packs > 0 {
                    bits.push(format!("{} resource packs", s.resource_packs));
                }
                if s.shader_packs > 0 {
                    bits.push(format!("{} shaders", s.shader_packs));
                }
                let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 42.0), Sense::click());
                let p = ui.painter();
                p.rect_filled(r, CornerRadius::same(8), if on { ACCENT_SOFT } else if resp.hovered() { CARD_HOVER } else { Color32::TRANSPARENT });
                p.rect_stroke(r, CornerRadius::same(8), Stroke::new(1.0, if on { ACCENT } else { BORDER }), egui::StrokeKind::Inside);
                p.circle_stroke(Pos2::new(r.left() + 16.0, r.center().y), 6.0, Stroke::new(1.5, if on { ACCENT } else { MUTED }));
                if on {
                    p.circle_filled(Pos2::new(r.left() + 16.0, r.center().y), 3.0, ACCENT);
                }
                p.text(Pos2::new(r.left() + 32.0, r.top() + 13.0), Align2::LEFT_CENTER, &s.label, semibold(13.5), TEXT);
                p.text(Pos2::new(r.left() + 32.0, r.top() + 29.0), Align2::LEFT_CENTER, bits.join(" · "), FontId::proportional(11.5), MUTED);
                if resp.on_hover_text(s.dir.to_string_lossy()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.import_sel = Some(i);
                    self.import_msg = None;
                }
                ui.add_space(4.0);
            }

            ui.horizontal(|ui| {
                let w = ui.available_width() - 110.0;
                ui.add(egui::TextEdit::singleline(&mut self.import_path).hint_text("Or paste a game folder, e.g. C:\\Users\\you\\AppData\\Roaming\\.minecraft").desired_width(w));
                if ui.button("Use folder").clicked() {
                    let dir = PathBuf::from(self.import_path.trim().trim_matches('"'));
                    match importer::inspect("Your folder", &dir) {
                        Some(src) => {
                            let list = self.import_sources.get_or_insert_with(Vec::new);
                            list.push(src);
                            self.import_sel = Some(list.len() - 1);
                            self.import_msg = None;
                        }
                        None => self.import_msg = Some((false, "That folder has no options.txt or servers.dat.".into())),
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.import_what.options, "Settings and keybinds");
                ui.checkbox(&mut self.import_what.servers, "Server list");
                ui.checkbox(&mut self.import_what.resource_packs, "Resource packs");
                ui.checkbox(&mut self.import_what.shader_packs, "Shader packs");
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let chosen = self.import_sel.and_then(|i| self.import_sources.as_ref().and_then(|l| l.get(i)).cloned());
                let btn = egui::Button::new(RichText::new("Import").color(Color32::WHITE)).fill(ACCENT).min_size(Vec2::new(100.0, 28.0));
                if ui.add_enabled(chosen.is_some(), btn).clicked()
                    && let Some(src) = chosen
                {
                    let to = self.paths.instance(&self.cfg.instance_for_version());
                    self.import_msg = Some(match importer::import(&src.dir, &to, self.import_what) {
                        Ok(m) => (true, format!("{m} from {}.", src.label)),
                        Err(e) => (false, format!("Couldn't import: {e:#}")),
                    });
                }
                if ui.button("Scan again").clicked() {
                    self.import_sources = None;
                    self.import_sel = None;
                }
            });
            if let Some((ok, msg)) = &self.import_msg {
                ui.label(RichText::new(msg).size(12.5).color(if *ok { GOOD } else { BAD }));
            }
            ui.label(
                RichText::new("HUD layouts from Lunar, Feather or Badlion use their own private formats, so they can't be imported.")
                    .size(12.0)
                    .color(MUTED),
            );
        });
    }
}
