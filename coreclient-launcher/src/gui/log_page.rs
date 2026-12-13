//! The Log page. Game output arrives as Mojang's log4j XML events (or plain `[time] [thread/LEVEL]` lines
//! on some versions); it's parsed into entries with a time, level, source and message, then shown as a
//! filterable, searchable list. Stack traces fold under the line they belong to.

use std::collections::{HashSet, VecDeque};

use super::*;

const MAX_ENTRIES: usize = 5000;
const ROW_H: f32 = 22.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

impl Level {
    fn parse(s: &str) -> Level {
        match s.trim().to_ascii_uppercase().as_str() {
            "WARN" | "WARNING" => Level::Warn,
            "ERROR" | "FATAL" | "SEVERE" => Level::Error,
            "DEBUG" | "TRACE" => Level::Debug,
            _ => Level::Info,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Level::Debug => "DEBUG",
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Entry {
    pub id: u64,
    pub time: String,
    pub level: Level,
    /// Who wrote it: "launcher", "mods", or the game's logger ("Minecraft", "FabricLoader", ...).
    pub source: String,
    pub game: bool,
    pub text: String,
    /// Further lines: stack traces and multi-line messages.
    pub details: Vec<String>,
}

#[derive(Debug, PartialEq)]
enum Out {
    New(Entry),
    More(String),
    Nothing,
}

#[derive(Clone, Copy, PartialEq)]
enum Cdata {
    Message,
    Throwable,
}

struct Partial {
    time: String,
    level: Level,
    source: String,
    message: Vec<String>,
    throwable: Vec<String>,
}

#[derive(Default)]
struct Parser {
    event: Option<Partial>,
    cdata: Option<Cdata>,
}

fn xml_attr(tag: &str, name: &str) -> String {
    let key = format!("{name}=\"");
    tag.find(&key)
        .map(|i| {
            let rest = &tag[i + key.len()..];
            rest[..rest.find('"').unwrap_or(rest.len())].to_string()
        })
        .unwrap_or_default()
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// "net.minecraft.client.Minecraft" -> "Minecraft", "FabricLoader/GameProvider" -> "FabricLoader".
fn short_logger(logger: &str) -> String {
    let last = logger.rsplit('.').next().unwrap_or(logger);
    last.split('/').next().unwrap_or(last).to_string()
}

fn clock_time(ms: i64) -> String {
    use chrono::TimeZone;
    match chrono::Local.timestamp_millis_opt(ms) {
        chrono::LocalResult::Single(t) => t.format("%H:%M:%S").to_string(),
        _ => String::new(),
    }
}

fn now() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

impl Parser {
    fn cdata_target(&mut self) -> Option<&mut Vec<String>> {
        let ev = self.event.as_mut()?;
        Some(match self.cdata? {
            Cdata::Message => &mut ev.message,
            Cdata::Throwable => &mut ev.throwable,
        })
    }

    /// Text inside `<![CDATA[ ... ]]>`, which may run over several lines.
    fn take_cdata(&mut self, text: &str) {
        let (part, done) = match text.find("]]>") {
            Some(end) => (&text[..end], true),
            None => (text, false),
        };
        if let Some(t) = self.cdata_target() {
            t.push(part.to_string());
        }
        if done {
            self.cdata = None;
        }
    }

    fn feed(&mut self, line: &str, now: &dyn Fn() -> String) -> Out {
        if self.cdata.is_some() {
            self.take_cdata(line);
            return Out::Nothing;
        }
        let t = line.trim();
        if self.event.is_some() {
            for (tag, kind) in [("<log4j:Message>", Cdata::Message), ("<log4j:Throwable>", Cdata::Throwable)] {
                if let Some(rest) = t.strip_prefix(tag) {
                    if let Some(inner) = rest.strip_prefix("<![CDATA[") {
                        self.cdata = Some(kind);
                        self.take_cdata(inner);
                    } else {
                        // Not wrapped in CDATA: plain escaped text up to the closing tag.
                        let end = rest.find("</log4j:").unwrap_or(rest.len());
                        let ev = self.event.as_mut().unwrap();
                        let target = if kind == Cdata::Message { &mut ev.message } else { &mut ev.throwable };
                        target.push(unescape(&rest[..end]));
                    }
                    return Out::Nothing;
                }
            }
            if t.starts_with("</log4j:Event>") {
                let ev = self.event.take().unwrap();
                let mut lines: Vec<String> = ev.message.into_iter().chain(ev.throwable).collect();
                while lines.last().is_some_and(|l| l.trim().is_empty()) {
                    lines.pop();
                }
                let text = if lines.is_empty() { String::new() } else { lines.remove(0) };
                return Out::New(Entry {
                    id: 0,
                    time: ev.time,
                    level: ev.level,
                    source: ev.source,
                    game: true,
                    text,
                    details: lines,
                });
            }
            return Out::Nothing; // properties and other parts of the event
        }
        if t.starts_with("<log4j:Event") {
            let logger = xml_attr(t, "logger");
            let thread = xml_attr(t, "thread");
            let time = xml_attr(t, "timestamp").parse::<i64>().map(clock_time).unwrap_or_else(|_| now());
            self.event = Some(Partial {
                time,
                level: Level::parse(&xml_attr(t, "level")),
                source: if logger.is_empty() { thread } else { short_logger(&logger) },
                message: vec![],
                throwable: vec![],
            });
            return Out::Nothing;
        }

        // Plain text from here on.
        if t.is_empty() {
            return Out::Nothing;
        }
        let indented = line.starts_with([' ', '\t']);
        if (indented && (t.starts_with("at ") || t.starts_with("...")))
            || t.starts_with("Caused by:")
            || t.starts_with("Suppressed:")
        {
            return Out::More(line.trim_end().to_string());
        }
        for tag in ["launcher", "mods", "update"] {
            if let Some(rest) = line.strip_prefix(&format!("[{tag}] ")) {
                let lower = rest.to_ascii_lowercase();
                let level = if lower.starts_with("launch failed") || lower.starts_with("error") {
                    Level::Error
                } else if lower.contains("failed") || lower.contains("couldn't") || lower.contains("not found") {
                    Level::Warn
                } else {
                    Level::Info
                };
                return Out::New(Entry {
                    id: 0,
                    time: now(),
                    level,
                    source: tag.into(),
                    game: false,
                    text: rest.to_string(),
                    details: vec![],
                });
            }
        }
        if let Some(e) = parse_plain(line) {
            return Out::New(e);
        }
        Out::New(Entry { id: 0, time: now(), level: Level::Info, source: "game".into(), game: true, text: line.trim_end().into(), details: vec![] })
    }
}

/// `[12:34:56] [Render thread/INFO]: message` or Fabric's `[12:34:56] [main/INFO] (FabricLoader) message`.
fn parse_plain(line: &str) -> Option<Entry> {
    let rest = line.strip_prefix('[')?;
    let close = rest.find(']')?;
    let time = &rest[..close];
    if time.len() < 8 || !time.chars().all(|c| c.is_ascii_digit() || c == ':' || c == '.') {
        return None;
    }
    let rest = rest[close + 1..].trim_start().strip_prefix('[')?;
    let close = rest.find(']')?;
    let (thread, level) = rest[..close].rsplit_once('/')?;
    let mut msg = rest[close + 1..].trim_start();
    msg = msg.strip_prefix(':').unwrap_or(msg).trim_start();
    let mut source = thread.to_string();
    if let Some(inner) = msg.strip_prefix('(') {
        if let Some(end) = inner.find(')') {
            source = short_logger(&inner[..end]);
            msg = inner[end + 1..].trim_start();
        }
    }
    Some(Entry {
        id: 0,
        time: time[..8].to_string(),
        level: Level::parse(level),
        source,
        game: true,
        text: msg.to_string(),
        details: vec![],
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Filter {
    All,
    Warnings,
    Errors,
}

pub(super) struct LogBook {
    entries: VecDeque<Entry>,
    parser: Parser,
    next_id: u64,
    filter: Filter,
    search: String,
    expanded: HashSet<u64>,
    crashed: bool,
}

impl Default for LogBook {
    fn default() -> Self {
        Self {
            entries: VecDeque::new(),
            parser: Parser::default(),
            next_id: 1,
            filter: Filter::All,
            search: String::new(),
            expanded: HashSet::new(),
            crashed: false,
        }
    }
}

impl LogBook {
    /// Add one raw line of output.
    pub fn push(&mut self, raw: &str) {
        match self.parser.feed(raw, &now) {
            Out::New(mut e) => {
                if e.text.contains("Minecraft Crash Report") || e.text.contains("Game crashed!") {
                    self.crashed = true;
                }
                e.id = self.next_id;
                self.next_id += 1;
                self.entries.push_back(e);
                while self.entries.len() > MAX_ENTRIES {
                    if let Some(old) = self.entries.pop_front() {
                        self.expanded.remove(&old.id);
                    }
                }
            }
            Out::More(l) => {
                if let Some(last) = self.entries.back_mut() {
                    last.details.push(l);
                }
            }
            Out::Nothing => {}
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.expanded.clear();
        self.parser = Parser::default();
        self.crashed = false;
    }

    fn matches(&self, e: &Entry) -> bool {
        let level_ok = match self.filter {
            Filter::All => true,
            Filter::Warnings => e.level == Level::Warn,
            Filter::Errors => e.level == Level::Error,
        };
        if !level_ok {
            return false;
        }
        let q = self.search.trim().to_lowercase();
        q.is_empty()
            || e.text.to_lowercase().contains(&q)
            || e.source.to_lowercase().contains(&q)
            || e.details.iter().any(|d| d.to_lowercase().contains(&q))
    }
}

fn entry_text(e: &Entry, with_details: bool) -> String {
    let mut s = format!("[{}] [{}/{}] {}", e.time, e.source, e.level.label(), e.text);
    if with_details {
        for d in &e.details {
            s.push('\n');
            s.push_str(d);
        }
    }
    s
}

fn level_colors(level: Level) -> (Color32, Color32) {
    // (tag colour, message colour)
    match level {
        Level::Error => (Color32::from_rgb(236, 98, 88), Color32::from_rgb(242, 160, 152)),
        Level::Warn => (Color32::from_rgb(222, 160, 82), Color32::from_rgb(232, 196, 150)),
        Level::Debug => (Color32::from_rgb(88, 92, 100), Color32::from_rgb(140, 143, 150)),
        Level::Info => (Color32::from_rgb(88, 92, 100), Color32::from_rgb(208, 210, 215)),
    }
}

/// One line of text cut to `width` with an ellipsis.
fn one_line(ui: &egui::Ui, text: &str, font: FontId, color: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.replace('\t', "    "), font, color);
    job.wrap = egui::text::TextWrapping {
        max_width: width.max(10.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    ui.painter().layout_job(job)
}

enum Row {
    Main(usize),
    Detail(usize, usize),
}

fn segment(ui: &mut egui::Ui, label: &str, count: usize, on: bool) -> bool {
    let text = if count > 0 { format!("{label}  {count}") } else { label.to_string() };
    let galley = ui.painter().layout_no_wrap(text, semibold(12.5), if on { TEXT } else { MUTED });
    let size = Vec2::new(galley.size().x + 22.0, 28.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let fill = if on {
        Color32::from_rgb(44, 46, 52)
    } else if resp.hovered() {
        CARD_HOVER
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, TEXT);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

impl App {
    pub(super) fn log_page(&mut self, ui: &mut egui::Ui) {
        section_title(ui, "Log", "What the launcher and the game printed this session.");

        let warn_count = self.log.entries.iter().filter(|e| e.level == Level::Warn).count();
        let err_count = self.log.entries.iter().filter(|e| e.level == Level::Error).count();

        if self.log.crashed {
            let dir = self.paths.instance(&self.cfg.instance_for_version()).join("crash-reports");
            egui::Frame::new()
                .fill(Color32::from_rgb(52, 26, 26))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(rt_semibold("The game crashed.", 13.5).color(TEXT));
                        ui.label(RichText::new("The crash report has the details.").size(13.0).color(Color32::from_rgb(220, 190, 186)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Open crash reports").clicked() {
                                let _ = std::fs::create_dir_all(&dir);
                                let _ = open::that(&dir);
                            }
                            if ui.button("Show errors").clicked() {
                                self.log.filter = Filter::Errors;
                            }
                        });
                    });
                });
            ui.add_space(8.0);
        }

        // Toolbar
        let mut copy = false;
        ui.horizontal(|ui| {
            egui::Frame::new()
                .fill(CARD)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(3))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.horizontal(|ui| {
                        if segment(ui, "All", 0, self.log.filter == Filter::All) {
                            self.log.filter = Filter::All;
                        }
                        if segment(ui, "Warnings", warn_count, self.log.filter == Filter::Warnings) {
                            self.log.filter = Filter::Warnings;
                        }
                        if segment(ui, "Errors", err_count, self.log.filter == Filter::Errors) {
                            self.log.filter = Filter::Errors;
                        }
                    });
                });
            ui.add_space(6.0);
            ui.add(
                egui::TextEdit::singleline(&mut self.log.search)
                    .hint_text("Search the log")
                    .margin(Margin::symmetric(10, 7))
                    .desired_width(240.0),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_sized([70.0, 32.0], egui::Button::new("Clear")).clicked() {
                    self.log.clear();
                }
                if ui.add_sized([110.0, 32.0], egui::Button::new("Logs folder")).clicked() {
                    let dir = self.paths.instance(&self.cfg.instance_for_version()).join("logs");
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = open::that(dir);
                }
                if ui.add_sized([70.0, 32.0], egui::Button::new("Copy")).on_hover_text("Copy the lines shown below").clicked() {
                    copy = true;
                }
            });
        });
        ui.add_space(8.0);

        // Which entries and lines to show
        let shown: Vec<usize> = (0..self.log.entries.len()).filter(|&i| self.log.matches(&self.log.entries[i])).collect();
        let mut rows = Vec::with_capacity(shown.len());
        for &i in &shown {
            rows.push(Row::Main(i));
            let e = &self.log.entries[i];
            if self.log.expanded.contains(&e.id) {
                rows.extend((0..e.details.len()).map(|d| Row::Detail(i, d)));
            }
        }
        if copy {
            let text: Vec<String> = shown.iter().map(|&i| entry_text(&self.log.entries[i], true)).collect();
            ui.ctx().copy_text(text.join("\n"));
        }

        let height = (ui.clip_rect().bottom() - ui.cursor().top() - 52.0).max(260.0);
        let mut toggle = None;
        let mut copy_one: Option<String> = None;
        egui::Frame::new()
            .fill(Color32::from_rgb(12, 13, 15))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(4, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if rows.is_empty() {
                    ui.allocate_ui_with_layout(
                        Vec2::new(ui.available_width(), height),
                        egui::Layout::centered_and_justified(egui::Direction::TopDown),
                        |ui| {
                            let msg = if self.log.entries.is_empty() {
                                "Nothing here yet. Press Play and the launcher's and game's output shows up here."
                            } else {
                                "No lines match."
                            };
                            ui.label(RichText::new(msg).color(MUTED));
                        },
                    );
                    return;
                }
                // show_rows spaces rows by row height + item spacing, so the spacing has to be zero here.
                ui.spacing_mut().item_spacing.y = 0.0;
                let mono = FontId::monospace(12.5);
                let small = FontId::monospace(11.5);
                egui::ScrollArea::vertical()
                    .id_salt("log-rows")
                    .auto_shrink([false, false])
                    .max_height(height)
                    .min_scrolled_height(height)
                    .stick_to_bottom(true)
                    .show_rows(ui, ROW_H, rows.len(), |ui, range| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for row in &rows[range] {
                            let w = ui.available_width();
                            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, ROW_H), Sense::click());
                            let p = ui.painter();
                            let x_time = rect.left() + 10.0;
                            let x_level = x_time + 66.0;
                            let x_source = x_level + 50.0;
                            let x_msg = x_source + 118.0;
                            let mid = rect.center().y;
                            match *row {
                                Row::Main(i) => {
                                    let e = &self.log.entries[i];
                                    let (tag_c, msg_c) = level_colors(e.level);
                                    let tint = match e.level {
                                        Level::Error => Some(Color32::from_rgba_unmultiplied(220, 80, 72, 22)),
                                        Level::Warn => Some(Color32::from_rgba_unmultiplied(222, 160, 82, 14)),
                                        _ => None,
                                    };
                                    if let Some(t) = tint {
                                        p.rect_filled(rect, CornerRadius::same(3), t);
                                    }
                                    if resp.hovered() {
                                        p.rect_filled(rect, CornerRadius::same(3), Color32::from_white_alpha(8));
                                    }
                                    p.text(Pos2::new(x_time, mid), Align2::LEFT_CENTER, &e.time, small.clone(), Color32::from_rgb(96, 100, 108));
                                    p.text(Pos2::new(x_level, mid), Align2::LEFT_CENTER, e.level.label(), semibold(10.5), tag_c);
                                    let src_c = if e.game { Color32::from_rgb(124, 150, 186) } else { Color32::from_rgb(118, 170, 140) };
                                    let src = one_line(ui, &e.source, small.clone(), src_c, x_msg - x_source - 12.0);
                                    p.galley(Pos2::new(x_source, mid - src.size().y / 2.0), src, src_c);
                                    let extra = e.details.len();
                                    let right_pad = if extra > 0 { 96.0 } else { 10.0 };
                                    let msg = one_line(ui, &e.text, mono.clone(), msg_c, rect.right() - x_msg - right_pad);
                                    p.galley(Pos2::new(x_msg, mid - msg.size().y / 2.0), msg, msg_c);
                                    if extra > 0 {
                                        let open = self.log.expanded.contains(&e.id);
                                        let label = if open { "hide".to_string() } else { format!("+{extra} lines") };
                                        p.text(
                                            Pos2::new(rect.right() - 10.0, mid),
                                            Align2::RIGHT_CENTER,
                                            label,
                                            FontId::proportional(11.5),
                                            if resp.hovered() { TEXT } else { MUTED },
                                        );
                                        if resp.clicked() {
                                            toggle = Some(e.id);
                                        }
                                    }
                                    let resp = if extra > 0 { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp };
                                    resp.context_menu(|ui| {
                                        if ui.button("Copy line").clicked() {
                                            copy_one = Some(entry_text(e, false));
                                            ui.close();
                                        }
                                        if extra > 0 && ui.button("Copy with stack trace").clicked() {
                                            copy_one = Some(entry_text(e, true));
                                            ui.close();
                                        }
                                    });
                                }
                                Row::Detail(i, d) => {
                                    let e = &self.log.entries[i];
                                    p.rect_filled(rect, CornerRadius::ZERO, Color32::from_rgb(17, 18, 21));
                                    p.line_segment(
                                        [Pos2::new(x_msg - 8.0, rect.top()), Pos2::new(x_msg - 8.0, rect.bottom())],
                                        Stroke::new(1.0, BORDER),
                                    );
                                    let c = Color32::from_rgb(150, 154, 162);
                                    let g = one_line(ui, &e.details[d], small.clone(), c, rect.right() - x_msg - 10.0);
                                    p.galley(Pos2::new(x_msg, mid - g.size().y / 2.0), g, c);
                                    resp.context_menu(|ui| {
                                        if ui.button("Copy with stack trace").clicked() {
                                            copy_one = Some(entry_text(e, true));
                                            ui.close();
                                        }
                                    });
                                }
                            }
                        }
                    });
            });
        if let Some(id) = toggle {
            if !self.log.expanded.remove(&id) {
                self.log.expanded.insert(id);
            }
        }
        if let Some(t) = copy_one {
            ui.ctx().copy_text(t);
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(format!(
                "{} of {} lines · right-click a line to copy it · the full game log is in the logs folder",
                shown.len(),
                self.log.entries.len()
            ))
            .size(12.0)
            .color(MUTED),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed_all(lines: &[&str]) -> Vec<Entry> {
        let mut book = LogBook::default();
        for l in lines {
            book.push(l);
        }
        book.entries.into_iter().collect()
    }

    #[test]
    fn reads_mojang_xml_events_with_multiline_throwables() {
        let got = feed_all(&[
            r#"<log4j:Event logger="net.minecraft.client.Minecraft" timestamp="1797200000000" level="INFO" thread="Render thread">"#,
            "  <log4j:Message><![CDATA[Setting user: eymen]]></log4j:Message>",
            "</log4j:Event>",
            r#"<log4j:Event logger="net.minecraft.server.Main" timestamp="1797200000000" level="ERROR" thread="Server thread">"#,
            "  <log4j:Message><![CDATA[Failed to load chunk]]></log4j:Message>",
            "  <log4j:Throwable><![CDATA[java.lang.IllegalStateException: bad",
            "\tat a.b.C.run(C.java:10)",
            "]]></log4j:Throwable>",
            "</log4j:Event>",
        ]);
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].source.as_str(), got[0].level, got[0].text.as_str()), ("Minecraft", Level::Info, "Setting user: eymen"));
        assert!(got[0].game && got[0].details.is_empty() && got[0].time.len() == 8);
        assert_eq!(got[1].level, Level::Error);
        assert_eq!(got[1].text, "Failed to load chunk");
        assert_eq!(got[1].details, vec!["java.lang.IllegalStateException: bad".to_string(), "\tat a.b.C.run(C.java:10)".into()]);
    }

    #[test]
    fn reads_plain_lines_launcher_lines_and_stack_traces() {
        let got = feed_all(&[
            "[launcher] profile fabric-loader-0.19.5-26.1.2",
            "[mods] sodium: lookup failed (timeout), skipped",
            "[12:01:02] [main/INFO] (FabricLoader/GameProvider) Loading Minecraft 26.1.2",
            "[12:01:03] [Render thread/WARN]: Missing sound",
            "Exception in thread \"main\" java.lang.RuntimeException: boom",
            "\tat net.x.Y.z(Y.java:1)",
            "Caused by: java.io.IOException: nope",
            "\t... 3 more",
        ]);
        assert_eq!(got.len(), 5);
        assert_eq!((got[0].source.as_str(), got[0].level, got[0].game), ("launcher", Level::Info, false));
        assert_eq!((got[1].source.as_str(), got[1].level), ("mods", Level::Warn));
        assert_eq!((got[2].time.as_str(), got[2].source.as_str(), got[2].text.as_str()), ("12:01:02", "FabricLoader", "Loading Minecraft 26.1.2"));
        assert_eq!((got[3].source.as_str(), got[3].level, got[3].text.as_str()), ("Render thread", Level::Warn, "Missing sound"));
        assert_eq!(got[4].details.len(), 3);
    }

    #[test]
    fn filters_and_search() {
        let mut book = LogBook::default();
        for l in ["[12:00:00] [main/INFO]: hello", "[12:00:01] [main/WARN]: careful", "[12:00:02] [main/ERROR]: broken"] {
            book.push(l);
        }
        book.filter = Filter::Warnings;
        assert_eq!(book.entries.iter().filter(|e| book.matches(e)).count(), 1);
        book.filter = Filter::All;
        book.search = "BROK".into();
        assert_eq!(book.entries.iter().filter(|e| book.matches(e)).count(), 1);
    }
}
