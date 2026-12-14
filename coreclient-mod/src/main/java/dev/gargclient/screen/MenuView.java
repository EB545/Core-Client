package dev.gargclient.screen;

import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

/**
 * The Right Shift menu, drawn through a small {@link Canvas} so it doesn't depend on Minecraft directly.
 *
 * Layout: a see-through slate panel with a header (logo, MODS / SETTINGS tabs, close), a left column
 * (overview and quick actions, Edit HUD layout at the bottom) and a main area: category chips and search
 * above a grid of mod tiles. A tile's border is green when the mod is on and red when it's off; click the
 * tile to switch it, click its gear for the mod's page (live preview, position).
 */
public final class MenuView {

	public enum Style {
		/** Body text. */
		REGULAR,
		/** Titles and names. */
		BOLD,
		/** Small letter-spaced capitals for tabs, chips and buttons. */
		SMALL
	}

	/** Drawing primitives, in GUI-scaled pixels. Colors are ARGB. */
	public interface Canvas {
		void fill(int x1, int y1, int x2, int y2, int color);

		void text(String s, int x, int y, int color, Style style);

		int width(String s, Style style);

		/** The 16x16 icon for a mod. */
		void icon(String modId, int x, int y);

		/** Draw the mod itself, centered in the box, as it looks on the HUD. */
		void preview(String modId, int x, int y, int w, int h);

		void scissor(int x1, int y1, int x2, int y2);

		void noScissor();
	}

	public interface Mod {
		String id();

		String name();

		String description();

		String category();

		boolean enabled();

		int x();

		int y();
	}

	public interface Model {
		List<? extends Mod> mods();

		void toggle(Mod m);

		void setAll(boolean on);

		void resetPosition(Mod m);

		void openEditor();

		void close();

		boolean flag(String key);

		void flip(String key);

		int value(String key);

		void set(String key, int value);

		void resetLayout();
	}

	// ---- palette ----
	private static final int DIM = 0x50000000;
	private static final int PANEL = 0xC41D222B;
	private static final int PANEL_EDGE = 0x8C9AA3B2;
	private static final int HEADER = 0xC0141820;
	private static final int TILE = 0x5A0F1218;
	private static final int TILE_HOVER = 0x7A2A3241;
	private static final int ROW = 0x6A10141A;
	private static final int CHIP = 0x9A34405A;
	private static final int CHIP_HOVER = 0xC0435069;
	private static final int FIELD = 0x8A0D1015;
	private static final int OUTLINE = 0x5AB4BCC8;
	private static final int DIVIDER = 0x40B4BCC8;
	private static final int TEXT = 0xFFE9ECF1;
	private static final int MUTED = 0xFF9CA3AF;
	private static final int FAINT = 0xFF6E7684;
	private static final int ON = 0xFF3FA866;
	private static final int OFF = 0xFFBE4650;

	public static final int[] ACCENTS = {0xFF4C8BF5, 0xFF55D6E8, 0xFF4ADE80, 0xFFF28C38, 0xFFFF5C5C, 0xFFFF6FB5, 0xFFA678FF};
	public static final int[] TEXT_COLORS = {0xFFFFFFFF, 0xFFD0D3DA, 0xFF55FFFF, 0xFFFFFF55, 0xFF55FF55, 0xFFFF88CC};
	public static final int[] BG_ALPHAS = {0x00, 0x40, 0x6F, 0xA0, 0xD0};
	private static final String[] BG_NAMES = {"Off", "Light", "Normal", "Dark", "Solid"};

	private static final String[] CATEGORIES = {"All", "Combat", "Player", "World", "Info"};

	private static final int HEADER_H = 30;
	private static final int LEFT_W = 118;

	private enum Tab { MODS, SETTINGS }

	private record Hit(int x, int y, int w, int h, Runnable action) {
		boolean contains(double mx, double my) {
			return mx >= x && my >= y && mx < x + w && my < y + h;
		}
	}

	private final Model model;
	private final List<Hit> hits = new ArrayList<>();

	public int width;
	public int height;

	private static Tab tab = Tab.MODS;
	private static int category;
	private String search = "";
	private boolean searchFocused;
	private String open;
	private double scroll;
	private int maxScroll;
	private int contentX;
	private int contentY;
	private int contentW;
	private int contentH;
	private long resetArmedAt = -10_000L;
	private long now;
	private boolean clipHits;

	public MenuView(Model model) {
		this.model = model;
	}

	// =====================================================================
	// Drawing

	public void render(Canvas c, int mx, int my, long now) {
		this.now = now;
		hits.clear();
		c.fill(0, 0, width, height, DIM);

		int pw = Math.min(500, width - 20);
		int ph = Math.min(306, height - 20);
		int px = (width - pw) / 2;
		int py = (height - ph) / 2;
		hits.add(new Hit(0, 0, width, height, () -> searchFocused = false));

		round(c, px, py, pw, ph, R_MED, ALL, PANEL);
		outline(c, px, py, pw, ph, R_MED, PANEL_EDGE);
		round(c, px + 1, py + 1, pw - 2, HEADER_H - 1, R_SMALL, TL | TR, HEADER);
		c.fill(px + 1, py + HEADER_H, px + pw - 1, py + HEADER_H + 1, DIVIDER);
		hits.add(new Hit(px, py, pw, ph, () -> { }));

		header(c, px, py, pw, mx, my);

		int bodyY = py + HEADER_H + 7;
		int bodyH = ph - HEADER_H - 14;
		leftColumn(c, px + 7, bodyY, LEFT_W, bodyH, mx, my);
		c.fill(px + 7 + LEFT_W + 6, bodyY, px + 7 + LEFT_W + 7, bodyY + bodyH, DIVIDER);

		int x = px + 7 + LEFT_W + 13;
		int w = px + pw - 8 - x;
		if (tab == Tab.SETTINGS) {
			contentX = x;
			contentY = bodyY;
			contentW = w;
			contentH = bodyH;
			settings(c, mx, my);
			return;
		}
		Mod opened = open == null ? null : find(open);
		if (opened != null) {
			contentX = x;
			contentY = bodyY + 26;
			contentW = w;
			contentH = bodyH - 26;
			modPage(c, opened, x, bodyY, w, mx, my);
		} else {
			open = null;
			chips(c, x, bodyY, w, mx, my);
			contentX = x;
			contentY = bodyY + 23;
			contentW = w;
			contentH = bodyH - 23;
			grid(c, filtered(), mx, my);
		}
	}

	private void header(Canvas c, int px, int py, int pw, int mx, int my) {
		int acc = accent();
		// Logo: an accent ring with a dot, then the name.
		int lx = px + 12;
		int ly = py + 8;
		outline(c, lx, ly, 14, 14, R_MED, acc);
		outline(c, lx + 1, ly + 1, 12, 12, R_MED, withAlpha(acc, 0x70));
		round(c, lx + 4, ly + 4, 6, 6, R_SMALL, ALL, acc);
		c.text("CORE", lx + 21, ly + 3, TEXT, Style.BOLD);
		c.text("CLIENT", lx + 21 + c.width("CORE", Style.BOLD) + 3, ly + 3, MUTED, Style.REGULAR);

		int tx = px + 136;
		tx = tabButton(c, tx, py + 7, "MODS", tab == Tab.MODS, mx, my, () -> {
			tab = Tab.MODS;
			scroll = 0;
		}) + 5;
		tabButton(c, tx, py + 7, "SETTINGS", tab == Tab.SETTINGS, mx, my, () -> {
			tab = Tab.SETTINGS;
			searchFocused = false;
			scroll = 0;
		});

		int cx = px + pw - 24;
		boolean hover = inside(mx, my, cx, py + 7, 16, 16);
		round(c, cx, py + 7, 16, 16, R_SMALL, ALL, hover ? 0x60FFFFFF : 0x28FFFFFF);
		outline(c, cx, py + 7, 16, 16, R_SMALL, hover ? 0xC0FFFFFF : OUTLINE);
		cross(c, cx + 8, py + 15, TEXT);
		hits.add(new Hit(cx, py + 7, 16, 16, model::close));
	}

	private int tabButton(Canvas c, int x, int y, String label, boolean active, int mx, int my, Runnable action) {
		int w = spacedWidth(c, label) + 20;
		int h = 16;
		boolean hover = inside(mx, my, x, y, w, h);
		round(c, x, y, w, h, R_SMALL, ALL, active ? 0x4AFFFFFF : hover ? 0x26FFFFFF : 0x14FFFFFF);
		outline(c, x, y, w, h, R_SMALL, active ? 0xB0FFFFFF : OUTLINE);
		spaced(c, label, x + 10, y + 5, active ? TEXT : MUTED);
		hits.add(new Hit(x, y, w, h, action));
		return x + w;
	}

	private void leftColumn(Canvas c, int x, int y, int w, int h, int mx, int my) {
		List<? extends Mod> mods = model.mods();
		int on = 0;
		for (Mod m : mods) {
			if (m.enabled()) {
				on++;
			}
		}
		spaced(c, "OVERVIEW", x + 2, y + 2, FAINT);
		int ry = y + 12;
		infoRow(c, x, ry, w, "Mods on", String.valueOf(on), ON);
		infoRow(c, x, ry + 17, w, "Mods off", String.valueOf(mods.size() - on), OFF);
		infoRow(c, x, ry + 34, w, "Total", String.valueOf(mods.size()), MUTED);

		int by = y + h - 18;
		smallButton(c, x, by, w, 16, "EDIT HUD LAYOUT", true, mx, my, model::openEditor);
		boolean armed = now - resetArmedAt < 3000;
		smallButton(c, x + 2, by - 26, w - 4, 13, armed ? "CLICK TO CONFIRM" : "RESET LAYOUT", false, mx, my, () -> {
			if (now - resetArmedAt < 3000) {
				model.resetLayout();
				resetArmedAt = 0;
			} else {
				resetArmedAt = now;
			}
		});
		int half = (w - 4 - 4) / 2;
		smallButton(c, x + 2, by - 43, half, 13, "ALL ON", false, mx, my, () -> model.setAll(true));
		smallButton(c, x + 2 + half + 4, by - 43, half, 13, "ALL OFF", false, mx, my, () -> model.setAll(false));
	}

	private void infoRow(Canvas c, int x, int y, int w, String label, String value, int valueColor) {
		round(c, x, y, w, 15, R_SMALL, ALL, ROW);
		c.text(label, x + 7, y + 4, MUTED, Style.REGULAR);
		c.text(value, x + w - 7 - c.width(value, Style.BOLD), y + 4, valueColor, Style.BOLD);
	}

	private void smallButton(Canvas c, int x, int y, int w, int h, String label, boolean primary, int mx, int my, Runnable action) {
		boolean hover = inside(mx, my, x, y, w, h);
		int acc = accent();
		if (primary) {
			round(c, x, y, w, h, R_SMALL, ALL, hover ? lighten(acc, 25) : acc);
			outline(c, x, y, w, h, R_SMALL, lighten(acc, 50));
		} else {
			round(c, x, y, w, h, R_SMALL, ALL, hover ? 0x30FFFFFF : 0x10FFFFFF);
			outline(c, x, y, w, h, R_SMALL, hover ? 0xA0FFFFFF : OUTLINE);
		}
		spaced(c, label, x + (w - spacedWidth(c, label)) / 2, y + (h - 6) / 2, primary || hover ? TEXT : MUTED);
		addHit(x, y, w, h, action);
	}

	private void chips(Canvas c, int x, int y, int w, int mx, int my) {
		int cx = x;
		boolean searching = !search.isBlank();
		for (int i = 0; i < CATEGORIES.length; i++) {
			String label = CATEGORIES[i].toUpperCase(Locale.ROOT);
			int cw = spacedWidth(c, label) + 16;
			boolean active = i == category && !searching;
			boolean hover = inside(mx, my, cx, y, cw, 16);
			int fill = active ? accent() : hover ? CHIP_HOVER : CHIP;
			round(c, cx, y, cw, 16, R_SMALL, ALL, fill);
			if (active) {
				outline(c, cx, y, cw, 16, R_SMALL, lighten(accent(), 50));
			}
			spaced(c, label, cx + 8, y + 5, active ? 0xFFFFFFFF : 0xFFC9D2E3);
			int chosen = i;
			hits.add(new Hit(cx, y, cw, 16, () -> {
				category = chosen;
				search = "";
				scroll = 0;
			}));
			cx += cw + 4;
		}

		// Search fills the rest of the row.
		int sx = cx + 4;
		int sw = x + w - sx;
		if (sw < 60) {
			return;
		}
		round(c, sx, y, sw, 16, R_SMALL, ALL, FIELD);
		outline(c, sx, y, sw, 16, R_SMALL, searchFocused ? accent() : OUTLINE);
		magnifier(c, sx + 8, y + 7, searchFocused ? TEXT : FAINT);
		boolean caret = searchFocused && (now / 500) % 2 == 0;
		if (search.isEmpty() && !searchFocused) {
			c.text("search...", sx + 17, y + 4, FAINT, Style.REGULAR);
		} else {
			c.text(fitStart(c, search, sw - 32) + (caret ? "|" : ""), sx + 17, y + 4, TEXT, Style.REGULAR);
		}
		if (!search.isEmpty()) {
			int bx = sx + sw - 12;
			cross(c, bx + 3, y + 8, inside(mx, my, bx - 2, y, 14, 16) ? TEXT : FAINT);
			hits.add(new Hit(sx, y, sw - 14, 16, () -> searchFocused = true));
			hits.add(new Hit(bx - 2, y, 14, 16, () -> {
				search = "";
				scroll = 0;
			}));
		} else {
			hits.add(new Hit(sx, y, sw, 16, () -> searchFocused = true));
		}
	}

	private void grid(Canvas c, List<Mod> list, int mx, int my) {
		if (list.isEmpty()) {
			c.text(search.isBlank() ? "Nothing in this category." : "No mods match \"" + search + "\".",
					contentX + 2, contentY + 4, MUTED, Style.REGULAR);
			maxScroll = 0;
			return;
		}
		int gap = 6;
		int usable = contentW - 6;
		int cols = usable >= 300 ? 3 : 2;
		int tileW = (usable - gap * (cols - 1)) / cols;
		int tileH = 24;
		int rows = (list.size() + cols - 1) / cols;
		int total = rows * (tileH + gap) - gap;
		clampScroll(total);

		c.scissor(contentX, contentY, contentX + contentW, contentY + contentH);
		clipHits = true;
		boolean mouseIn = inside(mx, my, contentX, contentY, contentW, contentH);
		for (int i = 0; i < list.size(); i++) {
			Mod m = list.get(i);
			int x = contentX + (i % cols) * (tileW + gap);
			int y = contentY + (i / cols) * (tileH + gap) - (int) scroll;
			if (y + tileH < contentY || y > contentY + contentH) {
				continue;
			}
			int gearX = x + tileW - 22;
			boolean hoverTile = mouseIn && inside(mx, my, x, y, tileW - 22, tileH);
			boolean hoverGear = mouseIn && inside(mx, my, gearX, y, 22, tileH);
			int border = m.enabled() ? ON : OFF;
			round(c, x, y, tileW, tileH, R_SMALL, ALL, hoverTile || hoverGear ? TILE_HOVER : TILE);
			outline(c, x, y, tileW, tileH, R_SMALL, hoverTile ? 0xF0FFFFFF : border);
			if (hoverTile) {
				outline(c, x + 1, y + 1, tileW - 2, tileH - 2, R_SMALL, withAlpha(border, 0x90));
			}
			c.icon(m.id(), x + 5, y + 4);
			c.text(fit(c, m.name(), tileW - 28 - 26), x + 26, y + 8, m.enabled() ? TEXT : 0xFFC3C8D0, Style.REGULAR);
			c.fill(gearX, y + 6, gearX + 1, y + tileH - 6, DIVIDER);
			gear(c, gearX + 11, y + tileH / 2, hoverGear ? 0xFFFFFFFF : 0xFFB5BCC7);

			addHit(x, y, tileW - 22, tileH, () -> model.toggle(m));
			addHit(gearX, y, 22, tileH, () -> {
				open = m.id();
				searchFocused = false;
			});
		}
		clipHits = false;
		c.noScissor();
		scrollbar(c, total);
	}

	private void modPage(Canvas c, Mod m, int x, int y, int w, int mx, int my) {
		// Back + title row
		int bw = spacedWidth(c, "BACK") + 26;
		boolean backHover = inside(mx, my, x, y, bw, 16);
		round(c, x, y, bw, 16, R_SMALL, ALL, backHover ? CHIP_HOVER : CHIP);
		chevronLeft(c, x + 9, y + 8, TEXT);
		spaced(c, "BACK", x + 16, y + 5, TEXT);
		hits.add(new Hit(x, y, bw, 16, () -> open = null));
		c.icon(m.id(), x + bw + 8, y);
		c.text(m.name(), x + bw + 29, y + 1, TEXT, Style.BOLD);
		c.text(fit(c, m.description(), w - bw - 40), x + bw + 29, y + 10, MUTED, Style.REGULAR);

		int cy = contentY;
		int previewH = 78;
		round(c, x, cy, w, previewH, R_SMALL, ALL, 0x7A0B0E13);
		outline(c, x, cy, w, previewH, R_SMALL, OUTLINE);
		spaced(c, "PREVIEW", x + 7, cy + 6, FAINT);
		c.scissor(x + 1, cy + 1, x + w - 1, cy + previewH - 1);
		c.preview(m.id(), x, cy + 8, w, previewH - 8);
		c.noScissor();
		cy += previewH + 8;

		int rowH = 26;
		int border = m.enabled() ? ON : OFF;
		round(c, x, cy, w, rowH, R_SMALL, ALL, TILE);
		outline(c, x, cy, w, rowH, R_SMALL, border);
		c.text("Show on HUD", x + 9, cy + 6, TEXT, Style.BOLD);
		c.text(m.enabled() ? "On" : "Off", x + 9, cy + 15, m.enabled() ? ON : OFF, Style.REGULAR);
		toggle(c, x + w - 28, cy + 8, m.enabled());
		hits.add(new Hit(x, cy, w, rowH, () -> model.toggle(m)));
		cy += rowH + 5;

		round(c, x, cy, w, rowH, R_SMALL, ALL, TILE);
		outline(c, x, cy, w, rowH, R_SMALL, OUTLINE);
		c.text("Position", x + 9, cy + 6, TEXT, Style.BOLD);
		c.text("x " + m.x() + ", y " + m.y(), x + 9, cy + 15, MUTED, Style.REGULAR);
		int b = 54;
		smallButton(c, x + w - 8 - b, cy + 7, b, 13, "RESET", false, mx, my, () -> model.resetPosition(m));
		smallButton(c, x + w - 13 - b * 2, cy + 7, b, 13, "MOVE", false, mx, my, model::openEditor);
		maxScroll = 0;
	}

	private void settings(Canvas c, int mx, int my) {
		int x = contentX;
		int w = contentW - 6;
		int rowH = 26;
		int total = 12 + rowH * 4 + 8 + 12 + rowH * 4 + 2;
		clampScroll(total);

		c.scissor(contentX, contentY, contentX + contentW, contentY + contentH);
		clipHits = true;
		int y = contentY - (int) scroll;

		spaced(c, "GAMEPLAY", x + 2, y + 2, FAINT);
		y += 12;
		y = switchRow(c, x, y, w, "Toggle sprint", "Press V to keep sprinting", "toggleSprint");
		y = switchRow(c, x, y, w, "Toggle sneak", "Bind a key for it in Controls", "toggleSneak");
		y = switchRow(c, x, y, w, "Smooth zoom", "Cinematic camera while zooming", "smoothZoom");
		settingRow(c, x, y, w, "Zoom FOV", "How far zoom goes in (C)", OUTLINE);
		int fov = model.value("zoomFov");
		stepper(c, x + w - 9 - 70, y + 6, 70, fov + "°", mx, my,
				() -> model.set("zoomFov", Math.max(30, fov - 5)),
				() -> model.set("zoomFov", Math.min(70, fov + 5)));
		y += rowH + 8;

		spaced(c, "LOOK", x + 2, y + 2, FAINT);
		y += 12;
		settingRow(c, x, y, w, "Accent color", "Menu highlights", OUTLINE);
		swatches(c, x + w - 9, y + 7, ACCENTS, "accentColor", mx, my);
		y += rowH;
		settingRow(c, x, y, w, "HUD text color", "", OUTLINE);
		swatches(c, x + w - 9, y + 7, TEXT_COLORS, "textColor", mx, my);
		y += rowH;
		settingRow(c, x, y, w, "HUD background", "", OUTLINE);
		segmented(c, x + w - 9, y + 5, mx, my);
		y += rowH;
		switchRow(c, x, y, w, "Text shadow", "Shadow under HUD text", "textShadow");

		clipHits = false;
		c.noScissor();
		scrollbar(c, total);
	}

	// =====================================================================
	// Widgets

	private void settingRow(Canvas c, int x, int y, int w, String label, String hint, int border) {
		round(c, x, y + 1, w, 23, R_SMALL, ALL, TILE);
		outline(c, x, y + 1, w, 23, R_SMALL, border);
		if (hint.isEmpty()) {
			c.text(label, x + 9, y + 9, TEXT, Style.REGULAR);
		} else {
			c.text(label, x + 9, y + 5, TEXT, Style.REGULAR);
			c.text(hint, x + 9, y + 14, FAINT, Style.REGULAR);
		}
	}

	private int switchRow(Canvas c, int x, int y, int w, String label, String hint, String key) {
		boolean on = model.flag(key);
		settingRow(c, x, y, w, label, hint, on ? ON : OFF);
		toggle(c, x + w - 28, y + 8, on);
		addHit(x, y + 1, w, 23, () -> model.flip(key));
		return y + 26;
	}

	/** A small switch, 18x10. */
	private void toggle(Canvas c, int x, int y, boolean on) {
		round(c, x, y, 18, 10, R_PILL, ALL, on ? ON : 0xFF4A515E);
		round(c, on ? x + 10 : x + 2, y + 2, 6, 6, R_SMALL, ALL, 0xFFFFFFFF);
	}

	private void stepper(Canvas c, int x, int y, int w, String value, int mx, int my, Runnable down, Runnable up) {
		round(c, x, y, w, 14, R_SMALL, ALL, FIELD);
		outline(c, x, y, w, 14, R_SMALL, OUTLINE);
		chevronLeft(c, x + 7, y + 7, inside(mx, my, x, y, 14, 14) ? TEXT : MUTED);
		chevronRight(c, x + w - 8, y + 7, inside(mx, my, x + w - 14, y, 14, 14) ? TEXT : MUTED);
		c.text(value, x + (w - c.width(value, Style.REGULAR)) / 2, y + 3, TEXT, Style.REGULAR);
		addHit(x, y, 14, 14, down);
		addHit(x + w - 14, y, 14, 14, up);
	}

	private void swatches(Canvas c, int right, int y, int[] colors, String key, int mx, int my) {
		int current = nearestColor(colors, model.value(key));
		int size = 11;
		int gap = 5;
		int x = right - colors.length * (size + gap) + gap;
		for (int col : colors) {
			boolean hover = inside(mx, my, x - 2, y - 2, size + 4, size + 4);
			if (col == current || hover) {
				outline(c, x - 2, y - 2, size + 4, size + 4, R_SMALL, col == current ? TEXT : 0xFF7A8290);
			}
			round(c, x, y, size, size, R_SMALL, ALL, col);
			int chosen = col;
			addHit(x - 2, y - 2, size + 4, size + 4, () -> model.set(key, chosen));
			x += size + gap;
		}
	}

	private void segmented(Canvas c, int right, int y, int mx, int my) {
		int current = nearest(BG_ALPHAS, model.value("bgAlpha"));
		int[] widths = new int[BG_NAMES.length];
		int total = 2;
		for (int i = 0; i < BG_NAMES.length; i++) {
			widths[i] = c.width(BG_NAMES[i], Style.REGULAR) + 10;
			total += widths[i];
		}
		int x = right - total;
		round(c, x, y, total, 15, R_SMALL, ALL, FIELD);
		outline(c, x, y, total, 15, R_SMALL, OUTLINE);
		int bx = x + 1;
		for (int i = 0; i < BG_NAMES.length; i++) {
			boolean on = BG_ALPHAS[i] == current;
			boolean hover = inside(mx, my, bx, y, widths[i], 15);
			if (on) {
				round(c, bx, y + 1, widths[i], 13, R_SMALL, ALL, accent());
			} else if (hover) {
				round(c, bx, y + 1, widths[i], 13, R_SMALL, ALL, 0x26FFFFFF);
			}
			c.text(BG_NAMES[i], bx + 5, y + 4, on ? 0xFFFFFFFF : MUTED, Style.REGULAR);
			int alpha = BG_ALPHAS[i];
			addHit(bx, y, widths[i], 15, () -> model.set("bgAlpha", alpha));
			bx += widths[i];
		}
	}

	private void scrollbar(Canvas c, int total) {
		if (maxScroll <= 0) {
			return;
		}
		int x = contentX + contentW - 3;
		c.fill(x + 1, contentY, x + 2, contentY + contentH, DIVIDER);
		int thumbH = Math.max(16, contentH * contentH / total);
		int thumbY = contentY + (int) ((contentH - thumbH) * (scroll / maxScroll));
		round(c, x, thumbY, 3, thumbH, R_SMALL, ALL, 0xC0C3C9D3);
	}

	// ---- letter-spaced small capitals ----

	private static final int SPACING = 1;

	private static void spaced(Canvas c, String s, int x, int y, int color) {
		int cx = x;
		for (int i = 0; i < s.length(); i++) {
			String ch = String.valueOf(s.charAt(i));
			c.text(ch, cx, y, color, Style.SMALL);
			cx += c.width(ch, Style.SMALL) + SPACING;
		}
	}

	private static int spacedWidth(Canvas c, String s) {
		int w = 0;
		for (int i = 0; i < s.length(); i++) {
			w += c.width(String.valueOf(s.charAt(i)), Style.SMALL) + SPACING;
		}
		return Math.max(0, w - SPACING);
	}

	// ---- glyphs drawn from rectangles ----

	private static void cross(Canvas c, int cx, int cy, int color) {
		for (int i = -3; i <= 3; i++) {
			c.fill(cx + i, cy + i, cx + i + 1, cy + i + 1, color);
			c.fill(cx + i, cy - i, cx + i + 1, cy - i + 1, color);
		}
	}

	private static void chevronLeft(Canvas c, int cx, int cy, int color) {
		for (int i = 0; i <= 3; i++) {
			c.fill(cx - 2 + i, cy - i, cx - 1 + i, cy - i + 1, color);
			c.fill(cx - 2 + i, cy + i, cx - 1 + i, cy + i + 1, color);
		}
	}

	private static void chevronRight(Canvas c, int cx, int cy, int color) {
		for (int i = 0; i <= 3; i++) {
			c.fill(cx + 1 - i, cy - i, cx + 2 - i, cy - i + 1, color);
			c.fill(cx + 1 - i, cy + i, cx + 2 - i, cy + i + 1, color);
		}
	}

	/** A small gear: a ring with eight teeth. */
	private static void gear(Canvas c, int cx, int cy, int color) {
		c.fill(cx - 3, cy - 3, cx + 3, cy + 3, color);
		c.fill(cx - 1, cy - 1, cx + 1, cy + 1, 0xFF1A1F27);
		c.fill(cx - 1, cy - 5, cx + 1, cy - 3, color);
		c.fill(cx - 1, cy + 3, cx + 1, cy + 5, color);
		c.fill(cx - 5, cy - 1, cx - 3, cy + 1, color);
		c.fill(cx + 3, cy - 1, cx + 5, cy + 1, color);
		c.fill(cx - 4, cy - 4, cx - 2, cy - 2, color);
		c.fill(cx + 2, cy - 4, cx + 4, cy - 2, color);
		c.fill(cx - 4, cy + 2, cx - 2, cy + 4, color);
		c.fill(cx + 2, cy + 2, cx + 4, cy + 4, color);
	}

	private static void magnifier(Canvas c, int cx, int cy, int color) {
		c.fill(cx - 2, cy - 4, cx + 2, cy - 3, color);
		c.fill(cx - 2, cy + 1, cx + 2, cy + 2, color);
		c.fill(cx - 4, cy - 2, cx - 3, cy, color);
		c.fill(cx + 2, cy - 2, cx + 3, cy, color);
		c.fill(cx - 3, cy - 3, cx - 2, cy - 2, color);
		c.fill(cx + 2, cy - 3, cx + 3, cy - 2, color);
		c.fill(cx - 3, cy, cx - 2, cy + 1, color);
		c.fill(cx + 2, cy, cx + 3, cy + 1, color);
		c.fill(cx + 3, cy + 2, cx + 4, cy + 3, color);
		c.fill(cx + 4, cy + 3, cx + 5, cy + 4, color);
	}

	// =====================================================================
	// Input

	public boolean click(double mx, double my) {
		for (int i = hits.size() - 1; i >= 0; i--) {
			Hit h = hits.get(i);
			if (h.contains(mx, my)) {
				searchFocused = false;
				if (i == 0) {
					return false; // the dimmed world around the panel
				}
				h.action().run();
				return true;
			}
		}
		return false;
	}

	public boolean scroll(double mx, double my, double dy) {
		if (inside(mx, my, contentX, contentY, contentW, contentH) && maxScroll > 0) {
			scroll = Math.max(0, Math.min(maxScroll, scroll - dy * 18));
			return true;
		}
		return false;
	}

	/** GLFW key codes. Escape returns false when there's nothing to back out of, so the screen closes. */
	public boolean key(int key) {
		if (key == 256) {
			if (searchFocused) {
				searchFocused = false;
				return true;
			}
			if (open != null) {
				open = null;
				return true;
			}
			if (!search.isEmpty()) {
				search = "";
				return true;
			}
			return false;
		}
		if (searchFocused) {
			if (key == 259) {
				if (!search.isEmpty()) {
					search = search.substring(0, search.length() - 1);
					scroll = 0;
				}
				return true;
			}
			if (key == 257 || key == 335) {
				searchFocused = false;
				List<Mod> list = filtered();
				if (list.size() == 1) {
					open = list.get(0).id();
				}
				return true;
			}
		}
		return false;
	}

	/** Typing on the mod list goes into the search box. */
	public boolean typed(String s) {
		if (tab != Tab.MODS || open != null) {
			return false;
		}
		if (!searchFocused && (s.isBlank() || !Character.isLetterOrDigit(s.charAt(0)))) {
			return false;
		}
		if (search.length() < 24) {
			searchFocused = true;
			search += s;
			scroll = 0;
		}
		return true;
	}

	// =====================================================================
	// Helpers

	private List<Mod> filtered() {
		List<Mod> out = new ArrayList<>();
		String q = search.toLowerCase(Locale.ROOT).trim();
		for (Mod m : model.mods()) {
			if (!q.isEmpty()) {
				if (m.name().toLowerCase(Locale.ROOT).contains(q) || m.description().toLowerCase(Locale.ROOT).contains(q)) {
					out.add(m);
				}
			} else if (category == 0 || CATEGORIES[category].equals(m.category())) {
				out.add(m);
			}
		}
		return out;
	}

	private Mod find(String id) {
		for (Mod m : model.mods()) {
			if (m.id().equals(id)) {
				return m;
			}
		}
		return null;
	}

	private int accent() {
		return model.value("accentColor") | 0xFF000000;
	}

	private void clampScroll(int total) {
		maxScroll = Math.max(0, total - contentH);
		scroll = Math.max(0, Math.min(scroll, maxScroll));
	}

	/** Adds a click area; inside scrolled content it's cut to the visible part. */
	private void addHit(int x, int y, int w, int h, Runnable action) {
		if (clipHits) {
			int top = Math.max(y, contentY);
			int bottom = Math.min(y + h, contentY + contentH);
			if (bottom <= top) {
				return;
			}
			hits.add(new Hit(x, top, w, bottom - top, action));
		} else {
			hits.add(new Hit(x, y, w, h, action));
		}
	}

	private static boolean inside(double mx, double my, int x, int y, int w, int h) {
		return mx >= x && my >= y && mx < x + w && my < y + h;
	}

	private static String fit(Canvas c, String s, int maxW) {
		if (c.width(s, Style.REGULAR) <= maxW) {
			return s;
		}
		String out = s;
		while (!out.isEmpty() && c.width(out + "...", Style.REGULAR) > maxW) {
			out = out.substring(0, out.length() - 1);
		}
		return out.trim() + "...";
	}

	private static String fitStart(Canvas c, String s, int maxW) {
		String out = s;
		while (!out.isEmpty() && c.width(out, Style.REGULAR) > maxW) {
			out = out.substring(1);
		}
		return out;
	}

	/** The swatch closest to a color, so an older saved color still shows a selection. */
	public static int nearestColor(int[] colors, int argb) {
		int best = colors[0];
		int bestDist = Integer.MAX_VALUE;
		for (int col : colors) {
			int dr = ((col >> 16) & 0xFF) - ((argb >> 16) & 0xFF);
			int dg = ((col >> 8) & 0xFF) - ((argb >> 8) & 0xFF);
			int db = (col & 0xFF) - (argb & 0xFF);
			int d = dr * dr + dg * dg + db * db;
			if (d < bestDist) {
				bestDist = d;
				best = col;
			}
		}
		return best;
	}

	public static int nearest(int[] values, int v) {
		int best = values[0];
		long bestDist = Long.MAX_VALUE;
		for (int value : values) {
			long d = Math.abs((long) value - v);
			if (d < bestDist) {
				bestDist = d;
				best = value;
			}
		}
		return best;
	}

	private static int withAlpha(int argb, int alpha) {
		return (alpha << 24) | (argb & 0x00FFFFFF);
	}

	private static int lighten(int argb, int amount) {
		int r = Math.min(255, ((argb >> 16) & 0xFF) + amount);
		int g = Math.min(255, ((argb >> 8) & 0xFF) + amount);
		int b = Math.min(255, (argb & 0xFF) + amount);
		return 0xFF000000 | (r << 16) | (g << 8) | b;
	}

	// ---- rounded rectangles (corners stepped pixel by pixel) ----

	private static final int[] R_SMALL = {1};
	private static final int[] R_MED = {2, 1};
	private static final int[] R_PILL = {3, 1, 1};

	private static final int TL = 1;
	private static final int TR = 2;
	private static final int BL = 4;
	private static final int BR = 8;
	private static final int ALL = TL | TR | BL | BR;

	private static void round(Canvas c, int x, int y, int w, int h, int[] r, int corners, int color) {
		int k = Math.min(r.length, h / 2);
		for (int i = 0; i < k; i++) {
			int lt = (corners & TL) != 0 ? r[i] : 0;
			int rt = (corners & TR) != 0 ? r[i] : 0;
			int lb = (corners & BL) != 0 ? r[i] : 0;
			int rb = (corners & BR) != 0 ? r[i] : 0;
			c.fill(x + lt, y + i, x + w - rt, y + i + 1, color);
			c.fill(x + lb, y + h - 1 - i, x + w - rb, y + h - i, color);
		}
		c.fill(x, y + k, x + w, y + h - k, color);
	}

	private static void outline(Canvas c, int x, int y, int w, int h, int[] r, int color) {
		int k = Math.min(r.length, h / 2);
		c.fill(x + r[0], y, x + w - r[0], y + 1, color);
		c.fill(x + r[0], y + h - 1, x + w - r[0], y + h, color);
		for (int i = 1; i <= k; i++) {
			int in = i < k ? r[i] : 0;
			int end = Math.max(r[i - 1], in + 1);
			c.fill(x + in, y + i, x + end, y + i + 1, color);
			c.fill(x + w - end, y + i, x + w - in, y + i + 1, color);
			c.fill(x + in, y + h - 1 - i, x + end, y + h - i, color);
			c.fill(x + w - end, y + h - 1 - i, x + w - in, y + h - i, color);
		}
		c.fill(x, y + k + 1, x + 1, y + h - k - 1, color);
		c.fill(x + w - 1, y + k + 1, x + w, y + h - k - 1, color);
	}
}
