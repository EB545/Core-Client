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
/// Small heading for a group of controls.
fn eyebrow(t: &str) -> RichText {
    RichText::new(t).font(semibold(14.0)).color(TEXT)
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
    /// Minecraft heads of signed-in accounts, by UUID.
    heads: std::collections::HashMap<String, egui::TextureHandle>,
    heads_asked: std::collections::HashSet<String>,
    heads_tx: std::sync::mpsc::Sender<(String, Vec<u8>)>,
    heads_rx: Receiver<(String, Vec<u8>)>,
    /// The selected version's title-screen panorama, read from its client jar.
    pano: Option<(String, egui::TextureHandle)>,
    pano_rx: Option<Receiver<(String, Option<egui::ColorImage>)>>,
    pano_tried: std::collections::HashSet<String>,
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
    let (heads_tx, heads_rx) = channel();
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
        heads: Default::default(),
        heads_asked: Default::default(),
        heads_tx,
        heads_rx,
        pano: None,
        pano_rx: None,
        pano_tried: Default::default(),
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
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(16))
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

/// A Minecraft account's head: the real skin for Microsoft accounts (once it has loaded), otherwise the
/// first letter of the name. UUIDs that still need fetching are added to `wanted`.
fn head(
    ui: &mut egui::Ui,
    heads: &std::collections::HashMap<String, egui::TextureHandle>,
    wanted: &mut Vec<String>,
    acc: &crate::auth::Account,
    size: f32,
) {
    if !acc.offline && !acc.uuid.is_empty() {
        if let Some(tex) = heads.get(&acc.uuid) {
            ui.add(egui::Image::from_texture(tex).fit_to_exact_size(Vec2::splat(size)).corner_radius(CornerRadius::same(3)));
            return;
        }
        wanted.push(acc.uuid.clone());
    }
    avatar(ui, &acc.name, size / 2.0);
}

impl App {
    fn fetch_heads(&mut self, ctx: &egui::Context, wanted: Vec<String>) {
        for uuid in wanted {
            if !self.heads_asked.insert(uuid.clone()) {
                continue;
            }
            let tx = self.heads_tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let url = format!("https://mc-heads.net/avatar/{}/64", uuid.replace('-', ""));
                let bytes = net::client()
                    .ok()
                    .and_then(|http| http.get(&url).send().ok())
                    .filter(|r| r.status().is_success())
                    .and_then(|r| r.bytes().ok());
                if let Some(b) = bytes {
                    let _ = tx.send((uuid, b.to_vec()));
                    ctx.request_repaint();
                }
            });
        }
    }

    fn drain_heads(&mut self, ctx: &egui::Context) {
        while let Ok((uuid, bytes)) = self.heads_rx.try_recv() {
            if let Ok(img) = image::load_from_memory(&bytes) {
                let rgba = img.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let ci = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                // Nearest-neighbour keeps the pixels sharp.
                let tex = ctx.load_texture(format!("head-{uuid}"), ci, egui::TextureOptions::NEAREST);
                self.heads.insert(uuid, tex);
            }
        }
    }
}

fn avatar(ui: &mut egui::Ui, name: &str, radius: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(radius * 2.0), Sense::hover());
    let hue = name.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32)) % 360;
    let color: Color32 = egui::ecolor::Hsva::new(hue as f32 / 360.0, 0.35, 0.55, 1.0).into();
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(3), color);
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
    ui.label(rt_bold(title, 22.0));
    if !subtitle.is_empty() {
        ui.label(RichText::new(subtitle).size(13.0).color(MUTED));
    }
    ui.add_space(14.0);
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
        section_title(ui, "Mods", &format!("For Minecraft {mc}. Downloaded from Modrinth when you press Play."));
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
        section_title(ui, "Settings", "");
        self.optimizer_card(ui);
        ui.add_space(6.0);
        self.import_card(ui);
        ui.add_space(6.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(eyebrow("Game"));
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
            ui.label(eyebrow("Updates"));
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
            ui.label(eyebrow("Advanced"));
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
        section_title(ui, "Accounts", "");
        let mut wanted: Vec<String> = vec![];

        if let Some((url, code)) = self.device_code.clone() {
            card().stroke(Stroke::new(1.5, ACCENT)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(eyebrow("Sign in with Microsoft"));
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
                        head(ui, &self.heads, &mut wanted, a, 36.0);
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
                ui.label(eyebrow("Microsoft account"));
                ui.label(RichText::new("For online servers. Needs an Azure client id (README).").color(MUTED));
                if ui.add_enabled(!self.busy, egui::Button::new("Sign in with Microsoft")).clicked() {
                    self.start_login(ctx);
                }
            });
            card().show(&mut cols[1], |ui| {
                ui.set_width(ui.available_width());
                ui.label(eyebrow("Offline account"));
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
        self.fetch_heads(ctx, wanted);
    }

    fn log_page(&mut self, ui: &mut egui::Ui) {
        section_title(ui, "Log", "Output from the last launch.");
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
        self.drain_heads(ctx);
        self.drain_pano(ctx);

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
            p.rect_filled(
                Rect::from_min_max(Pos2::new(bar.left(), r.top() + 12.0), Pos2::new(bar.left() + 2.0, r.bottom() - 12.0)),
                CornerRadius::same(1),
                TEXT,
            );
        }
        let col = if on { TEXT } else if resp.hovered() { Color32::from_rgb(200, 203, 209) } else { Color32::from_rgb(110, 113, 120) };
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
        let g = p.layout_no_wrap("CoreClient".into(), semibold(14.0), TEXT);
        p.galley(Pos2::new(x, bar.center().y - g.size().y / 2.0), g.clone(), TEXT);

        // Account chip
        let (name, kind) = match self.store.selected() {
            Some(a) => (a.name.clone(), if a.offline { "Offline" } else { "Microsoft" }),
            None => ("Add account".to_string(), "Not signed in"),
        };
        let selected = self.store.selected().cloned();
        let mut wanted = vec![];
        let chip_w = 190.0;
        let chip = Rect::from_min_size(Pos2::new(bar.right() - chip_w - 12.0, bar.center().y - 15.0), Vec2::new(chip_w, 30.0));
        let resp = ui.interact(chip, ui.scope_id().with("chip"), Sense::click());
        if resp.hovered() || self.page == Page::Accounts {
            p.rect_filled(chip, CornerRadius::same(6), CARD);
        }
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(chip.shrink2(Vec2::new(6.0, 3.0))));
        child.horizontal_centered(|ui| {
            match &selected {
                Some(a) => head(ui, &self.heads, &mut wanted, a, 22.0),
                None => avatar(ui, &name, 11.0),
            }
            ui.add_space(2.0);
            ui.label(rt_semibold(&name, 12.5).color(TEXT));
            ui.label(RichText::new(kind).size(11.0).color(MUTED));
        });
        icon(&p, Icon::Chevron, Rect::from_min_size(Pos2::new(chip.right() - 20.0, chip.center().y - 6.0), Vec2::splat(12.0)), MUTED);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.page = Page::Accounts;
        }
        let ctx = ui.ctx().clone();
        self.fetch_heads(&ctx, wanted);
    }

    // ---------- home ----------

    fn home(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let full = ui.available_width();
        self.hero(ui, ctx, full);
        ui.add_space(28.0);
        let side_w = 280.0;
        let two_cols = full > 860.0;
        let gap = 40.0;
        // horizontal_top adds item spacing between the columns; leave room for it.
        let main_w = if two_cols { full - side_w - gap - ui.spacing().item_spacing.x * 2.0 } else { full };
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(main_w);
                self.release_notes(ui);
            });
            if two_cols {
                ui.add_space(gap);
                ui.vertical(|ui| {
                    ui.set_width(side_w);
                    self.home_side(ui);
                });
            }
        });
    }

    /// Header art with the title bottom-left and Play bottom-right, like a game's page in a store.
    fn hero(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, width: f32) {
        let height = 320.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        let p = ui.painter().with_clip_rect(rect);
        let radius = CornerRadius::same(10);

        let mc_now = self.cfg.minecraft_version.trim().to_string();
        self.request_pano(ctx, &mc_now);
        if let Some((_, pano)) = self.pano.as_ref().filter(|(v, _)| *v == mc_now) {
            // The strip holds the 360-degree ring twice, so a window of up to half its width always fits.
            let [tw, th] = pano.resolution();
            let aspect = rect.width() / rect.height();
            let mut vw = aspect * th as f32 / tw as f32;
            let mut vh = 1.0;
            if vw > 0.5 {
                vh = 0.5 / vw;
                vw = 0.5;
            }
            // One full turn every three minutes, like the title screen.
            let t = ctx.input(|i| i.time);
            let u0 = ((t / 180.0).fract() * 0.5) as f32;
            let y0 = (1.0 - vh) / 2.0;
            let uv = Rect::from_min_max(Pos2::new(u0, y0), Pos2::new(u0 + vw, y0 + vh));
            egui::Image::from_texture(pano).uv(uv).corner_radius(radius).paint_at(ui, rect);
            if self.page == Page::Home {
                ctx.request_repaint_after(std::time::Duration::from_millis(33));
            }
        } else if let Some(bg) = &self.bg {
            let [tw, th] = bg.resolution();
            let (tw, th) = (tw as f32, th as f32);
            let scale = (rect.width() / tw).max(rect.height() / th);
            let (vw, vh) = (rect.width() / scale / tw, rect.height() / scale / th);
            let uv = Rect::from_min_max(
                Pos2::new((1.0 - vw) / 2.0, (1.0 - vh) * 0.4),
                Pos2::new((1.0 + vw) / 2.0, (1.0 - vh) * 0.4 + vh),
            );
            egui::Image::from_texture(bg).uv(uv).corner_radius(radius).paint_at(ui, rect);
        } else {
            p.rect_filled(rect, radius, CARD);
        }
        // Fade to the page color at the bottom so the text sits on a calm area.
        let fade_top = rect.top() + rect.height() * 0.35;
        let c = |a: u8| Color32::from_rgba_unmultiplied(16, 17, 19, a);
        gradient_rect(&p, Rect::from_min_max(Pos2::new(rect.left(), fade_top), rect.max), c(0), c(0), c(235), c(235));

        // Title + details, bottom-left
        let mc = self.cfg.minecraft_version.trim().to_string();
        let vanilla = self.cfg.vanilla || !fabric_version(&mc);
        let (title, kicker) = if self.cfg.has_coreclient_mod() && !vanilla {
            ("CoreClient".to_string(), format!("Minecraft {mc}"))
        } else {
            (format!("Minecraft {mc}"), "Version".to_string())
        };
        let details = if self.busy && !self.running {
            let extra = self.progress.map(|(d, t)| format!("  {d}/{t}")).unwrap_or_default();
            format!("{}{extra}", self.stage)
        } else if self.running {
            "Running".to_string()
        } else if vanilla {
            "Vanilla, no mods".to_string()
        } else {
            let own = self.cfg.mods_for_version();
            let opt = crate::optimizer::Preset::from_config(&self.cfg.optimizer);
            let extra = if opt == crate::optimizer::Preset::Off {
                0
            } else {
                crate::optimizer::PERF_MODS.iter().filter(|(s, _, _)| !own.iter().any(|m| m == s)).count()
            };
            let mods = own.len() + extra + 1 + usize::from(self.cfg.has_coreclient_mod());
            let mut d = format!("Fabric · {mods} mods");
            if opt != crate::optimizer::Preset::Off {
                d.push_str(&format!(" · Optimizer {}", opt.label().to_lowercase()));
            }
            d
        };
        let left = rect.left() + 28.0;
        let base = rect.bottom() - 28.0;
        p.text(Pos2::new(left, base), Align2::LEFT_BOTTOM, &details, FontId::proportional(13.5), Color32::from_rgb(190, 193, 200));
        p.text(Pos2::new(left, base - 22.0), Align2::LEFT_BOTTOM, &title, bold(34.0), TEXT);
        p.text(Pos2::new(left, base - 64.0), Align2::LEFT_BOTTOM, &kicker, semibold(13.0), MUTED);

        // Play + version button, bottom-right
        let play = Rect::from_min_size(Pos2::new(rect.right() - 28.0 - 168.0, rect.bottom() - 28.0 - 46.0), Vec2::new(168.0, 46.0));
        let ver_w = 46.0;
        let ver = Rect::from_min_size(Pos2::new(play.left() - 10.0 - ver_w, play.top()), Vec2::new(ver_w, 46.0));
        let can_click = !self.busy || self.running;
        let play_resp = ui.interact(play, ui.scope_id().with("play"), if can_click { Sense::click() } else { Sense::hover() });
        let ver_resp = ui.interact(ver, ui.scope_id().with("ver"), if self.busy { Sense::hover() } else { Sense::click() });

        let (fill, label) = if self.running {
            (if play_resp.hovered() { Color32::from_rgb(232, 104, 96) } else { BAD }, "Stop")
        } else if self.busy {
            (Color32::from_rgb(58, 60, 66), "Starting…")
        } else {
            (if play_resp.hovered() { ACCENT_HOT } else { ACCENT }, "Play")
        };
        p.rect_filled(play, CornerRadius::same(8), fill);
        p.text(play.center(), Align2::CENTER_CENTER, label, semibold(17.0), Color32::WHITE);

        p.rect_filled(
            ver,
            CornerRadius::same(8),
            Color32::from_rgba_unmultiplied(255, 255, 255, if ver_resp.hovered() && !self.busy { 34 } else { 20 }),
        );
        icon(&p, Icon::Layers, Rect::from_center_size(ver.center(), Vec2::splat(18.0)), TEXT);

        if can_click && play_resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            if self.running {
                self.stop.store(true, Ordering::Relaxed);
            } else {
                self.start_play(ctx, true);
            }
        }
        if !self.busy && ver_resp.on_hover_text("Change version").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.ver_popup = !self.ver_popup;
        }

        // Progress: a thin line along the bottom edge.
        if self.busy && !self.running {
            let track = Rect::from_min_max(Pos2::new(rect.left() + 10.0, rect.bottom() - 3.0), Pos2::new(rect.right() - 10.0, rect.bottom()));
            p.rect_filled(track, CornerRadius::same(1), Color32::from_rgba_unmultiplied(255, 255, 255, 25));
            let frac = self.progress.and_then(|(d, t)| (t > 0).then(|| d as f32 / t as f32));
            let w = match frac {
                Some(f) => track.width() * f.clamp(0.0, 1.0),
                None => {
                    let t = ctx.input(|i| i.time) as f32;
                    ctx.request_repaint();
                    track.width() * (0.2 + 0.15 * (t * 2.0).sin())
                }
            };
            p.rect_filled(Rect::from_min_size(track.min, Vec2::new(w, track.height())), CornerRadius::same(1), ACCENT);
        }

        if self.ver_popup {
            self.version_popup(ctx, Pos2::new(ver.left(), ver.bottom() + 8.0));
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

    /// Release notes from GitHub as a plain list.
    fn release_notes(&mut self, ui: &mut egui::Ui) {
        let repo = updater::normalize_repo(&self.cfg.update_repo);
        ui.horizontal(|ui| {
            ui.label(rt_semibold("Release notes", 15.0).color(TEXT));
            if let Some(repo) = &repo {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.link(RichText::new("View all").size(12.5).color(MUTED)).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(format!("https://github.com/{repo}/releases")));
                    }
                });
            }
        });
        ui.add_space(6.0);

        if self.news_items.is_empty() {
            let text = if repo.is_some() {
                "Loading release notes…"
            } else {
                "Set your GitHub repo in Settings to see release notes here."
            };
            ui.label(RichText::new(text).size(13.0).color(MUTED));
            return;
        }
        let items = self.news_items.clone();
        let w = ui.available_width();
        for (i, item) in items.iter().enumerate() {
            let first = item
                .notes
                .lines()
                .map(|l| l.trim_start_matches(['#', '*', '-', ' ']).trim())
                .find(|l| !l.is_empty())
                .unwrap_or("")
                .to_string();
            let h = if first.is_empty() { 44.0 } else { 62.0 };
            let (r, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
            let p = ui.painter();
            if resp.hovered() {
                p.rect_filled(r.expand2(Vec2::new(8.0, 0.0)), CornerRadius::same(6), CARD);
            }
            p.line_segment([r.left_top(), r.right_top()], Stroke::new(1.0, BORDER));
            let ver_col = if i == 0 { ACCENT } else { MUTED };
            p.text(Pos2::new(r.left(), r.top() + 22.0), Align2::LEFT_CENTER, format!("v{}", item.version), semibold(13.0), ver_col);
            p.text(Pos2::new(r.left() + 64.0, r.top() + 22.0), Align2::LEFT_CENTER, &item.title, semibold(14.0), TEXT);
            p.text(Pos2::new(r.right(), r.top() + 22.0), Align2::RIGHT_CENTER, &item.date, FontId::proportional(12.0), MUTED);
            if !first.is_empty() {
                let g = p.layout_no_wrap(first, FontId::proportional(12.5), MUTED);
                let clip = Rect::from_min_max(Pos2::new(r.left() + 64.0, r.top()), r.max);
                p.with_clip_rect(clip).galley(Pos2::new(r.left() + 64.0, r.top() + 36.0), g, MUTED);
            }
            if let Some(repo) = &repo
                && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
            {
                ui.ctx().open_url(egui::OpenUrl::new_tab(format!("https://github.com/{repo}/releases/tag/v{}", item.version)));
            }
        }
    }

    /// Right column on the home page: this version's mods and folders.
    fn home_side(&mut self, ui: &mut egui::Ui) {
        let mc = self.cfg.minecraft_version.clone();
        ui.horizontal(|ui| {
            ui.label(rt_semibold("Mods", 15.0).color(TEXT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.link(RichText::new("Manage").size(12.5).color(MUTED)).clicked() {
                    self.page = Page::Mods;
                }
            });
        });
        ui.add_space(6.0);
        if self.cfg.vanilla || !fabric_version(&mc) {
            ui.label(RichText::new(format!("Minecraft {mc} starts without mods.")).size(13.0).color(MUTED));
        } else {
            let mut names: Vec<String> = vec!["Fabric API".into()];
            if self.cfg.has_coreclient_mod() {
                names.push("CoreClient".into());
            }
            for slug in self.cfg.mods_for_version() {
                names.push(
                    RECOMMENDED
                        .iter()
                        .find(|(s, _, _)| *s == slug)
                        .map(|(_, n, _)| n.to_string())
                        .unwrap_or(slug),
                );
            }
            if crate::optimizer::Preset::from_config(&self.cfg.optimizer) != crate::optimizer::Preset::Off {
                for (slug, name, _) in crate::optimizer::PERF_MODS {
                    if !self.cfg.mods_for_version().iter().any(|m| m == slug) {
                        names.push(format!("{name} (optimizer)"));
                    }
                }
            }
            for n in names {
                ui.label(RichText::new(n).size(13.0).color(Color32::from_rgb(200, 203, 209)));
            }
            ui.add_space(4.0);
            if ui.link(RichText::new("Add mods").size(13.0).color(ACCENT)).clicked() {
                self.page = Page::Mods;
            }
        }

        ui.add_space(22.0);
        ui.label(rt_semibold("Folders", 15.0).color(TEXT));
        ui.add_space(6.0);
        let game = self.paths.instance(&self.cfg.instance_for_version());
        for (label, dir) in [
            ("Game folder", game.clone()),
            ("Screenshots", game.join("screenshots")),
            ("Worlds", game.join("saves")),
            ("Resource packs", game.join("resourcepacks")),
        ] {
            if ui.link(RichText::new(label).size(13.0).color(Color32::from_rgb(200, 203, 209))).clicked() {
                let _ = std::fs::create_dir_all(&dir);
                let _ = open::that(dir);
            }
        }
    }

    // ---------- versions page ----------

    fn versions_page(&mut self, ui: &mut egui::Ui) {
        section_title(ui, "Versions", "");
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.ver_search).hint_text("Search").desired_width(220.0));
            ui.add_space(18.0);
            if switch(ui, &mut self.cfg.vanilla).changed() {
                self.dirty = true;
            }
            ui.label(RichText::new("Start without mods").size(13.0).color(TEXT));
        });
        ui.add_space(14.0);

        if self.versions.is_empty() {
            ui.label(RichText::new(if self.ver_rx.is_some() { "Loading versions…" } else { "Couldn't load the version list." }).color(MUTED));
            if self.ver_rx.is_none() && ui.button("Try again").clicked() {
                let ctx = ui.ctx().clone();
                self.load_versions(&ctx);
            }
            return;
        }

        let q = self.ver_search.trim().to_lowercase();
        let list: Vec<String> = self.versions.iter().filter(|v| q.is_empty() || v.contains(&q)).cloned().collect();
        // Group by major version: "26.1", "1.21", "1.20", ...
        let group_of = |v: &str| v.split('.').take(2).collect::<Vec<_>>().join(".");
        let mut pick = None;
        let w = ui.available_width().min(640.0);
        let mut last_group = String::new();
        for v in &list {
            let g = group_of(v);
            if g != last_group {
                ui.add_space(if last_group.is_empty() { 0.0 } else { 12.0 });
                ui.label(RichText::new(&g).font(semibold(12.5)).color(MUTED));
                ui.add_space(2.0);
                last_group = g;
            }
            let on = self.cfg.minecraft_version == *v;
            let tag = if v.starts_with("26.1") { "CoreClient" } else if fabric_version(v) { "Fabric" } else { "Vanilla" };
            let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 32.0), Sense::click());
            let p = ui.painter();
            if on || resp.hovered() {
                p.rect_filled(r, CornerRadius::same(6), if on { CARD_HOVER } else { CARD });
            }
            if on {
                p.rect_filled(Rect::from_min_size(r.min + Vec2::new(0.0, 8.0), Vec2::new(2.0, 16.0)), CornerRadius::same(1), ACCENT);
            }
            p.text(r.left_center() + Vec2::new(14.0, 0.0), Align2::LEFT_CENTER, v, semibold(14.0), if on { TEXT } else { Color32::from_rgb(200, 203, 209) });
            p.text(r.right_center() - Vec2::new(12.0, 0.0), Align2::RIGHT_CENTER, tag, FontId::proportional(12.5), MUTED);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                pick = Some(v.clone());
            }
        }
        if let Some(v) = pick {
            self.set_version(&v);
            self.page = Page::Home;
        }
    }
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
            ui.add_space(8.0);
            // Segmented control: three joined buttons.
            let opts = [Preset::Off, Preset::Balanced, Preset::MaxFps];
            let seg_w = 96.0;
            let (row, _) = ui.allocate_exact_size(Vec2::new(seg_w * 3.0, 30.0), Sense::hover());
            ui.painter().rect_filled(row, CornerRadius::same(6), CARD_HOVER);
            for (i, p) in opts.into_iter().enumerate() {
                let r = Rect::from_min_size(row.min + Vec2::new(seg_w * i as f32, 0.0), Vec2::new(seg_w, 30.0)).shrink(2.0);
                let resp = ui.interact(r, ui.scope_id().with(("opt", i)), Sense::click());
                let on = preset == p;
                if on {
                    ui.painter().rect_filled(r, CornerRadius::same(5), Color32::from_rgb(52, 54, 60));
                }
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    p.label(),
                    semibold(13.0),
                    if on || resp.hovered() { TEXT } else { MUTED },
                );
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !on {
                    self.cfg.optimizer = p.as_config().into();
                    self.opt_msg = None;
                    self.dirty = true;
                }
            }
            ui.add_space(10.0);
            let mods: Vec<&str> = optimizer::PERF_MODS.iter().map(|(_, n, _)| *n).collect();
            let text = match preset {
                Preset::Off => "The game starts with only your own mods and settings.".to_string(),
                _ => format!(
                    "Adds {} to this version, tunes Java's garbage collector and runs the game at above-normal priority.",
                    mods.join(", ")
                ),
            };
            ui.add(egui::Label::new(RichText::new(text).size(13.0).color(MUTED)).wrap());
            if preset == Preset::Off {
                return;
            }
            if !fabric_version(&self.cfg.minecraft_version) || self.cfg.vanilla {
                ui.label(RichText::new("This version runs without Fabric, so the mods are skipped.").size(12.5).color(MUTED));
            }
            let video = if preset == Preset::MaxFps {
                "Max FPS video settings: render distance 8, fast graphics, minimal particles, no clouds or smooth lighting."
            } else {
                "Balanced video settings: render distance 12, fewer particles, fast clouds, no entity shadows."
            };
            ui.add_space(8.0);
            ui.add(egui::Label::new(RichText::new(video).size(13.0).color(MUTED)).wrap());
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("Apply video settings").clicked() {
                    self.opt_msg = Some(match optimizer::apply(&game, preset) {
                        Ok(n) => (true, format!("Applied {n} video settings to Minecraft {}. Your old settings are backed up.", self.cfg.minecraft_version)),
                        Err(e) => (false, format!("Couldn't apply: {e:#}")),
                    });
                }
                if optimizer::has_backup(&game) && ui.button("Undo").on_hover_text("Put back your video settings from before").clicked() {
                    self.opt_msg = Some(match optimizer::restore(&game) {
                        Ok(_) => (true, "Restored your settings from before the optimizer.".into()),
                        Err(e) => (false, format!("Couldn't restore: {e:#}")),
                    });
                }
            });
            if let Some((ok, msg)) = &self.opt_msg {
                ui.label(RichText::new(msg).size(12.5).color(if *ok { GOOD } else { BAD }));
            }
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
                    "Copies keybinds, video settings, servers and packs into Minecraft {mc}. Your current files are backed up."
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
                RichText::new("Lunar, Feather and Badlion HUD layouts use their own formats and can't be imported.")
                    .size(12.0)
                    .color(MUTED),
            );
        });
    }
}

// ---------- title-screen panorama ----------

const PANO_FACE: u32 = 512;

/// One face of a version's title panorama. Modern versions keep the real images in the downloaded asset
/// store (the jar only has 1x1 placeholders); old versions such as 1.8.9 keep them in the jar.
fn panorama_face(paths: &Paths, mc: &str, i: u32) -> anyhow::Result<image::RgbaImage> {
    let key = format!("minecraft/textures/gui/title/background/panorama_{i}.png");

    // 1. The asset store, via this version's asset index.
    let from_assets = (|| -> anyhow::Result<image::RgbaImage> {
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(paths.version_dir(mc).join(format!("{mc}.json")))?)?;
        let index_id = json["assetIndex"]["id"].as_str().ok_or_else(|| anyhow::anyhow!("no asset index"))?;
        let index: serde_json::Value =
            serde_json::from_slice(&std::fs::read(paths.assets().join("indexes").join(format!("{index_id}.json")))?)?;
        let hash = index["objects"][&key]["hash"].as_str().ok_or_else(|| anyhow::anyhow!("not in index"))?;
        let bytes = std::fs::read(paths.assets().join("objects").join(&hash[..2]).join(hash))?;
        Ok(image::load_from_memory(&bytes)?.to_rgba8())
    })();
    if let Ok(img) = from_assets
        && img.width() > 1
    {
        return Ok(img);
    }

    // 2. The client jar.
    let jar = paths.version_dir(mc).join(format!("{mc}.jar"));
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&jar)?)?;
    let mut entry = zip.by_name(&format!("assets/{key}"))?;
    let mut bytes = vec![];
    std::io::Read::read_to_end(&mut entry, &mut bytes)?;
    let img = image::load_from_memory(&bytes)?.to_rgba8();
    anyhow::ensure!(img.width() > 1, "only a placeholder in the jar");
    Ok(img)
}

/// The four side faces of the panorama laid out as one strip, twice over (0 1 2 3 0 1 2 3),
/// so the launcher can pan across it without a seam.
fn panorama_strip(paths: &Paths, mc: &str) -> anyhow::Result<egui::ColorImage> {
    let mut faces = vec![];
    for i in 0..4 {
        let img = panorama_face(paths, mc, i)?;
        faces.push(image::imageops::resize(&img, PANO_FACE, PANO_FACE, image::imageops::FilterType::Triangle));
    }
    let mut strip = image::RgbaImage::new(PANO_FACE * 8, PANO_FACE);
    for k in 0..8u32 {
        image::imageops::replace(&mut strip, &faces[(k % 4) as usize], (k * PANO_FACE) as i64, 0);
    }
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [strip.width() as usize, strip.height() as usize],
        strip.as_raw(),
    ))
}

impl App {
    /// Start loading the panorama for `mc` if its jar is on disk and it hasn't been tried yet.
    fn request_pano(&mut self, ctx: &egui::Context, mc: &str) {
        if self.pano.as_ref().is_some_and(|(v, _)| v == mc) || self.pano_rx.is_some() || self.pano_tried.contains(mc) {
            return;
        }
        let jar = self.paths.version_dir(mc).join(format!("{mc}.jar"));
        if !jar.is_file() || self.busy {
            return; // not downloaded yet (or downloading now); try again after the launch
        }
        self.pano_tried.insert(mc.to_string());
        let (tx, rx) = channel();
        self.pano_rx = Some(rx);
        let mc = mc.to_string();
        let ctx = ctx.clone();
        let paths = self.paths.clone();
        std::thread::spawn(move || {
            let img = panorama_strip(&paths, &mc).ok();
            let _ = tx.send((mc, img));
            ctx.request_repaint();
        });
    }

    fn drain_pano(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.pano_rx else { return };
        if let Ok((mc, img)) = rx.try_recv() {
            if let Some(img) = img {
                let tex = ctx.load_texture(format!("pano-{mc}"), img, egui::TextureOptions::LINEAR);
                self.pano = Some((mc, tex));
            }
            self.pano_rx = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panorama_strip_repeats_the_four_side_faces() {
        let dir = std::env::temp_dir().join(format!("cc-pano-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = Paths::at(dir.clone()).unwrap();
        let mc = "26.1.2";
        std::fs::create_dir_all(paths.version_dir(mc)).unwrap();
        std::fs::write(paths.version_dir(mc).join(format!("{mc}.json")), r#"{"assetIndex":{"id":"30"}}"#).unwrap();
        // Flat colours so the faces can be told apart after scaling. Face 0 lives in the asset store,
        // faces 1-3 only in the jar (like an older version), to check both paths.
        let colours = [[255u8, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 0, 255]];
        let png = |c: [u8; 4], size: u32| {
            let img = image::RgbaImage::from_pixel(size, size, image::Rgba(c));
            let mut out = std::io::Cursor::new(vec![]);
            img.write_to(&mut out, image::ImageFormat::Png).unwrap();
            out.into_inner()
        };
        let hash = "ab".to_string() + &"0".repeat(38);
        std::fs::create_dir_all(paths.assets().join("indexes")).unwrap();
        std::fs::write(
            paths.assets().join("indexes/30.json"),
            format!(r#"{{"objects":{{"minecraft/textures/gui/title/background/panorama_0.png":{{"hash":"{hash}","size":1}}}}}}"#),
        )
        .unwrap();
        std::fs::create_dir_all(paths.assets().join("objects/ab")).unwrap();
        std::fs::write(paths.assets().join("objects/ab").join(&hash), png(colours[0], 16)).unwrap();
        {
            let f = std::fs::File::create(paths.version_dir(mc).join(format!("{mc}.jar"))).unwrap();
            let mut z = zip::ZipWriter::new(f);
            let o = zip::write::SimpleFileOptions::default();
            for (i, c) in colours.iter().enumerate() {
                // face 0 in the jar is a 1x1 placeholder, like in modern versions
                let size = if i == 0 { 1 } else { 16 };
                z.start_file(format!("assets/minecraft/textures/gui/title/background/panorama_{i}.png"), o).unwrap();
                std::io::Write::write_all(&mut z, &png(if i == 0 { [0, 0, 0, 255] } else { *c }, size)).unwrap();
            }
            z.finish().unwrap();
        }
        let strip = panorama_strip(&paths, mc).unwrap();
        assert_eq!(strip.size(), [(PANO_FACE * 8) as usize, PANO_FACE as usize]);
        let at = |face: u32| strip[((face * PANO_FACE + PANO_FACE / 2) as usize, (PANO_FACE / 2) as usize)];
        assert_eq!(at(0), Color32::from_rgb(255, 0, 0)); // from the asset store, not the placeholder
        assert_eq!(at(1), Color32::from_rgb(0, 255, 0));
        assert_eq!(at(3), Color32::from_rgb(255, 255, 0));
        assert_eq!(at(4), Color32::from_rgb(255, 0, 0)); // second loop starts again at face 0
        let _ = std::fs::remove_dir_all(&dir);
    }
}
