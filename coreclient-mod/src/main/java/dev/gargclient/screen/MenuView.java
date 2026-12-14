package dev.gargclient.screen;

import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

/**
 * The Right Shift menu, drawn through a small {@link Canvas} so it doesn't depend on Minecraft directly.
 *
 * Layout: a see-through slate panel. Header: logo, MODS / SETTINGS tabs, close. Left column: profiles
 * (click to switch, pencil to rename) and profile/layout buttons, with Edit HUD layout at the bottom.
 * Main area: category chips and search above a grid of mod tiles; a tile's border is green when the mod is
 * on and red when it's off. Click a tile to switch it, click its gear for the mod's page.
 */
public final class MenuView {

	public enum Style {
		REGULAR,
		BOLD,
		/** Small letter-spaced capitals for tabs, chips and buttons. */
		SMALL,
		/** The line-icon font. */
		ICON
	}

	/** Drawing primitives, in GUI-scaled pixels. Colors are ARGB. */
	public interface Canvas {
		void fill(int x1, int y1, int x2, int y2, int color);

		void text(String s, int x, int y, int color, Style style);

		int width(String s, Style style);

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

		/** Codepoint of the mod's icon in the icon font. */
		int icon();

		boolean isNew();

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

		List<String> profiles();

		String activeProfile();

		void switchProfile(String name);

		void newProfile();

		/** False when the name is empty or already used. */
		boolean renameProfile(String from, String to);

		void deleteProfile(String name);

		/** Null when the anarchy modules are locked here, otherwise why they're unlocked. */
		String anarchyStatus();
	}

	// ---- icon codepoints (Lucide) ----
	private static final int I_GEAR = 0xE154;
	private static final int I_SEARCH = 0xE151;
	private static final int I_PENCIL = 0xE1F9;
	private static final int I_X = 0xE1B2;
	private static final int I_BACK = 0xE06E;
	private static final int I_CHECK = 0xE06C;

	// ---- palette ----
	private static final int DIM = 0x40000000;
	private static final int PANEL = 0xB8252B36;
	private static final int PANEL_EDGE = 0xA0A7B0BF;
	private static final int HEADER = 0xB0151A22;
	private static final int TILE = 0x8A1A1F28;
	private static final int TILE_HOVER = 0xA0303745;
	private static final int ROW = 0x8016191F;
	private static final int ROW_ACTIVE = 0xB0353D4C;
	private static final int CHIP = 0xC0364462;
	private static final int CHIP_HOVER = 0xE04A5A7C;
	private static final int CHIP_NEW = 0xC02B5D40;
	private static final int CHIP_NEW_ON = 0xFF2F9455;
	private static final int FIELD = 0x8A10131A;
	private static final int OUTLINE = 0x60B4BCC8;
	private static final int DIVIDER = 0x48B4BCC8;
	private static final int TEXT = 0xFFEDF0F4;
	private static final int MUTED = 0xFFA4ABB7;
	private static final int FAINT = 0xFF737B89;
	private static final int ON = 0xFF3FB36A;
	private static final int OFF = 0xFFC9474F;

	public static final int[] ACCENTS = {0xFF4C8BF5, 0xFF55D6E8, 0xFF4ADE80, 0xFFF28C38, 0xFFFF5C5C, 0xFFFF6FB5, 0xFFA678FF};
	public static final int[] TEXT_COLORS = {0xFFFFFFFF, 0xFFD0D3DA, 0xFF55FFFF, 0xFFFFFF55, 0xFF55FF55, 0xFFFF88CC};
	public static final int[] BG_ALPHAS = {0x00, 0x40, 0x6F, 0xA0, 0xD0};
	private static final String[] BG_NAMES = {"Off", "Light", "Normal", "Dark", "Solid"};

	private static final String[] CHIPS = {"ALL", "NEW", "COMBAT", "PLAYER", "WORLD", "INFO"};
	private static final String[] CHIP_CATEGORY = {null, null, "Combat", "Player", "World", "Info"};
	private static final int NEW_CHIP = 1;

	private static final int HEADER_H = 30;
	private static final int LEFT_W = 112;
	private static final int TILE_H = 24;

	private enum Tab { MODS, SETTINGS, CROSSHAIR, ANARCHY }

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
	private static int chip;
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
	private long deleteArmedAt = -10_000L;
	private long now;
	private boolean clipHits;
	/** Profile being renamed, and the text typed so far. */
	private String renaming;
	private String renameText = "";
	private boolean renameError;

	public MenuView(Model model) {
		this.model = model;
	}

	// =====================================================================
	// Drawing

	public void render(Canvas c, int mx, int my, long now) {
		this.now = now;
		hits.clear();
		c.fill(0, 0, width, height, DIM);

		int pw = Math.min(560, width - 20);
		int ph = Math.min(318, height - 20);
		int px = (width - pw) / 2;
		int py = (height - ph) / 2;
		hits.add(new Hit(0, 0, width, height, this::blur));

		round(c, px, py, pw, ph, R_MED, ALL, PANEL);
		outline(c, px, py, pw, ph, R_MED, PANEL_EDGE);
		round(c, px + 1, py + 1, pw - 2, HEADER_H - 1, R_SMALL, TL | TR, HEADER);
		c.fill(px + 1, py + HEADER_H, px + pw - 1, py + HEADER_H + 1, DIVIDER);
		hits.add(new Hit(px, py, pw, ph, this::blur));

		header(c, px, py, pw, mx, my);

		int bodyY = py + HEADER_H + 8;
		int bodyH = ph - HEADER_H - 15;
		leftColumn(c, px + 8, bodyY, LEFT_W, bodyH, mx, my);

		int x = px + 8 + LEFT_W + 10;
		int w = px + pw - 8 - x;
		if (tab == Tab.SETTINGS) {
			setContent(x, bodyY, w, bodyH);
			settings(c, mx, my);
			return;
		}
		if (tab == Tab.CROSSHAIR) {
			setContent(x, bodyY, w, bodyH);
			crosshairPage(c, mx, my);
			return;
		}
		if (tab == Tab.ANARCHY) {
			setContent(x, bodyY, w, bodyH);
			anarchyPage(c, mx, my);
			return;
		}
		Mod opened = open == null ? null : find(open);
		if (opened != null) {
			setContent(x, bodyY + 26, w, bodyH - 26);
			modPage(c, opened, x, bodyY, w, mx, my);
		} else {
			open = null;
			chips(c, x, bodyY, w, mx, my);
			setContent(x, bodyY + 24, w, bodyH - 24);
			grid(c, filtered(), mx, my);
		}
	}

	private void setContent(int x, int y, int w, int h) {
		contentX = x;
		contentY = y;
		contentW = w;
		contentH = h;
	}

	private void blur() {
		searchFocused = false;
		commitRename();
	}

	private void header(Canvas c, int px, int py, int pw, int mx, int my) {
		int acc = accent();
		int lx = px + 12;
		int ly = py + 8;
		outline(c, lx, ly, 14, 14, R_MED, acc);
		outline(c, lx + 1, ly + 1, 12, 12, R_MED, withAlpha(acc, 0x70));
		round(c, lx + 4, ly + 4, 6, 6, R_SMALL, ALL, acc);
		c.text("CORE", lx + 21, ly + 3, TEXT, Style.BOLD);
		c.text("CLIENT", lx + 21 + c.width("CORE", Style.BOLD) + 3, ly + 3, 0xFFC7CDD6, Style.REGULAR);

		int tx = px + 140;
		tx = tabButton(c, tx, py + 7, "MODS", tab == Tab.MODS, mx, my, () -> {
			tab = Tab.MODS;
			scroll = 0;
		}) + 6;
		tx = tabButton(c, tx, py + 7, "SETTINGS", tab == Tab.SETTINGS, mx, my, () -> {
			tab = Tab.SETTINGS;
			searchFocused = false;
			scroll = 0;
		}) + 6;
		tx = tabButton(c, tx, py + 7, "CROSSHAIR", tab == Tab.CROSSHAIR, mx, my, () -> {
			tab = Tab.CROSSHAIR;
			searchFocused = false;
			scroll = 0;
		}) + 6;
		tabButton(c, tx, py + 7, "ANARCHY", tab == Tab.ANARCHY, mx, my, () -> {
			tab = Tab.ANARCHY;
			searchFocused = false;
			scroll = 0;
		});

		int cx = px + pw - 24;
		boolean hover = inside(mx, my, cx, py + 7, 16, 16);
		round(c, cx, py + 7, 16, 16, R_SMALL, ALL, hover ? 0x70FFFFFF : 0x30FFFFFF);
		outline(c, cx, py + 7, 16, 16, R_SMALL, hover ? 0xD0FFFFFF : 0x80FFFFFF);
		glyph(c, I_X, cx + 3, py + 10, TEXT);
		hits.add(new Hit(cx, py + 7, 16, 16, model::close));
	}

	private int tabButton(Canvas c, int x, int y, String label, boolean active, int mx, int my, Runnable action) {
		int w = spacedWidth(c, label, 2) + 22;
		int h = 16;
		boolean hover = inside(mx, my, x, y, w, h);
		round(c, x, y, w, h, R_SMALL, ALL, active ? 0x50FFFFFF : hover ? 0x2CFFFFFF : 0x18FFFFFF);
		outline(c, x, y, w, h, R_SMALL, active ? 0xB0FFFFFF : OUTLINE);
		spaced(c, label, x + 11, y + 5, active ? TEXT : MUTED, 2);
		hits.add(new Hit(x, y, w, h, action));
		return x + w;
	}

	// ---- left column: profiles ----

	private void leftColumn(Canvas c, int x, int y, int w, int h, int mx, int my) {
		List<String> profiles = model.profiles();
		String active = model.activeProfile();

		int rowH = 16;
		int buttonsTop = y + h - 18 - 4 - 15 * 4;
		int maxRows = Math.max(1, (buttonsTop - 6 - y) / (rowH + 1));
		int ry = y;
		for (int i = 0; i < profiles.size() && i < maxRows; i++) {
			String name = profiles.get(i);
			profileRow(c, x, ry, w, rowH, name, name.equals(active), mx, my);
			ry += rowH + 1;
		}

		// Buttons, bottom up: Edit HUD layout, then layout and profile actions.
		int by = y + h - 18;
		smallButton(c, x, by, w, 18, "EDIT HUD LAYOUT", true, mx, my, model::openEditor);
		int b = by - 6 - 13;
		boolean resetArmed = now - resetArmedAt < 3000;
		smallButton(c, x + 3, b, w - 6, 13, resetArmed ? "CLICK TO CONFIRM" : "RESET LAYOUT", false, mx, my, () -> {
			if (now - resetArmedAt < 3000) {
				model.resetLayout();
				resetArmedAt = -10_000L;
			} else {
				resetArmedAt = now;
			}
		});
		b -= 15;
		boolean deleteArmed = now - deleteArmedAt < 3000;
		if (profiles.size() > 1) {
			smallButton(c, x + 3, b, w - 6, 13, deleteArmed ? "CLICK TO DELETE" : "DELETE PROFILE", false, mx, my, () -> {
				if (now - deleteArmedAt < 3000) {
					model.deleteProfile(model.activeProfile());
					deleteArmedAt = -10_000L;
				} else {
					deleteArmedAt = now;
				}
			});
		}
		b -= 15;
		smallButton(c, x + 3, b, w - 6, 13, "NEW PROFILE", false, mx, my, () -> {
			model.newProfile();
			renaming = model.activeProfile();
			renameText = renaming;
			renameError = false;
		});
		b -= 15;
		int half = (w - 6 - 4) / 2;
		smallButton(c, x + 3, b, half, 13, "ALL ON", false, mx, my, () -> model.setAll(true));
		smallButton(c, x + 3 + half + 4, b, half, 13, "ALL OFF", false, mx, my, () -> model.setAll(false));
	}

	private void profileRow(Canvas c, int x, int y, int w, int h, String name, boolean active, int mx, int my) {
		boolean editing = name.equals(renaming);
		boolean hover = inside(mx, my, x, y, w, h);
		round(c, x, y, w, h, R_SMALL, ALL, active ? ROW_ACTIVE : hover ? 0x90252A33 : ROW);
		if (active) {
			c.fill(x, y + 3, x + 2, y + h - 3, accent());
		}
		if (editing) {
			outline(c, x, y, w, h, R_SMALL, renameError ? OFF : accent());
			boolean caret = (now / 500) % 2 == 0;
			c.text(fitStart(c, renameText, w - 28) + (caret ? "|" : ""), x + 7, y + 4, TEXT, Style.REGULAR);
			glyph(c, I_CHECK, x + w - 14, y + 3, ON);
			hits.add(new Hit(x, y, w - 16, h, () -> { }));
			hits.add(new Hit(x + w - 16, y, 16, h, this::commitRename));
			return;
		}
		c.text(fit(c, name, w - 30), x + 8, y + 4, active ? TEXT : MUTED, Style.REGULAR);
		boolean penHover = inside(mx, my, x + w - 16, y, 16, h);
		glyph(c, I_PENCIL, x + w - 14, y + 3, penHover ? TEXT : hover || active ? MUTED : FAINT);
		hits.add(new Hit(x, y, w - 16, h, () -> {
			commitRename();
			model.switchProfile(name);
		}));
		hits.add(new Hit(x + w - 16, y, 16, h, () -> {
			commitRename();
			renaming = name;
			renameText = name;
			renameError = false;
		}));
	}

	private void commitRename() {
		if (renaming == null) {
			return;
		}
		if (model.renameProfile(renaming, renameText)) {
			renaming = null;
		} else if (renameText.isBlank()) {
			renaming = null; // empty: keep the old name
		} else {
			renameError = true; // name already used; keep editing
		}
	}

	private void smallButton(Canvas c, int x, int y, int w, int h, String label, boolean primary, int mx, int my, Runnable action) {
		boolean hover = inside(mx, my, x, y, w, h);
		int acc = accent();
		if (primary) {
			round(c, x, y, w, h, R_SMALL, ALL, hover ? lighten(acc, 22) : acc);
			outline(c, x, y, w, h, R_SMALL, lighten(acc, 60));
		} else {
			round(c, x, y, w, h, R_SMALL, ALL, hover ? 0x34FFFFFF : 0x12FFFFFF);
			outline(c, x, y, w, h, R_SMALL, hover ? 0xA0FFFFFF : OUTLINE);
		}
		spaced(c, label, x + (w - spacedWidth(c, label, 1)) / 2, y + (h - 6) / 2, primary ? textOn(hover ? lighten(acc, 22) : acc) : hover ? TEXT : 0xFFB9C0CB, 1);
		addHit(x, y, w, h, action);
	}

	// ---- mods ----

	private void chips(Canvas c, int x, int y, int w, int mx, int my) {
		int cx = x;
		boolean searching = !search.isBlank();
		for (int i = 0; i < CHIPS.length; i++) {
			String label = CHIPS[i];
			int cw = spacedWidth(c, label, 2) + 14;
			boolean active = i == chip && !searching;
			boolean hover = inside(mx, my, cx, y, cw, 16);
			int fill;
			if (i == NEW_CHIP) {
				fill = active ? CHIP_NEW_ON : hover ? 0xE0357550 : CHIP_NEW;
			} else {
				fill = active ? accent() : hover ? CHIP_HOVER : CHIP;
			}
			round(c, cx, y, cw, 16, R_SMALL, ALL, fill);
			if (active) {
				outline(c, cx, y, cw, 16, R_SMALL, lighten(fill, 60));
			}
			int textColor = i == NEW_CHIP && !active ? 0xFF8FE3AE : active ? textOn(fill) : 0xFFC7D3EA;
			spaced(c, label, cx + 7, y + 5, textColor, 2);
			int chosen = i;
			hits.add(new Hit(cx, y, cw, 16, () -> {
				chip = chosen;
				search = "";
				scroll = 0;
			}));
			cx += cw + 4;
		}

		int sx = cx + 4;
		int sw = x + w - sx;
		if (sw < 50) {
			return;
		}
		round(c, sx, y, sw, 16, R_SMALL, ALL, FIELD);
		outline(c, sx, y, sw, 16, R_SMALL, searchFocused ? accent() : OUTLINE);
		glyph(c, I_SEARCH, sx + 4, y + 3, searchFocused ? TEXT : FAINT);
		boolean caret = searchFocused && (now / 500) % 2 == 0;
		if (search.isEmpty() && !searchFocused) {
			c.text("search...", sx + 17, y + 4, FAINT, Style.REGULAR);
		} else {
			c.text(fitStart(c, search, sw - 32) + (caret ? "|" : ""), sx + 17, y + 4, TEXT, Style.REGULAR);
		}
		if (!search.isEmpty()) {
			int bx = sx + sw - 14;
			glyph(c, I_X, bx, y + 3, inside(mx, my, bx, y, 14, 16) ? TEXT : FAINT);
			hits.add(new Hit(sx, y, sw - 14, 16, () -> searchFocused = true));
			hits.add(new Hit(bx, y, 14, 16, () -> {
				search = "";
				scroll = 0;
			}));
		} else {
			hits.add(new Hit(sx, y, sw, 16, () -> searchFocused = true));
		}
	}

	private void grid(Canvas c, List<Mod> list, int mx, int my) {
		if (list.isEmpty()) {
			c.text(search.isBlank() ? "Nothing here yet." : "No mods match \"" + search + "\".",
					contentX + 2, contentY + 4, MUTED, Style.REGULAR);
			maxScroll = 0;
			return;
		}
		int gap = 6;
		int usable = contentW - 7;
		int cols = usable >= 300 ? 3 : 2;
		int tileW = (usable - gap * (cols - 1)) / cols;
		int rows = (list.size() + cols - 1) / cols;
		int total = rows * (TILE_H + gap) - gap;
		clampScroll(total);

		c.scissor(contentX, contentY, contentX + contentW, contentY + contentH);
		clipHits = true;
		boolean mouseIn = inside(mx, my, contentX, contentY, contentW, contentH);
		for (int i = 0; i < list.size(); i++) {
			Mod m = list.get(i);
			int x = contentX + (i % cols) * (tileW + gap);
			int y = contentY + (i / cols) * (TILE_H + gap) - (int) scroll;
			if (y + TILE_H < contentY || y > contentY + contentH) {
				continue;
			}
			int gearX = x + tileW - 22;
			boolean hoverTile = mouseIn && inside(mx, my, x, y, tileW - 22, TILE_H);
			boolean hoverGear = mouseIn && inside(mx, my, gearX, y, 22, TILE_H);
			int border = m.enabled() ? ON : OFF;
			round(c, x, y, tileW, TILE_H, R_SMALL, ALL, hoverTile || hoverGear ? TILE_HOVER : TILE);
			outline(c, x, y, tileW, TILE_H, R_SMALL, hoverTile ? 0xE8FFFFFF : border);

			glyph(c, m.icon(), x + 6, y + 7, m.enabled() ? 0xFFE2E7EE : 0xFFB3BAC5);
			String name = fit(c, m.name(), tileW - 24 - 30);
			c.text(name, x + 22, y + 8, m.enabled() ? TEXT : 0xFFC9CED6, Style.REGULAR);
			if (m.isNew()) {
				int nx = x + 22 + c.width(name, Style.REGULAR) + 4;
				if (nx + 4 < gearX - 4) {
					round(c, nx, y + 10, 4, 4, R_SMALL, ALL, ON);
				}
			}
			c.fill(gearX, y + 6, gearX + 1, y + TILE_H - 6, DIVIDER);
			glyph(c, I_GEAR, gearX + 6, y + 7, hoverGear ? 0xFFFFFFFF : 0xFFC3CAD4);

			addHit(x, y, tileW - 22, TILE_H, () -> model.toggle(m));
			addHit(gearX, y, 22, TILE_H, () -> {
				open = m.id();
				searchFocused = false;
			});
		}
		clipHits = false;
		c.noScissor();
		scrollbar(c, total);
	}

	private void modPage(Canvas c, Mod m, int x, int y, int w, int mx, int my) {
		int bw = spacedWidth(c, "BACK", 2) + 26;
		boolean backHover = inside(mx, my, x, y, bw, 16);
		round(c, x, y, bw, 16, R_SMALL, ALL, backHover ? CHIP_HOVER : CHIP);
		glyph(c, I_BACK, x + 4, y + 3, TEXT);
		spaced(c, "BACK", x + 16, y + 5, TEXT, 2);
		hits.add(new Hit(x, y, bw, 16, () -> open = null));
		glyph(c, m.icon(), x + bw + 9, y + 3, TEXT);
		c.text(m.name(), x + bw + 26, y + 1, TEXT, Style.BOLD);
		c.text(fit(c, m.description(), w - bw - 40), x + bw + 26, y + 10, MUTED, Style.REGULAR);

		int cy = contentY;
		int previewH = 78;
		round(c, x, cy, w, previewH, R_SMALL, ALL, 0x900C0F14);
		outline(c, x, cy, w, previewH, R_SMALL, OUTLINE);
		spaced(c, "PREVIEW", x + 7, cy + 6, FAINT, 2);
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
		c.text(fit(c, "x " + m.x() + ", y " + m.y() + "  ·  saved in " + model.activeProfile(), w - 140),
				x + 9, cy + 15, MUTED, Style.REGULAR);
		int b = 54;
		smallButton(c, x + w - 8 - b, cy + 7, b, 13, "RESET", false, mx, my, () -> model.resetPosition(m));
		smallButton(c, x + w - 13 - b * 2, cy + 7, b, 13, "MOVE", false, mx, my, model::openEditor);
		maxScroll = 0;
	}

	// ---- settings ----

	private int settingsHeight = 400;

	private void settings(Canvas c, int mx, int my) {
		int x = contentX;
		int w = contentW - 7;
		int rowH = 30;
		clampScroll(settingsHeight);

		c.scissor(contentX, contentY, contentX + contentW, contentY + contentH);
		clipHits = true;
		int top = contentY - (int) scroll;
		int y = top;

		spaced(c, "GAMEPLAY", x + 2, y + 2, FAINT, 2);
		y += 12;
		y = switchRow(c, x, y, w, "Toggle sprint", "Press V to keep sprinting", "toggleSprint");
		y = switchRow(c, x, y, w, "Toggle sneak", "Bind a key for it in Controls", "toggleSneak");
		y = switchRow(c, x, y, w, "Smooth zoom", "Cinematic camera while zooming", "smoothZoom");
		settingRow(c, x, y, w, "Zoom FOV", "How far zoom goes in (C)", OUTLINE);
		int fov = model.value("zoomFov");
		stepper(c, x + w - 9 - 70, y + 8, 70, fov + "\u00B0", mx, my,
				() -> model.set("zoomFov", Math.max(30, fov - 5)),
				() -> model.set("zoomFov", Math.min(70, fov + 5)));
		y += rowH + 8;

		spaced(c, "VISUALS", x + 2, y + 2, FAINT, 2);
		y += 12;
		y = switchRow(c, x, y, w, "Fullbright", "See in the dark. Bind a key for it in Controls", "fullbright");
		y = switchRow(c, x, y, w, "Freelook", "Hold Left Alt to look around without turning", "freelook");
		y = switchRow(c, x, y, w, "Custom block outline", "Color and thickness of the box around blocks", "customOutline");
		if (model.flag("customOutline")) {
			settingRow(c, x, y, w, "Outline color", "", OUTLINE);
			swatches(c, x + w - 9, y + 9, OUTLINE_COLORS, "outlineColor", mx, my);
			y += rowH;
			settingRow(c, x, y, w, "Outline thickness", "", OUTLINE);
			int ow = model.value("outlineWidth");
			stepper(c, x + w - 9 - 70, y + 8, 70, String.valueOf(ow), mx, my,
					() -> model.set("outlineWidth", Math.max(1, ow - 1)),
					() -> model.set("outlineWidth", Math.min(6, ow + 1)));
			y += rowH;
		}
		y = switchRow(c, x, y, w, "Custom hit color", "Tint mobs and players this color when hit", "customHitColor");
		if (model.flag("customHitColor")) {
			settingRow(c, x, y, w, "Hit color", "", OUTLINE);
			swatches(c, x + w - 9, y + 9, HIT_COLORS, "hitColor", mx, my);
			y += rowH;
		}
		y += 8;

		spaced(c, "SINGLEPLAYER ONLY", x + 2, y + 2, FAINT, 2);
		y += 12;
		boolean sp = model.flag("inSingleplayer");
		y = switchRow(c, x, y, w, "Fly", sp ? "Fly in your own worlds, no fall damage" : "Turns on when you play singleplayer", "fly");
		settingRow(c, x, y, w, "Fly speed", "How fast you fly", OUTLINE);
		int fs = model.value("flySpeed");
		stepper(c, x + w - 9 - 70, y + 8, 70, fs + "x", mx, my,
				() -> model.set("flySpeed", Math.max(1, fs - 1)),
				() -> model.set("flySpeed", Math.min(5, fs + 1)));
		y += rowH;
		settingRow(c, x, y, w, "Freecam", "Press F4 to fly the camera away from your player", OUTLINE);
		y += rowH + 8;

		spaced(c, "LOOK", x + 2, y + 2, FAINT, 2);
		y += 12;
		settingRow(c, x, y, w, "Accent color", "Menu highlights", OUTLINE);
		swatches(c, x + w - 9, y + 9, ACCENTS, "accentColor", mx, my);
		y += rowH;
		settingRow(c, x, y, w, "HUD text color", "", OUTLINE);
		swatches(c, x + w - 9, y + 9, TEXT_COLORS, "textColor", mx, my);
		y += rowH;
		settingRow(c, x, y, w, "HUD background", "", OUTLINE);
		int bg = indexOf(BG_ALPHAS, nearest(BG_ALPHAS, model.value("bgAlpha")));
		segmented(c, x + w - 9, y + 7, BG_NAMES, bg, mx, my, i -> model.set("bgAlpha", BG_ALPHAS[i]));
		y += rowH;
		y = switchRow(c, x, y, w, "Text shadow", "Shadow under HUD text", "textShadow");

		settingsHeight = y - top + 2;
		clipHits = false;
		c.noScissor();
		scrollbar(c, settingsHeight);
	}

	// ---- anarchy ----

	private int anarchyHeight = 400;

	private void anarchyPage(Canvas c, int mx, int my) {
		int x = contentX;
		int w = contentW - 7;
		String status = model.anarchyStatus();
		boolean unlocked = status != null;
		clampScroll(anarchyHeight);

		c.scissor(contentX, contentY, contentX + contentW, contentY + contentH);
		clipHits = true;
		int top = contentY - (int) scroll;
		int y = top;

		// Status: green when the modules can run here, red when they can't.
		int edge = unlocked ? ON : OFF;
		round(c, x, y + 1, w, 27, R_SMALL, ALL, unlocked ? 0x902B5D40 : 0x90602A30);
		outline(c, x, y + 1, w, 27, R_SMALL, edge);
		round(c, x + 9, y + 11, 7, 7, R_SMALL, ALL, edge);
		c.text(unlocked ? "Unlocked: " + status : "Locked on this server", x + 22, y + 5, TEXT, Style.BOLD);
		c.text(unlocked ? "These run here. Everything starts off: switch on what you want."
				: "Works in singleplayer, on anarchy servers and on servers that allow it",
				x + 22, y + 16, unlocked ? 0xFFB9E8C9 : 0xFFF0B9BD, Style.REGULAR);
		y += 30 + 8;

		int rowsTop = y;
		spaced(c, "SURVIVAL", x + 2, y + 2, FAINT, 2);
		y += 12;
		y = switchRow(c, x, y, w, "Auto totem", "Keeps a totem in your offhand", "autoTotem");
		y = switchRow(c, x, y, w, "Auto armor", "Puts on the best armor you carry. Never swaps out an elytra", "autoArmor");
		y = switchRow(c, x, y, w, "Auto eat", "Eats from your hotbar when hunger drops. Skips golden apples", "autoEat");
		y = switchRow(c, x, y, w, "No fall", "No fall damage", "noFall");
		y = switchRow(c, x, y, w, "No slow", "Full speed while eating, blocking or using a bow", "noSlow");
		y += 8;

		spaced(c, "VISION", x + 2, y + 2, FAINT, 2);
		y += 12;
		y = switchRow(c, x, y, w, "Player ESP", "Other players glow through walls", "espPlayers");
		y = switchRow(c, x, y, w, "Storage ESP", "Chests, barrels, shulkers and ender chests through walls", "espStorage");
		y = switchRow(c, x, y, w, "Ore ESP", "Diamonds, debris, emeralds, gold. Anti-xray servers hide buried ores", "espOres");
		settingRow(c, x, y, w, "Freecam", "Press F4 to fly the camera away. Works here and in singleplayer", OUTLINE);
		y += 30;

		if (!unlocked) {
			// Still settable, but greyed out so it's clear none of it runs here.
			c.fill(x, rowsTop, x + w, y, 0x70181C24);
		}

		anarchyHeight = y - top + 2;
		clipHits = false;
		c.noScissor();
		scrollbar(c, anarchyHeight);
	}

	// ---- crosshair editor ----

	private static final int[] CROSSHAIR_COLORS = {0xFFFFFFFF, 0xFF55FF55, 0xFF55FFFF, 0xFFFF5555, 0xFFFFFF55, 0xFFFF55FF, 0xFF4C8BF5};
	private static final int[] OUTLINE_COLORS = {0xFF4C8BF5, 0xFFFFFFFF, 0xFF55FF55, 0xFF55FFFF, 0xFFFF5555, 0xFFFFFF55, 0xFFFF55FF};
	private static final int[] HIT_COLORS = {0xFF4C8BF5, 0xFF55FF55, 0xFF55FFFF, 0xFFFF55FF, 0xFFFFFF55, 0xFFFFFFFF, 0xFFFF5555};

	private void crosshairPage(Canvas c, int mx, int my) {
		int x = contentX;
		int y = contentY;
		int previewW = 120;
		int previewH = contentH;

		// Preview: a sky-to-ground backdrop with the crosshair drawn three times bigger.
		int half = previewH / 2;
		for (int i = 0; i < previewH; i++) {
			int col = i < half ? blend(0xFF6F98C9, 0xFFA9C4E4, i / (float) half) : blend(0xFF5D8A3C, 0xFF3F6129, (i - half) / (float) (previewH - half));
			c.fill(x, y + i, x + previewW, y + i + 1, col);
		}
		outline(c, x, y, previewW, previewH, R_SMALL, OUTLINE);
		spaced(c, "PREVIEW", x + 6, y + 5, 0xFF1F2733, 2);
		int scale = 3;
		int pcx = x + previewW / 2;
		int pcy = y + previewH / 2;
		CrosshairShape.Settings settings = new CrosshairShape.Settings(model.value("crosshairStyle"), model.value("crosshairSize"),
				model.value("crosshairGap"), model.value("crosshairThickness"), model.value("crosshairColor") | 0xFF000000,
				model.flag("crosshairOutline"), model.flag("crosshairDot"));
		if (model.flag("customCrosshair")) {
			CrosshairShape.draw((x1, y1, x2, y2, col) -> c.fill(pcx + x1 * scale, pcy + y1 * scale, pcx + x2 * scale, pcy + y2 * scale, col),
					0, 0, settings);
		} else {
			// The default crosshair: a small plus.
			c.fill(pcx - 4 * scale, pcy, pcx + 5 * scale, pcy + scale, 0xFFFFFFFF);
			c.fill(pcx, pcy - 4 * scale, pcx + scale, pcy + 5 * scale, 0xFFFFFFFF);
		}

		int rx = x + previewW + 8;
		int w = contentX + contentW - rx;
		int rowH = 30;
		int ry = y;
		ry = switchRow(c, rx, ry, w, "Custom crosshair", "Off uses Minecraft's own", "customCrosshair");
		settingRow(c, rx, ry, w, "Style", "", OUTLINE);
		segmented(c, rx + w - 9, ry + 7, CrosshairShape.STYLES, model.value("crosshairStyle"), mx, my,
				i -> model.set("crosshairStyle", i));
		ry += rowH;
		ry = stepperRow(c, rx, ry, w, "Size", "crosshairSize", 1, 12, mx, my);
		ry = stepperRow(c, rx, ry, w, "Gap", "crosshairGap", 0, 8, mx, my);
		ry = stepperRow(c, rx, ry, w, "Thickness", "crosshairThickness", 1, 4, mx, my);
		settingRow(c, rx, ry, w, "Color", "", OUTLINE);
		swatches(c, rx + w - 9, ry + 9, CROSSHAIR_COLORS, "crosshairColor", mx, my);
		ry += rowH;
		ry = switchRow(c, rx, ry, w, "Outline", "Thin dark edge so it shows on bright blocks", "crosshairOutline");
		switchRow(c, rx, ry, w, "Center dot", "", "crosshairDot");
		maxScroll = 0;
	}

	private int stepperRow(Canvas c, int x, int y, int w, String label, String key, int min, int max, int mx, int my) {
		settingRow(c, x, y, w, label, "", OUTLINE);
		int v = model.value(key);
		stepper(c, x + w - 9 - 70, y + 8, 70, String.valueOf(v), mx, my,
				() -> model.set(key, Math.max(min, v - 1)),
				() -> model.set(key, Math.min(max, v + 1)));
		return y + 30;
	}

	private static int blend(int a, int b, float t) {
		t = Math.max(0f, Math.min(1f, t));
		int r = (int) (((a >> 16) & 0xFF) + (((b >> 16) & 0xFF) - ((a >> 16) & 0xFF)) * t);
		int g = (int) (((a >> 8) & 0xFF) + (((b >> 8) & 0xFF) - ((a >> 8) & 0xFF)) * t);
		int bl = (int) ((a & 0xFF) + ((b & 0xFF) - (a & 0xFF)) * t);
		return 0xFF000000 | (r << 16) | (g << 8) | bl;
	}

	private static int indexOf(int[] values, int v) {
		for (int i = 0; i < values.length; i++) {
			if (values[i] == v) {
				return i;
			}
		}
		return 0;
	}

	// =====================================================================
	// Widgets

	/** A settings row: 28 tall inside a 30 step, a label and an optional grey hint under it. */
	private void settingRow(Canvas c, int x, int y, int w, String label, String hint, int border) {
		round(c, x, y + 1, w, 27, R_SMALL, ALL, TILE);
		outline(c, x, y + 1, w, 27, R_SMALL, border);
		if (hint.isEmpty()) {
			c.text(label, x + 9, y + 10, TEXT, Style.REGULAR);
		} else {
			c.text(label, x + 9, y + 5, TEXT, Style.REGULAR);
			c.text(hint, x + 9, y + 16, FAINT, Style.REGULAR);
		}
	}

	private int switchRow(Canvas c, int x, int y, int w, String label, String hint, String key) {
		boolean on = model.flag(key);
		settingRow(c, x, y, w, label, hint, on ? ON : OFF);
		toggle(c, x + w - 28, y + 10, on);
		addHit(x, y + 1, w, 27, () -> model.flip(key));
		return y + 30;
	}

	private void toggle(Canvas c, int x, int y, boolean on) {
		round(c, x, y, 18, 10, R_PILL, ALL, on ? ON : 0xFF4A515E);
		round(c, on ? x + 10 : x + 2, y + 2, 6, 6, R_SMALL, ALL, 0xFFFFFFFF);
	}

	private void stepper(Canvas c, int x, int y, int w, String value, int mx, int my, Runnable down, Runnable up) {
		round(c, x, y, w, 14, R_SMALL, ALL, FIELD);
		outline(c, x, y, w, 14, R_SMALL, OUTLINE);
		c.text("‹", x + 5, y + 3, inside(mx, my, x, y, 14, 14) ? TEXT : MUTED, Style.BOLD);
		c.text("›", x + w - 9, y + 3, inside(mx, my, x + w - 14, y, 14, 14) ? TEXT : MUTED, Style.BOLD);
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

	/** A row of options drawn leftwards from {@code right}; {@code pick} gets the chosen index. */
	private void segmented(Canvas c, int right, int y, String[] names, int current, int mx, int my,
			java.util.function.IntConsumer pick) {
		int[] widths = new int[names.length];
		int total = 2;
		for (int i = 0; i < names.length; i++) {
			widths[i] = c.width(names[i], Style.REGULAR) + 10;
			total += widths[i];
		}
		int x = right - total;
		round(c, x, y, total, 15, R_SMALL, ALL, FIELD);
		outline(c, x, y, total, 15, R_SMALL, OUTLINE);
		int bx = x + 1;
		for (int i = 0; i < names.length; i++) {
			boolean on = i == current;
			boolean hover = inside(mx, my, bx, y, widths[i], 15);
			if (on) {
				round(c, bx, y + 1, widths[i], 13, R_SMALL, ALL, accent());
			} else if (hover) {
				round(c, bx, y + 1, widths[i], 13, R_SMALL, ALL, 0x26FFFFFF);
			}
			c.text(names[i], bx + 5, y + 3, on ? textOn(accent()) : MUTED, Style.REGULAR);
			int chosen = i;
			addHit(bx, y, widths[i], 15, () -> pick.accept(chosen));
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

	private static void glyph(Canvas c, int codepoint, int x, int y, int color) {
		c.text(new String(Character.toChars(codepoint)), x, y, color, Style.ICON);
	}

	// ---- letter-spaced text ----

	/** Small capitals with extra space between letters. */
	private static void spaced(Canvas c, String s, int x, int y, int color, int spacing) {
		int cx = x;
		for (int i = 0; i < s.length(); i++) {
			String ch = String.valueOf(s.charAt(i));
			c.text(ch, cx, y, color, Style.SMALL);
			cx += c.width(ch, Style.SMALL) + spacing;
		}
	}

	private static int spacedWidth(Canvas c, String s, int spacing) {
		int w = 0;
		for (int i = 0; i < s.length(); i++) {
			w += c.width(String.valueOf(s.charAt(i)), Style.SMALL) + spacing;
		}
		return Math.max(0, w - spacing);
	}

	/** Profile names: regular letters, slightly spaced. */
	private static void spacedLower(Canvas c, String s, int x, int y, int color) {
		int cx = x;
		for (int i = 0; i < s.length(); i++) {
			String ch = String.valueOf(s.charAt(i));
			c.text(ch, cx, y, color, Style.REGULAR);
			cx += c.width(ch, Style.REGULAR) + 1;
		}
	}

	// =====================================================================
	// Input

	public boolean click(double mx, double my) {
		for (int i = hits.size() - 1; i >= 0; i--) {
			Hit h = hits.get(i);
			if (h.contains(mx, my)) {
				searchFocused = false;
				h.action().run();
				return i != 0; // index 0 is the dimmed world around the panel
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
		if (renaming != null) {
			if (key == 256) {
				renaming = null;
			} else if (key == 257 || key == 335) {
				commitRename();
			} else if (key == 259 && !renameText.isEmpty()) {
				renameText = renameText.substring(0, renameText.length() - 1);
				renameError = false;
			}
			return true;
		}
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

	/** Typing goes into the profile being renamed, or else into the search box on the mod list. */
	public boolean typed(String s) {
		if (renaming != null) {
			if (renameText.length() < 20 && !s.isEmpty() && s.codePointAt(0) >= 32) {
				renameText += s;
				renameError = false;
			}
			return true;
		}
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
			} else if (chip == 0 || (chip == NEW_CHIP ? m.isNew() : CHIP_CATEGORY[chip].equals(m.category()))) {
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

	/** Text that stays readable on a filled color: dark on light colors (like cyan), white on dark ones. */
	private static int textOn(int fill) {
		int r = (fill >> 16) & 0xFF;
		int g = (fill >> 8) & 0xFF;
		int b = fill & 0xFF;
		double luminance = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
		return luminance > 0.62 ? 0xFF10141A : 0xFFFFFFFF;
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
