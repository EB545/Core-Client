//! The Mods page: the version's mod list (switches, the build each mod is on, jars dropped into the
//! mods folder by hand), Modrinth search, and a page per mod with its description and builds.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use super::*;
use crate::mods::{self, Installed, LooseJar, Project, SearchHit, VersionInfo};
use crate::optimizer::{Preset, PERF_MODS};

const BODY: Color32 = Color32::from_rgb(206, 208, 212);
const CHIP_BG: Color32 = Color32::from_rgb(36, 38, 43);

pub(super) enum MMsg {
    Search { generation: u64, append: bool, res: Result<(Vec<SearchHit>, u64), String> },
    Detail { slug: String, mc: String, res: Result<(Project, Vec<VersionInfo>), String> },
    Info { key: String, res: Result<Vec<Project>, String> },
    Icon { url: String, img: Option<egui::ColorImage> },
}

enum DState {
    Loading,
    Failed(String),
    Ready { project: Arc<Project>, versions: Arc<Vec<VersionInfo>>, body: Arc<Vec<Block>> },
}

struct Detail {
    mc: String,
    state: DState,
}

pub(super) struct ModsState {
    tx: Sender<MMsg>,
    rx: Receiver<MMsg>,
    // Modrinth search
    query: String,
    sort: usize,
    results: Vec<SearchHit>,
    total: u64,
    searching: bool,
    generation: u64,
    status: String,
    searched_for: String,
    authors: HashMap<String, String>,
    // A mod's own page
    pub(super) open: Option<String>,
    details: HashMap<String, Detail>,
    all_builds: bool,
    // The installed list
    info: HashMap<String, Arc<Project>>,
    info_key: String,
    installed: BTreeMap<String, Installed>,
    loose: Vec<LooseJar>,
    scanned_at: f64,
    scanned_dir: PathBuf,
    msg: Option<String>,
    // Mod icons by URL
    icons: HashMap<String, egui::TextureHandle>,
    icons_asked: HashSet<String>,
}

impl Default for ModsState {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            tx,
            rx,
            query: String::new(),
            sort: 0,
            results: vec![],
            total: 0,
            searching: false,
            generation: 0,
            status: String::new(),
            searched_for: String::new(),
            authors: HashMap::new(),
            open: None,
            details: HashMap::new(),
            all_builds: false,
            info: HashMap::new(),
            info_key: String::new(),
            installed: BTreeMap::new(),
            loose: vec![],
            scanned_at: f64::NEG_INFINITY,
            scanned_dir: PathBuf::new(),
            msg: None,
            icons: HashMap::new(),
            icons_asked: HashSet::new(),
        }
    }
}

// ---------- small widgets ----------

enum RowIcon<'a> {
    Url(Option<&'a str>),
    Tex(&'a egui::TextureHandle),
}

fn mod_icon(
    ui: &mut egui::Ui,
    icons: &HashMap<String, egui::TextureHandle>,
    want: &mut Vec<String>,
    icon: RowIcon,
    name: &str,
    size: f32,
    dim: bool,
) {
    let tint = if dim { Color32::from_gray(110) } else { Color32::WHITE };
    let radius = CornerRadius::same((size / 6.0).round() as u8);
    let tex = match icon {
        RowIcon::Tex(t) => Some(t),
        RowIcon::Url(Some(url)) => match icons.get(url) {
            Some(t) => Some(t),
            None => {
                want.push(url.to_string());
                None
            }
        },
        RowIcon::Url(None) => None,
    };
    match tex {
        Some(t) => {
            ui.add(egui::Image::from_texture(t).fit_to_exact_size(Vec2::splat(size)).corner_radius(radius).tint(tint));
        }
        None => avatar(ui, name, size / 2.0),
    }
}

fn chip(ui: &mut egui::Ui, text: &str, fg: Color32) {
    let galley = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(11.0), fg);
    let size = galley.size() + Vec2::new(12.0, 5.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(4), CHIP_BG);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, fg);
}

/// Plain text that acts as a link.
fn text_link(ui: &mut egui::Ui, text: &str, size: f32) -> bool {
    let r = ui.add(egui::Label::new(RichText::new(text).size(size).color(ACCENT_HOT)).sense(Sense::click()));
    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
    if r.hovered() {
        let y = r.rect.bottom() - 1.0;
        ui.painter().line_segment([Pos2::new(r.rect.left(), y), Pos2::new(r.rect.right(), y)], Stroke::new(1.0, ACCENT_HOT));
    }
    r.clicked()
}

fn primary_button(ui: &mut egui::Ui, text: &str, size: [f32; 2]) -> bool {
    ui.add_sized(size, egui::Button::new(rt_semibold(text, 13.5).color(Color32::WHITE)).fill(ACCENT)).clicked()
}

fn quiet_button(ui: &mut egui::Ui, text: &str) -> bool {
    ui.add(egui::Button::new(RichText::new(text).size(12.5).color(MUTED)).frame(false))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

enum Right<'a> {
    Label(&'a str),
    Switch { on: bool, removable: bool },
}

#[derive(Default)]
struct RowOut {
    opened: bool,
    toggled: Option<bool>,
    removed: bool,
}

/// One row of the installed list. The whole row opens the mod's page when `openable`.
#[allow(clippy::too_many_arguments)]
fn list_row(
    ui: &mut egui::Ui,
    icons: &HashMap<String, egui::TextureHandle>,
    want: &mut Vec<String>,
    icon: RowIcon,
    title: &str,
    tag: Option<(&str, Color32)>,
    desc: &str,
    openable: bool,
    right: Right,
) -> RowOut {
    let h = 54.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click());
    let dim = matches!(right, Right::Switch { on: false, .. });
    if openable && ui.rect_contains_pointer(rect) {
        ui.painter().rect_filled(rect, CornerRadius::same(6), CARD_HOVER);
    }
    let mut out = RowOut { opened: openable && resp.clicked(), ..Default::default() };
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(Vec2::new(10.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    mod_icon(&mut row, icons, want, icon, title, 34.0, dim);
    row.add_space(12.0);
    let right_w = match right {
        Right::Label(_) => 90.0,
        Right::Switch { removable: true, .. } => 120.0,
        Right::Switch { .. } => 52.0,
    };
    let text_w = (row.available_width() - right_w).max(60.0);
    row.allocate_ui_with_layout(Vec2::new(text_w, h), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.add_space(9.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.add(egui::Label::new(rt_semibold(title, 14.0).color(if dim { MUTED } else { TEXT })).selectable(false));
            if let Some((t, c)) = tag {
                chip(ui, t, c);
            }
        });
        ui.add(egui::Label::new(RichText::new(desc).size(12.0).color(MUTED)).truncate().selectable(false));
    });
    row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match right {
        Right::Label(t) => {
            ui.label(RichText::new(t).size(12.0).color(MUTED));
        }
        Right::Switch { on, removable } => {
            let mut v = on;
            if switch(ui, &mut v).changed() {
                out.toggled = Some(v);
            }
            if removable {
                ui.add_space(6.0);
                if quiet_button(ui, "Remove") {
                    out.removed = true;
                }
            }
        }
    });
    if openable {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    out
}

fn sub_heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(text).size(12.5).color(MUTED));
    ui.add_space(2.0);
}

// ---------- the page ----------

impl App {
    pub(super) fn drain_mods(&mut self, ctx: &egui::Context) {
        while let Ok(m) = self.mm.rx.try_recv() {
            match m {
                MMsg::Search { generation, append, res } => {
                    if generation != self.mm.generation {
                        continue; // an older search finished after a newer one started
                    }
                    self.mm.searching = false;
                    match res {
                        Ok((hits, total)) => {
                            for h in &hits {
                                self.mm.authors.insert(h.slug.clone(), h.author.clone());
                            }
                            if append {
                                self.mm.results.extend(hits);
                            } else {
                                self.mm.results = hits;
                            }
                            self.mm.total = total;
                            self.mm.status = if self.mm.results.is_empty() {
                                "No Fabric mods found for this version.".into()
                            } else {
                                String::new()
                            };
                        }
                        Err(e) => {
                            if !append {
                                self.mm.results.clear();
                            }
                            self.mm.status =
                                "Couldn't reach Modrinth. Check your connection and press Search to try again.".into();
                            self.log.push_back(format!("[mods] Modrinth search failed: {e}"));
                        }
                    }
                }
                MMsg::Detail { slug, mc, res } => {
                    let state = match res {
                        Ok((project, versions)) => DState::Ready {
                            body: Arc::new(markdown_blocks(&project.body)),
                            project: Arc::new(project),
                            versions: Arc::new(versions),
                        },
                        Err(e) => {
                            self.log.push_back(format!("[mods] {e}"));
                            DState::Failed("Couldn't load this mod from Modrinth.".into())
                        }
                    };
                    self.mm.details.insert(slug, Detail { mc, state });
                }
                MMsg::Info { key, res } => match res {
                    Ok(list) => {
                        for p in list {
                            self.mm.info.insert(p.slug.clone(), Arc::new(p));
                        }
                    }
                    Err(e) => {
                        if key == self.mm.info_key {
                            self.log.push_back(format!("[mods] {e}"));
                        }
                    }
                },
                MMsg::Icon { url, img } => {
                    if let Some(img) = img {
                        let tex = ctx.load_texture(format!("mod-icon-{url}"), img, egui::TextureOptions::LINEAR);
                        self.mm.icons.insert(url, tex);
                    }
                }
            }
        }
    }

    fn fetch_icons(&mut self, ctx: &egui::Context, want: Vec<String>) {
        for url in want {
            if !self.mm.icons_asked.insert(url.clone()) {
                continue;
            }
            let tx = self.mm.tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let img = net::client()
                    .ok()
                    .and_then(|http| http.get(&url).send().ok())
                    .filter(|r| r.status().is_success())
                    .and_then(|r| r.bytes().ok())
                    .and_then(|b| image::load_from_memory(&b).ok())
                    .map(|i| {
                        let i = i.thumbnail(96, 96).to_rgba8();
                        egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw())
                    });
                let _ = tx.send(MMsg::Icon { url, img });
                ctx.request_repaint();
            });
        }
    }

    fn search_mods(&mut self, ctx: &egui::Context, append: bool) {
        let mc = self.cfg.minecraft_version.trim().to_string();
        let query = self.mm.query.clone();
        let sort = mods::SORTS[self.mm.sort].0.to_string();
        let offset = if append { self.mm.results.len() } else { 0 };
        self.mm.searched_for = mc.clone();
        self.mm.generation += 1;
        self.mm.searching = true;
        self.mm.status.clear();
        let generation = self.mm.generation;
        let tx = self.mm.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let res = net::client()
                .and_then(|http| mods::search(&http, &query, &mc, &sort, offset))
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(MMsg::Search { generation, append, res });
            ctx.request_repaint();
        });
    }

    pub(super) fn open_mod(&mut self, slug: &str) {
        self.mm.open = Some(slug.to_string());
        self.mm.all_builds = false;
    }

    fn load_detail(&mut self, ctx: &egui::Context, slug: &str, mc: &str) {
        self.mm.details.insert(slug.to_string(), Detail { mc: mc.to_string(), state: DState::Loading });
        let (slug, mc) = (slug.to_string(), mc.to_string());
        let tx = self.mm.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let res = net::client()
                .and_then(|http| Ok((mods::project(&http, &slug)?, mods::versions(&http, &slug, &mc)?)))
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(MMsg::Detail { slug, mc, res });
            ctx.request_repaint();
        });
    }

    /// Re-read what's in the mods folder every couple of seconds while the page is open.
    fn scan_mods_folder(&mut self, ctx: &egui::Context) {
        let dir = self.paths.mods_dir(&self.cfg.instance_for_version());
        let now = ctx.input(|i| i.time);
        if dir == self.mm.scanned_dir && now - self.mm.scanned_at < 2.0 {
            return;
        }
        self.mm.scanned_at = now;
        self.mm.installed = mods::installed(&dir);
        let skip = self
            .cfg
            .local_mods
            .iter()
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect();
        self.mm.loose = mods::loose_jars(&dir, &skip);
        self.mm.scanned_dir = dir;
        ctx.request_repaint_after(std::time::Duration::from_secs(2));
    }

    pub(super) fn mods_page(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mc = self.cfg.minecraft_version.trim().to_string();
        if let Some(slug) = self.mm.open.clone() {
            self.mod_detail(ui, &slug, &mc);
            return;
        }
        section_title(ui, "Mods", &format!("For Minecraft {mc}. Switched-on mods are downloaded when you press Play."));
        if self.cfg.vanilla || !fabric_version(&mc) {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                let why = if self.cfg.vanilla {
                    "\"Start without mods\" is on, so this version starts as plain Minecraft."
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
        self.scan_mods_folder(&ctx);
        self.installed_card(ui, &mc);
        ui.add_space(8.0);
        self.modrinth_card(ui, &mc);
        if self.cfg.has_coreclient_mod() {
            ui.add_space(8.0);
            self.local_jars_card(ui);
        }
    }

    fn version_tag(&self, slug: &str, on: bool, pins: &BTreeMap<String, String>) -> (String, Color32) {
        if !on {
            return ("off".into(), MUTED);
        }
        match (self.mm.installed.get(slug), pins.get(slug)) {
            (Some(i), Some(p)) if &i.version_id == p => (format!("{} · kept", i.version), MUTED),
            (Some(i), Some(_)) => (format!("{} · new build on Play", i.version), ACCENT_HOT),
            (Some(i), None) => (i.version.clone(), MUTED),
            (None, Some(_)) => ("chosen build · downloads on Play".into(), MUTED),
            (None, None) => ("downloads on Play".into(), MUTED),
        }
    }

    fn installed_card(&mut self, ui: &mut egui::Ui, mc: &str) {
        let ctx = ui.ctx().clone();
        let list = self.cfg.mods_for_version();
        let pins = self.cfg.pins_for_version();
        let optimizer_on = Preset::from_config(&self.cfg.optimizer) != Preset::Off;
        let extra: Vec<(&str, &str, &str)> = if optimizer_on {
            PERF_MODS.iter().filter(|(s, _, _)| !list.iter().any(|m| m == s)).copied().collect()
        } else {
            vec![]
        };

        // Titles, icons and descriptions for everything listed, in one request.
        let mut slugs = vec!["fabric-api".to_string()];
        slugs.extend(list.iter().cloned());
        slugs.extend(extra.iter().map(|(s, _, _)| s.to_string()));
        let key = format!("{mc}|{}", slugs.join(","));
        if self.mm.info_key != key {
            self.mm.info_key = key.clone();
            let missing: Vec<String> = slugs.into_iter().filter(|s| !self.mm.info.contains_key(s)).collect();
            if !missing.is_empty() {
                let tx = self.mm.tx.clone();
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let res = net::client().and_then(|http| mods::projects(&http, &missing)).map_err(|e| format!("{e:#}"));
                    let _ = tx.send(MMsg::Info { key, res });
                    ctx.request_repaint();
                });
            }
        }

        let on_count = list.iter().filter(|m| self.cfg.mod_enabled(m)).count();
        let mut want = vec![];
        let mut open = None;
        let mut toggles: Vec<(String, bool)> = vec![];
        let mut remove = None;
        let mut loose_toggle = None;
        let mut open_folder = false;

        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(eyebrow("Installed"));
                ui.label(RichText::new(format!("{on_count} of {} switched on", list.len())).size(12.5).color(MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    open_folder = text_link(ui, "Open mods folder", 12.5);
                });
            });
            ui.add_space(6.0);
            let info = &self.mm.info;
            let icons = &self.mm.icons;
            let desc_of = |slug: &str, fallback: &str| {
                info.get(slug).map(|p| p.description.clone()).unwrap_or_else(|| fallback.to_string())
            };
            let title_of = |slug: &str| {
                info.get(slug)
                    .map(|p| p.title.clone())
                    .or_else(|| RECOMMENDED.iter().find(|(s, _, _)| *s == slug).map(|(_, n, _)| n.to_string()))
                    .or_else(|| PERF_MODS.iter().find(|(s, _, _)| *s == slug).map(|(_, n, _)| n.to_string()))
                    .unwrap_or_else(|| slug.to_string())
            };

            let r = list_row(
                ui,
                icons,
                &mut want,
                RowIcon::Url(info.get("fabric-api").and_then(|p| p.icon_url.as_deref())),
                "Fabric API",
                self.mm.installed.get("fabric-api").map(|i| (i.version.as_str(), MUTED)),
                "Needed by almost every Fabric mod",
                true,
                Right::Label("Always on"),
            );
            if r.opened {
                open = Some("fabric-api".to_string());
            }
            if self.cfg.has_coreclient_mod() {
                let icon = match &self.logo {
                    Some(t) => RowIcon::Tex(t),
                    None => RowIcon::Url(None),
                };
                list_row(ui, icons, &mut want, icon, "CoreClient", None, "The HUD mod, from your GitHub releases", false, Right::Label("Always on"));
            }

            if !list.is_empty() {
                sub_heading(ui, "Your mods");
            }
            for slug in &list {
                let on = self.cfg.mod_enabled(slug);
                let (tag, tag_color) = self.version_tag(slug, on, &pins);
                let title = title_of(slug);
                let r = list_row(
                    ui,
                    icons,
                    &mut want,
                    RowIcon::Url(info.get(slug).and_then(|p| p.icon_url.as_deref())),
                    &title,
                    Some((&tag, tag_color)),
                    &desc_of(slug, slug),
                    true,
                    Right::Switch { on, removable: true },
                );
                if r.opened {
                    open = Some(slug.clone());
                }
                if let Some(v) = r.toggled {
                    toggles.push((slug.clone(), v));
                }
                if r.removed {
                    remove = Some(slug.clone());
                }
            }
            if list.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new("No mods of your own yet. Search Modrinth below to add some.").color(MUTED));
            }

            if !extra.is_empty() {
                sub_heading(ui, "Added by the optimizer");
                for (slug, name, desc) in &extra {
                    let on = self.cfg.mod_enabled(slug);
                    let (tag, tag_color) = self.version_tag(slug, on, &pins);
                    let r = list_row(
                        ui,
                        icons,
                        &mut want,
                        RowIcon::Url(info.get(*slug).and_then(|p| p.icon_url.as_deref())),
                        name,
                        Some((&tag, tag_color)),
                        desc,
                        true,
                        Right::Switch { on, removable: false },
                    );
                    if r.opened {
                        open = Some(slug.to_string());
                    }
                    if let Some(v) = r.toggled {
                        toggles.push((slug.to_string(), v));
                    }
                }
            }

            if !self.mm.loose.is_empty() {
                sub_heading(ui, "Other jars in the mods folder");
                for jar in &self.mm.loose {
                    let r = list_row(
                        ui,
                        icons,
                        &mut want,
                        RowIcon::Url(None),
                        jar.name.trim_end_matches(".jar"),
                        None,
                        if jar.enabled { "Added by hand" } else { "Added by hand · switched off" },
                        false,
                        Right::Switch { on: jar.enabled, removable: false },
                    );
                    if let Some(v) = r.toggled {
                        loose_toggle = Some((jar.name.clone(), v));
                    }
                }
            }
            if let Some(m) = &self.mm.msg {
                ui.add_space(6.0);
                ui.label(RichText::new(m).size(12.5).color(BAD));
            }
        });

        self.fetch_icons(&ctx, want);
        for (slug, on) in toggles {
            self.cfg.set_mod_enabled(&slug, on);
            self.dirty = true;
        }
        if let Some(slug) = remove {
            self.cfg.remove_mod(&slug);
            self.dirty = true;
        }
        if let Some((name, on)) = loose_toggle {
            let dir = self.paths.mods_dir(&self.cfg.instance_for_version());
            self.mm.msg = mods::set_loose_enabled(&dir, &name, on)
                .err()
                .map(|e| format!("Couldn't rename {name}. Close the game and try again. ({e:#})"));
            self.mm.scanned_at = f64::NEG_INFINITY;
        }
        if open_folder {
            let dir = self.paths.mods_dir(&self.cfg.instance_for_version());
            let _ = std::fs::create_dir_all(&dir);
            let _ = open::that(dir);
        }
        if let Some(slug) = open {
            self.open_mod(&slug);
        }
    }

    fn modrinth_card(&mut self, ui: &mut egui::Ui, mc: &str) {
        let ctx = ui.ctx().clone();
        if self.mm.searched_for != mc && !self.mm.searching {
            self.search_mods(&ctx, false);
        }
        let installed = self.cfg.mods_for_version();
        let mut go = false;
        let mut more = false;
        let mut add = None;
        let mut remove = None;
        let mut open = None;
        let mut want = vec![];

        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(eyebrow("Add from Modrinth"));
                if self.mm.total > 0 {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(format!("{} mods for {mc}", short_count(self.mm.total))).size(12.5).color(MUTED));
                    });
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let w = ui.available_width() - 270.0;
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.mm.query)
                        .hint_text(format!("Search Fabric mods for {mc}"))
                        .margin(Margin::symmetric(10, 6))
                        .desired_width(w),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    go = true;
                }
                let before = self.mm.sort;
                egui::ComboBox::from_id_salt("mr-sort")
                    .selected_text(mods::SORTS[self.mm.sort].1)
                    .width(150.0)
                    .show_ui(ui, |ui| {
                        for (i, (_, label)) in mods::SORTS.iter().enumerate() {
                            ui.selectable_value(&mut self.mm.sort, i, *label);
                        }
                    });
                if self.mm.sort != before {
                    go = true;
                }
                if ui.add_sized([90.0, 30.0], egui::Button::new("Search")).clicked() {
                    go = true;
                }
            });
            ui.add_space(6.0);
            if !self.mm.status.is_empty() {
                ui.label(RichText::new(&self.mm.status).color(MUTED));
            }

            for hit in &self.mm.results {
                let have = installed.iter().any(|m| m == &hit.slug) || hit.slug == "fabric-api";
                let r = search_row(ui, &self.mm.icons, &mut want, hit, have);
                if r.opened {
                    open = Some(hit.slug.clone());
                }
                if r.toggled == Some(true) {
                    add = Some(hit.slug.clone());
                }
                if r.removed {
                    remove = Some(hit.slug.clone());
                }
            }
            if self.mm.searching {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(14.0));
                    ui.label(RichText::new("Searching…").color(MUTED));
                });
            } else if (self.mm.results.len() as u64) < self.mm.total {
                ui.add_space(8.0);
                ui.vertical_centered(|ui| {
                    if ui.add_sized([140.0, 30.0], egui::Button::new("Show more")).clicked() {
                        more = true;
                    }
                });
            }
        });

        self.fetch_icons(&ctx, want);
        if go {
            self.search_mods(&ctx, false);
        } else if more {
            self.search_mods(&ctx, true);
        }
        if let Some(slug) = add {
            self.cfg.mods_for_version_mut().push(slug);
            self.dirty = true;
        }
        if let Some(slug) = remove {
            self.cfg.remove_mod(&slug);
            self.dirty = true;
        }
        if let Some(slug) = open {
            self.open_mod(&slug);
        }
    }

    fn local_jars_card(&mut self, ui: &mut egui::Ui) {
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(eyebrow("Your own jars"));
            ui.label(
                RichText::new("Paste the full path to a .jar file. It's copied into this version's mods folder on every launch.")
                    .size(12.5)
                    .color(MUTED),
            );
            ui.add_space(4.0);
            let mut remove = None;
            for (i, p) in self.cfg.local_mods.iter().enumerate() {
                ui.horizontal(|ui| {
                    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    ui.label(rt_semibold(name, 13.5).color(TEXT)).on_hover_text(p.to_string_lossy());
                    if !p.exists() {
                        chip(ui, "file not found", BAD);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if quiet_button(ui, "Remove") {
                            remove = Some(i);
                        }
                    });
                });
            }
            if let Some(i) = remove {
                self.cfg.local_mods.remove(i);
                self.dirty = true;
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let w = ui.available_width() - 100.0;
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_local_mod)
                        .hint_text("C:\\path\\to\\mod.jar")
                        .margin(Margin::symmetric(10, 6))
                        .desired_width(w),
                );
                if ui.add_sized([90.0, 30.0], egui::Button::new("Add jar")).clicked() {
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

    // ---------- one mod's page ----------

    fn mod_detail(&mut self, ui: &mut egui::Ui, slug: &str, mc: &str) {
        let ctx = ui.ctx().clone();
        if self.mm.details.get(slug).is_none_or(|d| d.mc != mc) {
            self.load_detail(&ctx, slug, mc);
        }
        if quiet_button(ui, "‹  Back to mods") || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.mm.open = None;
            return;
        }
        ui.add_space(4.0);

        let (project, versions, body) = match &self.mm.details[slug].state {
            DState::Loading => {
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(16.0));
                        ui.label(RichText::new("Loading from Modrinth…").color(MUTED));
                    });
                });
                return;
            }
            DState::Failed(msg) => {
                let msg = msg.clone();
                let mut retry = false;
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(msg).color(MUTED));
                    retry = ui.button("Try again").clicked();
                });
                if retry {
                    self.load_detail(&ctx, slug, mc);
                }
                return;
            }
            DState::Ready { project, versions, body } => (project.clone(), versions.clone(), body.clone()),
        };

        let added = self.cfg.mods_for_version().iter().any(|m| m == slug);
        let required = slug == "fabric-api";
        let optimizer_adds = Preset::from_config(&self.cfg.optimizer) != Preset::Off
            && PERF_MODS.iter().any(|(s, _, _)| *s == slug);
        let on = self.cfg.mod_enabled(slug);
        let pins = self.cfg.pins_for_version();
        let pin = pins.get(slug).cloned();
        let installed = self.mm.installed.get(slug).cloned();
        let author = self.mm.authors.get(slug).cloned();
        let mut want = vec![];
        let mut action: Option<&str> = None;
        let mut toggled = None;

        // Header
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                mod_icon(ui, &self.mm.icons, &mut want, RowIcon::Url(project.icon_url.as_deref()), &project.title, 84.0, false);
                ui.add_space(16.0);
                let text_w = ui.available_width() - 190.0;
                ui.vertical(|ui| {
                    ui.set_width(text_w);
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.label(rt_bold(&project.title, 24.0));
                    if let Some(a) = &author {
                        ui.label(RichText::new(format!("by {a}")).size(12.5).color(MUTED));
                    }
                    ui.add_space(2.0);
                    ui.label(RichText::new(&project.description).size(14.0).color(BODY));
                    ui.add_space(4.0);
                    let mut stats = vec![
                        format!("{} downloads", short_count(project.downloads)),
                        format!("{} followers", short_count(project.followers)),
                    ];
                    if !project.updated.is_empty() {
                        stats.push(format!("updated {}", ago(&project.updated)));
                    }
                    if let Some(l) = &project.license {
                        let name = if l.id.is_empty() || l.id.starts_with("LicenseRef") { &l.name } else { &l.id };
                        if !name.is_empty() {
                            stats.push(name.clone());
                        }
                    }
                    ui.label(RichText::new(stats.join("  ·  ")).size(12.5).color(MUTED));
                    if !project.categories.is_empty() {
                        ui.add_space(2.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            for c in &project.categories {
                                chip(ui, &nice_category(c), MUTED);
                            }
                        });
                    }
                    let links: Vec<(&str, &String)> = [
                        ("Source code", &project.source_url),
                        ("Issues", &project.issues_url),
                        ("Wiki", &project.wiki_url),
                        ("Discord", &project.discord_url),
                    ]
                    .into_iter()
                    .filter_map(|(n, u)| u.as_ref().filter(|u| !u.is_empty()).map(|u| (n, u)))
                    .collect();
                    if !links.is_empty() {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 14.0;
                            for (name, url) in links {
                                if text_link(ui, name, 12.5) {
                                    let _ = open::that(url.as_str());
                                }
                            }
                        });
                    }
                });
                ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    if required {
                        ui.label(RichText::new("Always installed").size(12.5).color(MUTED));
                    } else if added || optimizer_adds {
                        ui.horizontal(|ui| {
                            let mut v = on;
                            if switch(ui, &mut v).changed() {
                                toggled = Some(v);
                            }
                            ui.label(RichText::new(if on { "On" } else { "Off" }).size(13.0).color(if on { TEXT } else { MUTED }));
                        });
                        if added && ui.add_sized([150.0, 30.0], egui::Button::new("Remove")).clicked() {
                            action = Some("remove");
                        }
                    } else if versions.is_empty() {
                        ui.add_enabled(false, egui::Button::new("No build for this version").min_size(Vec2::new(150.0, 32.0)));
                    } else if primary_button(ui, "Add to this version", [150.0, 32.0]) {
                        action = Some("add");
                    }
                    if ui.add_sized([150.0, 30.0], egui::Button::new("Open on Modrinth")).clicked() {
                        let _ = open::that(format!("https://modrinth.com/mod/{slug}"));
                    }
                });
            });
        });
        ui.add_space(8.0);

        // Description and builds, side by side
        let gap = 8.0;
        let side_w = 280.0;
        let main_w = ui.available_width() - side_w - gap;
        let mut new_pin: Option<Option<String>> = None;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.vertical(|ui| {
                ui.set_width(main_w);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if body.is_empty() {
                        ui.label(RichText::new("This mod has no description.").color(MUTED));
                    } else {
                        render_markdown(ui, &body);
                    }
                });
            });
            ui.vertical(|ui| {
                ui.set_width(side_w);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(eyebrow(&format!("Builds for {mc}")));
                    let can_pick = (added || optimizer_adds) && !required;
                    let hint = if versions.is_empty() {
                        format!("There's no Fabric build for {mc}.")
                    } else if can_pick {
                        "Pick a build to stay on it, or let it update by itself.".to_string()
                    } else if required {
                        "Always the newest build.".to_string()
                    } else {
                        "Add the mod to pick a build.".to_string()
                    };
                    ui.label(RichText::new(hint).size(12.0).color(MUTED));
                    ui.add_space(6.0);
                    if versions.is_empty() {
                        return;
                    }
                    if build_row(ui, "Newest", "Updates by itself", None, pin.is_none(), false, can_pick) {
                        new_pin = Some(None);
                    }
                    let shown = if self.mm.all_builds { versions.len() } else { versions.len().min(12) };
                    for v in versions.iter().take(shown) {
                        let kind = (v.kind != "release").then_some(v.kind.as_str());
                        let is_installed = installed.as_ref().is_some_and(|i| i.version_id == v.id);
                        let selected = pin.as_deref() == Some(v.id.as_str());
                        if build_row(ui, &v.number, &nice_date(&v.date), kind, selected, is_installed, can_pick) {
                            new_pin = Some(Some(v.id.clone()));
                        }
                    }
                    if versions.len() > shown {
                        ui.add_space(4.0);
                        if text_link(ui, &format!("Show all {} builds", versions.len()), 12.5) {
                            self.mm.all_builds = true;
                        }
                    }
                });
            });
        });

        self.fetch_icons(&ctx, want);
        match action {
            Some("add") => {
                self.cfg.mods_for_version_mut().push(slug.to_string());
                self.dirty = true;
            }
            Some("remove") => {
                self.cfg.remove_mod(slug);
                self.dirty = true;
            }
            _ => {}
        }
        if let Some(v) = toggled {
            self.cfg.set_mod_enabled(slug, v);
            self.dirty = true;
        }
        if let Some(p) = new_pin {
            self.cfg.set_pin(slug, p);
            self.dirty = true;
        }
    }
}

/// A Modrinth search result. `toggled == Some(true)` means "Add" was pressed.
fn search_row(
    ui: &mut egui::Ui,
    icons: &HashMap<String, egui::TextureHandle>,
    want: &mut Vec<String>,
    hit: &SearchHit,
    have: bool,
) -> RowOut {
    let h = 78.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click());
    if ui.rect_contains_pointer(rect) {
        ui.painter().rect_filled(rect, CornerRadius::same(6), CARD_HOVER);
    }
    let mut out = RowOut { opened: resp.clicked(), ..Default::default() };
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(Vec2::new(10.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    mod_icon(&mut row, icons, want, RowIcon::Url(hit.icon_url.as_deref()), &hit.title, 48.0, false);
    row.add_space(14.0);
    let text_w = (row.available_width() - 130.0).max(80.0);
    row.allocate_ui_with_layout(Vec2::new(text_w, h), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.add_space(10.0);
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.add(egui::Label::new(rt_semibold(&hit.title, 15.0).color(TEXT)).selectable(false));
            if !hit.author.is_empty() {
                ui.add(egui::Label::new(RichText::new(format!("by {}", hit.author)).size(12.0).color(MUTED)).selectable(false));
            }
        });
        ui.add(egui::Label::new(RichText::new(&hit.description).size(12.5).color(BODY)).truncate().selectable(false));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for c in hit.display_categories.iter().take(3) {
                chip(ui, &nice_category(c), MUTED);
            }
            let mut meta = format!("{} downloads", short_count(hit.downloads));
            if !hit.date_modified.is_empty() {
                meta.push_str(&format!(" · updated {}", ago(&hit.date_modified)));
            }
            ui.add(egui::Label::new(RichText::new(meta).size(11.5).color(MUTED)).selectable(false));
        });
    });
    row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if have {
            if hit.slug != "fabric-api" && quiet_button(ui, "Remove") {
                out.removed = true;
            }
            ui.label(rt_semibold("Added", 13.0).color(GOOD));
        } else if primary_button(ui, "Add", [72.0, 30.0]) {
            out.toggled = Some(true);
        }
    });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    out
}

/// One choice in the builds list. Returns true when picked.
fn build_row(
    ui: &mut egui::Ui,
    title: &str,
    sub: &str,
    kind: Option<&str>,
    selected: bool,
    installed: bool,
    enabled: bool,
) -> bool {
    let h = 40.0;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), sense);
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, CornerRadius::same(6), ACCENT_SOFT);
        p.rect_filled(
            Rect::from_min_size(rect.left_top() + Vec2::new(0.0, 8.0), Vec2::new(3.0, h - 16.0)),
            CornerRadius::same(2),
            ACCENT,
        );
    } else if enabled && resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(6), CARD_HOVER);
    }
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(Vec2::new(12.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    row.spacing_mut().item_spacing.x = 8.0;
    row.vertical(|ui| {
        ui.add_space(4.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        let c = if selected { TEXT } else { BODY };
        ui.add(egui::Label::new(rt_semibold(title, 13.0).color(c)).truncate().selectable(false));
        ui.add(egui::Label::new(RichText::new(sub).size(11.0).color(MUTED)).selectable(false));
    });
    row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if installed {
            chip(ui, "installed", GOOD);
        }
        if let Some(k) = kind {
            chip(ui, k, MUTED);
        }
    });
    enabled && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn nice_category(c: &str) -> String {
    let s = c.replace('-', " ");
    let mut chars = s.chars();
    match chars.next() {
        Some(f) => f.to_uppercase().collect::<String>() + chars.as_str(),
        None => s,
    }
}

// ---------- dates ----------

/// Days since 1970-01-01 for a date like "2026-11-30T12:00:00Z".
fn day_number(iso: &str) -> Option<i64> {
    let y: i64 = iso.get(0..4)?.parse().ok()?;
    let m: i64 = iso.get(5..7)?.parse().ok()?;
    let d: i64 = iso.get(8..10)?.parse().ok()?;
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146097 + doe - 719468)
}

fn today() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| (d.as_secs() / 86400) as i64)
        .unwrap_or(0)
}

fn ago_from(iso: &str, today: i64) -> String {
    let Some(day) = day_number(iso) else { return String::new() };
    let n = (today - day).max(0);
    let plural = |n: i64, unit: &str| if n == 1 { format!("1 {unit} ago") } else { format!("{n} {unit}s ago") };
    match n {
        0 => "today".into(),
        1 => "yesterday".into(),
        2..=29 => plural(n, "day"),
        30..=364 => plural(n / 30, "month"),
        _ => plural(n / 365, "year"),
    }
}

fn ago(iso: &str) -> String {
    ago_from(iso, today())
}

fn nice_date(iso: &str) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let parts = (|| Some((iso.get(0..4)?, iso.get(5..7)?.parse::<usize>().ok()?, iso.get(8..10)?.parse::<u32>().ok()?)))();
    match parts {
        Some((y, m, d)) if (1..=12).contains(&m) => format!("{d} {} {y}", MONTHS[m - 1]),
        _ => iso.to_string(),
    }
}

// ---------- a small Markdown reader for mod descriptions ----------

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Inline {
    Text(String),
    Bold(String),
    Code(String),
    Link(String, String),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Block {
    Heading(u8, Vec<Inline>),
    Para(Vec<Inline>),
    Item { depth: usize, marker: String, text: Vec<Inline> },
    Quote(Vec<Inline>),
    Code(String),
    Rule,
}

fn decode_entities(s: &str) -> String {
    s.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let i = lower.find(&format!("{name}="))? + name.len() + 1;
    let rest = &tag[i..];
    let (q, rest) = match rest.chars().next()? {
        c @ ('"' | '\'') => (c, &rest[1..]),
        _ => (' ', rest),
    };
    let end = rest.find(q).unwrap_or(rest.len());
    Some(rest[..end].to_string())
}

/// Turn the HTML that mod pages often mix into their Markdown into plain Markdown.
fn strip_html(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut rest = src;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if rest.starts_with("<!--") {
            rest = rest.find("-->").map(|e| &rest[e + 3..]).unwrap_or("");
            continue;
        }
        let looks_like_tag = rest[1..].chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '/');
        let end = rest.find('>').filter(|e| *e < 2000);
        let (true, Some(end)) = (looks_like_tag, end) else {
            out.push('<');
            rest = &rest[1..];
            continue;
        };
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        let closing = tag.starts_with('/');
        let name: String = tag
            .trim_start_matches('/')
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        if name.starts_with("http") {
            out.push_str(tag); // an autolink like <https://...>
            continue;
        }
        match name.as_str() {
            "br" | "p" | "div" | "center" | "table" | "tr" | "ul" | "ol" | "details" | "summary" => out.push('\n'),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                out.push('\n');
                if !closing {
                    let level: usize = name[1..].parse().unwrap_or(2);
                    out.push_str(&"#".repeat(level.min(3)));
                    out.push(' ');
                }
            }
            "li" if !closing => out.push_str("\n- "),
            "b" | "strong" => out.push_str("**"),
            "code" => out.push('`'),
            "hr" => out.push_str("\n---\n"),
            "td" | "th" if !closing => out.push(' '),
            "a" if !closing => {
                // Keep the link: <a href="x">text</a> -> [text](x)
                if let (Some(href), Some(close)) = (attr(tag, "href"), rest.to_ascii_lowercase().find("</a>")) {
                    let text = strip_html(&rest[..close]);
                    out.push_str(&format!("[{}]({href})", text.trim()));
                    rest = &rest[close + 4..];
                }
            }
            _ => {} // img, span, sup, ... are dropped
        }
    }
    out.push_str(rest);
    decode_entities(&out)
}

/// Index of the `]` that closes the `[` at the start of `s`.
fn closing_bracket(s: &str) -> Option<usize> {
    let mut depth = 0;
    for (i, c) in s.char_indices() {
        match c {
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

fn push_text(out: &mut Vec<Inline>, t: &str) {
    if t.is_empty() {
        return;
    }
    if let Some(Inline::Text(last)) = out.last_mut() {
        last.push_str(t);
    } else {
        out.push(Inline::Text(t.to_string()));
    }
}

fn plain(inlines: &[Inline]) -> String {
    inlines
        .iter()
        .map(|i| match i {
            Inline::Text(t) | Inline::Bold(t) | Inline::Code(t) | Inline::Link(t, _) => t.as_str(),
        })
        .collect()
}

pub(super) fn inlines(src: &str) -> Vec<Inline> {
    let mut out = vec![];
    let mut rest = src;
    while !rest.is_empty() {
        // images are dropped: ![alt](url)
        if rest.starts_with("![") {
            if let Some(close) = closing_bracket(&rest[1..]).map(|c| c + 1) {
                if rest[close + 1..].starts_with('(') {
                    if let Some(end) = rest[close..].find(')') {
                        rest = &rest[close + end + 1..];
                        continue;
                    }
                }
            }
        }
        // links: [text](url), where text may itself hold an image (badges)
        if rest.starts_with('[') {
            if let Some(close) = closing_bracket(rest) {
                if rest[close + 1..].starts_with('(') {
                    if let Some(end) = rest[close + 1..].find(')') {
                        let text = plain(&inlines(&rest[1..close]));
                        let url = rest[close + 2..close + 1 + end].trim().to_string();
                        if !text.trim().is_empty() {
                            out.push(Inline::Link(text.trim().to_string(), url));
                        }
                        rest = &rest[close + 2 + end..];
                        continue;
                    }
                }
            }
        }
        for marker in ["**", "__"] {
            if let Some(after) = rest.strip_prefix(marker) {
                if let Some(end) = after.find(marker).filter(|e| *e > 0) {
                    out.push(Inline::Bold(plain(&inlines(&after[..end]))));
                    rest = &after[end + 2..];
                    break;
                }
            }
        }
        if let Some(after) = rest.strip_prefix('`') {
            if let Some(end) = after.find('`') {
                out.push(Inline::Code(after[..end].to_string()));
                rest = &after[end + 1..];
                continue;
            }
        }
        let Some(c) = rest.chars().next() else { break };
        // A lone `*` is italics; there's no italic font, so the stars just go.
        if c != '*' {
            let mut buf = [0u8; 4];
            push_text(&mut out, c.encode_utf8(&mut buf));
        }
        rest = &rest[c.len_utf8()..];
    }
    out
}

fn list_marker(line: &str) -> Option<(String, &str)> {
    for m in ["- ", "* ", "+ "] {
        if let Some(t) = line.strip_prefix(m) {
            return Some(("•".into(), t));
        }
    }
    let digits: String = line.chars().take_while(|c| c.is_ascii_digit()).collect();
    if !digits.is_empty() && digits.len() < 4 {
        let after = &line[digits.len()..];
        if let Some(t) = after.strip_prefix(". ").or_else(|| after.strip_prefix(") ")) {
            return Some((format!("{digits}."), t));
        }
    }
    None
}

pub(super) fn markdown_blocks(src: &str) -> Vec<Block> {
    let text = strip_html(&src.replace("\r\n", "\n"));
    let mut blocks = vec![];
    let mut para = String::new();
    let flush = |para: &mut String, blocks: &mut Vec<Block>| {
        let t = para.trim();
        if !t.is_empty() {
            let i = inlines(t);
            if !plain(&i).trim().is_empty() {
                blocks.push(Block::Para(i));
            }
        }
        para.clear();
    };
    let mut lines = text.lines();
    while let Some(raw) = lines.next() {
        let line = raw.trim_end();
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            flush(&mut para, &mut blocks);
            let fence = &trimmed[..3];
            let mut code = vec![];
            for l in lines.by_ref() {
                if l.trim_start().starts_with(fence) {
                    break;
                }
                code.push(l);
            }
            blocks.push(Block::Code(code.join("\n")));
            continue;
        }
        if trimmed.is_empty() {
            flush(&mut para, &mut blocks);
            continue;
        }
        let hashes = trimmed.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && trimmed[hashes..].starts_with(' ') {
            flush(&mut para, &mut blocks);
            let i = inlines(trimmed[hashes..].trim().trim_end_matches('#').trim());
            if !plain(&i).trim().is_empty() {
                blocks.push(Block::Heading(hashes.min(3) as u8, i));
            }
            continue;
        }
        let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
        if compact.len() >= 3 && ["-", "*", "_"].iter().any(|m| compact.chars().all(|c| c.to_string() == *m)) {
            flush(&mut para, &mut blocks);
            blocks.push(Block::Rule);
            continue;
        }
        if let Some(q) = trimmed.strip_prefix('>') {
            flush(&mut para, &mut blocks);
            let i = inlines(q.trim());
            if !plain(&i).trim().is_empty() {
                blocks.push(Block::Quote(i));
            }
            continue;
        }
        if trimmed.starts_with('|') {
            flush(&mut para, &mut blocks);
            if trimmed.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) {
                continue; // the |---|---| line under a table header
            }
            let cells: Vec<&str> = trimmed.trim_matches('|').split('|').map(|c| c.trim()).filter(|c| !c.is_empty()).collect();
            let i = inlines(&cells.join("   ·   "));
            if !plain(&i).trim().is_empty() {
                blocks.push(Block::Para(i));
            }
            continue;
        }
        if let Some((marker, t)) = list_marker(trimmed) {
            flush(&mut para, &mut blocks);
            let indent = line.len() - trimmed.len();
            let i = inlines(t.trim());
            if !plain(&i).trim().is_empty() {
                blocks.push(Block::Item { depth: (indent / 2).min(4), marker, text: i });
            }
            continue;
        }
        if !para.is_empty() {
            para.push(' ');
        }
        para.push_str(trimmed);
    }
    flush(&mut para, &mut blocks);
    blocks
}

fn render_inlines(ui: &mut egui::Ui, parts: &[Inline], size: f32, color: Color32) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(0.0, 2.0);
        ui.spacing_mut().interact_size.y = 18.0;
        for part in parts {
            match part {
                Inline::Text(t) => {
                    ui.label(RichText::new(t).size(size).color(color));
                }
                Inline::Bold(t) => {
                    ui.label(rt_semibold(t, size).color(TEXT));
                }
                Inline::Code(t) => {
                    ui.label(RichText::new(t).monospace().size(size - 1.5).color(TEXT).background_color(CHIP_BG));
                }
                Inline::Link(t, url) => {
                    let r = ui
                        .add(egui::Label::new(RichText::new(t).size(size).color(ACCENT_HOT)).sense(Sense::click()))
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(url);
                    if r.clicked() && (url.starts_with("http://") || url.starts_with("https://")) {
                        let _ = open::that(url.as_str());
                    }
                }
            }
        }
    });
}

fn render_markdown(ui: &mut egui::Ui, blocks: &[Block]) {
    ui.spacing_mut().item_spacing.y = 6.0;
    for (n, b) in blocks.iter().enumerate() {
        match b {
            Block::Heading(level, t) => {
                if n > 0 {
                    ui.add_space(8.0);
                }
                let size = match level {
                    1 => 20.0,
                    2 => 17.0,
                    _ => 15.0,
                };
                ui.label(rt_bold(plain(t), size).color(TEXT));
            }
            Block::Para(t) => render_inlines(ui, t, 13.5, BODY),
            Block::Item { depth, marker, text } => {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(0.0, 0.0);
                    ui.add_space(4.0 + *depth as f32 * 18.0);
                    let w = if marker == "•" { 16.0 } else { 24.0 };
                    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 18.0), Sense::hover());
                    let (font, y) = if marker == "•" { (FontId::proportional(16.0), 12.0) } else { (FontId::proportional(13.5), 12.0) };
                    ui.painter().text(Pos2::new(r.left(), r.top() + y), Align2::LEFT_CENTER, marker, font, MUTED);
                    ui.vertical(|ui| render_inlines(ui, text, 13.5, BODY));
                });
            }
            Block::Quote(t) => {
                egui::Frame::new()
                    .fill(Color32::from_rgb(29, 30, 34))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        render_inlines(ui, t, 13.0, MUTED);
                    });
            }
            Block::Code(code) => {
                egui::Frame::new()
                    .fill(Color32::from_rgb(14, 15, 17))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(code).monospace().size(12.0).color(BODY));
                    });
            }
            Block::Rule => {
                ui.add_space(2.0);
                let w = ui.available_width();
                let (r, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::ZERO, BORDER);
                ui.add_space(2.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_with_html_badges_lists_and_code() {
        let src = "<p align=\"center\"><img src=\"logo.png\"></p>\n\n\
                   # Sodium\n\n\
                   [![Badge](https://img/x.svg)](https://x)\n\n\
                   A **fast** rendering mod, see [the wiki](https://wiki).\n\
                   Second line of the same paragraph.\n\n\
                   - one\n  - nested `code`\n1. first\n\n\
                   > a quote\n\n---\n\n```\nlet x = 1;\n```\n\
                   | a | b |\n|---|---|\n| 1 | 2 |\n\
                   <h2>Credits</h2>\n<a href=\"https://me\">Me</a> &amp; you";
        let b = markdown_blocks(src);
        assert_eq!(b[0], Block::Heading(1, vec![Inline::Text("Sodium".into())]));
        assert_eq!(
            b[1],
            Block::Para(vec![
                Inline::Text("A ".into()),
                Inline::Bold("fast".into()),
                Inline::Text(" rendering mod, see ".into()),
                Inline::Link("the wiki".into(), "https://wiki".into()),
                Inline::Text(". Second line of the same paragraph.".into()),
            ])
        );
        assert_eq!(b[2], Block::Item { depth: 0, marker: "•".into(), text: vec![Inline::Text("one".into())] });
        assert_eq!(
            b[3],
            Block::Item { depth: 1, marker: "•".into(), text: vec![Inline::Text("nested ".into()), Inline::Code("code".into())] }
        );
        assert_eq!(b[4], Block::Item { depth: 0, marker: "1.".into(), text: vec![Inline::Text("first".into())] });
        assert_eq!(b[5], Block::Quote(vec![Inline::Text("a quote".into())]));
        assert_eq!(b[6], Block::Rule);
        assert_eq!(b[7], Block::Code("let x = 1;".into()));
        assert_eq!(b[8], Block::Para(vec![Inline::Text("a   ·   b".into())]));
        assert_eq!(b[9], Block::Para(vec![Inline::Text("1   ·   2".into())]));
        assert_eq!(b[10], Block::Heading(2, vec![Inline::Text("Credits".into())]));
        assert_eq!(
            b[11],
            Block::Para(vec![Inline::Link("Me".into(), "https://me".into()), Inline::Text(" & you".into())])
        );
        assert_eq!(b.len(), 12);
    }

    #[test]
    fn dates_read_naturally() {
        let today = day_number("2026-12-14T00:00:00Z").unwrap();
        assert_eq!(ago_from("2026-12-14T08:00:00Z", today), "today");
        assert_eq!(ago_from("2026-12-13T08:00:00Z", today), "yesterday");
        assert_eq!(ago_from("2026-12-04T08:00:00Z", today), "10 days ago");
        assert_eq!(ago_from("2026-10-01T08:00:00Z", today), "2 months ago");
        assert_eq!(ago_from("2024-11-01T08:00:00Z", today), "2 years ago");
        assert_eq!(nice_date("2026-03-05T10:00:00Z"), "5 Mar 2026");
        assert_eq!(day_number("1970-01-01"), Some(0));
    }
}
