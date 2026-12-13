package dev.gargclient.screen;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.input.CharacterEvent;
import net.minecraft.client.input.KeyEvent;
import net.minecraft.client.input.MouseButtonEvent;
import net.minecraft.network.chat.Component;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;

import dev.gargclient.GargConfig;
import dev.gargclient.module.HudModule;
import dev.gargclient.module.Modules;

/**
 * The Right Shift menu. A see-through panel over the world: MODS / SETTINGS tabs, colored category chips,
 * search, and a grid of module tiles (icon, name, gear). Tile borders are green when a module is on and red
 * when it is off. Click a tile to toggle it, click its gear for options.
 */
public final class ModMenuScreen extends Screen {
	// Palette (ARGB). Translucent so the world shows through, like an in-game overlay.
	private static final int PANEL = 0xC0101216;
	private static final int HEADER = 0xD00B0C0F;
	private static final int SIDE = 0x9008090C;
	private static final int TILE = 0x70202228;
	private static final int TILE_HOVER = 0x90303440;
	private static final int LINE = 0x60FFFFFF;
	private static final int DIVIDER = 0x30FFFFFF;
	private static final int TEXT = 0xFFE8E9EE;
	private static final int MUTED = 0xFF9095A0;
	private static final int ON = 0xFF3FBF6A;
	private static final int OFF = 0xFFC4424A;

	private static final String[] CATEGORIES = {"All", "Combat", "Player", "World", "Info"};
	private static final int[] CATEGORY_COLORS = {0xFF4A8FE0, 0xFFD9534F, 0xFF3FBF6A, 0xFF2BB3A5, 0xFF7A6FE0};

	private static final int[] ACCENTS = {0xFF55FFFF, 0xFFF28C38, 0xFFA678FF, 0xFF4ADE80, 0xFFFF5C5C, 0xFFFF6FB5, 0xFFFFD34D};
	private static final String[] ACCENT_NAMES = {"Cyan", "Orange", "Purple", "Green", "Red", "Pink", "Gold"};
	private static final int[] TEXT_COLORS = {0xFFFFFFFF, 0xFFD0D3DA, 0xFF55FFFF, 0xFFFFFF55, 0xFF55FF55, 0xFFFF88CC};
	private static final String[] TEXT_NAMES = {"White", "Silver", "Aqua", "Yellow", "Lime", "Pink"};
	private static final int[] BG_ALPHAS = {0x00, 0x40, 0x6F, 0xA0, 0xD0};
	private static final String[] BG_NAMES = {"Off", "Light", "Normal", "Dark", "Solid"};

	private enum Tab { MODS, SETTINGS }

	/** A clickable rectangle collected while drawing. */
	private record Hit(int x, int y, int w, int h, Runnable action) {
		boolean contains(double mx, double my) {
			return mx >= x && my >= y && mx < x + w && my < y + h;
		}
	}

	private final List<Hit> hits = new ArrayList<>();
	private final Map<String, ItemStack> icons = new HashMap<>();

	private static Tab tab = Tab.MODS;
	private static int category;
	private String search = "";
	private boolean searchFocused;
	private double scroll;
	private int maxScroll;
	private long resetArmedAt;
	/** Module whose gear was clicked, shown as a small options box. */
	private HudModule options;

	private int gridX;
	private int gridY;
	private int gridW;
	private int gridH;

	public ModMenuScreen() {
		super(Component.translatable("coreclient.menu.title"));
	}

	// ---------------------------------------------------------------------
	// Drawing

	@Override
	public void extractRenderState(GuiGraphicsExtractor g, int mouseX, int mouseY, float delta) {
		super.extractRenderState(g, mouseX, mouseY, delta);
		hits.clear();

		int pw = Math.min(500, this.width - 16);
		int ph = Math.min(300, this.height - 16);
		int px = (this.width - pw) / 2;
		int py = (this.height - ph) / 2;
		int headerH = 28;
		int sideW = Math.min(112, pw / 4);

		roundFill(g, px, py, pw, ph, R_BIG, PANEL);
		roundFill(g, px, py, pw, headerH, R_BIG, TL | TR, HEADER);
		g.fill(px, py + headerH, px + pw, py + headerH + 1, DIVIDER);

		// Wordmark
		int accent = GargConfig.get().accentColor;
		int lx = px + 10;
		int ly = py + 10;
		roundOutline(g, lx, ly - 2, 12, 12, R_MED, accent);
		roundFill(g, lx + 3, ly + 1, 6, 6, R_SMALL, accent);
		spaced(g, "CORE", lx + 18, ly, TEXT, 1);
		spaced(g, "CLIENT", lx + 18 + spacedWidth("CORE", 1) + 3, ly, accent, 1);

		// Tabs
		int tx = px + sideW + 40;
		tx = tabButton(g, tx, py + 6, "MODS", tab == Tab.MODS, mouseX, mouseY, () -> {
			tab = Tab.MODS;
			options = null;
		});
		tabButton(g, tx + 4, py + 6, "SETTINGS", tab == Tab.SETTINGS, mouseX, mouseY, () -> {
			tab = Tab.SETTINGS;
			options = null;
			searchFocused = false;
		});

		// Close
		int cx = px + pw - 22;
		boolean closeHover = inside(mouseX, mouseY, cx, py + 6, 16, 16);
		roundFill(g, cx, py + 6, 16, 16, R_MED, closeHover ? 0x60FFFFFF : 0x30FFFFFF);
		roundOutline(g, cx, py + 6, 16, 16, R_MED, LINE);
		g.centeredText(this.font, "x", cx + 8, py + 9, TEXT);
		hits.add(new Hit(cx, py + 6, 16, 16, this::onClose));

		// Sidebar
		int sy = py + headerH + 1;
		roundFill(g, px, sy, sideW, py + ph - sy, R_BIG, BL, SIDE);
		g.fill(px + sideW, sy, px + sideW + 1, py + ph, DIVIDER);
		drawSidebar(g, px, sy, sideW, py + ph - sy, mouseX, mouseY);

		int cx0 = px + sideW + 10;
		int cy0 = sy + 8;
		int cw = pw - sideW - 20;
		int ch = py + ph - cy0 - 8;
		if (tab == Tab.MODS) {
			drawMods(g, cx0, cy0, cw, ch, mouseX, mouseY);
		} else {
			drawSettings(g, cx0, cy0, cw, mouseX, mouseY);
		}

		if (options != null) {
			drawOptions(g, mouseX, mouseY);
		}
	}

	private void drawSidebar(GuiGraphicsExtractor g, int x, int y, int w, int h, int mouseX, int mouseY) {
		GargConfig cfg = GargConfig.get();
		spaced(g, "QUICK", x + 8, y + 8, MUTED, 1);
		int ry = y + 20;
		ry = quickRow(g, x, ry, w, "Toggle sprint", cfg.toggleSprint, mouseX, mouseY, () -> {
			cfg.toggleSprint = !cfg.toggleSprint;
			if (!cfg.toggleSprint) {
				cfg.sprintToggled = false;
			}
		});
		ry = quickRow(g, x, ry, w, "Toggle sneak", cfg.toggleSneak, mouseX, mouseY, () -> {
			cfg.toggleSneak = !cfg.toggleSneak;
			if (!cfg.toggleSneak) {
				cfg.sneakToggled = false;
			}
		});
		ry = quickRow(g, x, ry, w, "Smooth zoom", cfg.smoothZoom, mouseX, mouseY, () -> cfg.smoothZoom = !cfg.smoothZoom);
		ry = quickRow(g, x, ry, w, "Backgrounds", cfg.background, mouseX, mouseY, () -> cfg.background = !cfg.background);
		quickRow(g, x, ry, w, "Text shadow", cfg.textShadow, mouseX, mouseY, () -> cfg.textShadow = !cfg.textShadow);

		int on = 0;
		for (HudModule m : Modules.ALL) {
			if (m.state.enabled) {
				on++;
			}
		}
		String count = on + " of " + Modules.ALL.size() + " mods on";
		g.text(this.font, count, x + 8, y + h - 40, MUTED, false);

		// Edit HUD layout: the one filled button in the menu.
		int bx = x + 6;
		int by = y + h - 26;
		int bw = w - 12;
		boolean hover = inside(mouseX, mouseY, bx, by, bw, 18);
		roundFill(g, bx, by, bw, 18, R_MED, hover ? lighten(cfg.accentColor) : darken(cfg.accentColor));
		roundOutline(g, bx, by, bw, 18, R_MED, cfg.accentColor);
		spacedCentered(g, "EDIT HUD LAYOUT", bx + bw / 2, by + 5, 0xFFFFFFFF, 1);
		hits.add(new Hit(bx, by, bw, 18, () -> this.minecraft.setScreen(new HudEditorScreen(this))));
	}

	private int quickRow(GuiGraphicsExtractor g, int x, int y, int w, String label, boolean value,
			int mouseX, int mouseY, Runnable action) {
		boolean hover = inside(mouseX, mouseY, x + 4, y, w - 8, 16);
		if (hover) {
			roundFill(g, x + 4, y, w - 8, 16, R_MED, 0x20FFFFFF);
		}
		g.text(this.font, label, x + 8, y + 4, TEXT, false);
		int dot = value ? ON : OFF;
		roundFill(g, x + w - 15, y + 5, 7, 7, R_MED, dot);
		hits.add(new Hit(x + 4, y, w - 8, 16, () -> {
			action.run();
			GargConfig.get().save();
		}));
		return y + 17;
	}

	private void drawMods(GuiGraphicsExtractor g, int x, int y, int w, int h, int mouseX, int mouseY) {
		// Category chips
		int cx = x;
		for (int i = 0; i < CATEGORIES.length; i++) {
			String label = CATEGORIES[i].toUpperCase(Locale.ROOT);
			int cw = spacedWidth(label, 1) + 12;
			int color = CATEGORY_COLORS[i];
			boolean active = i == category;
			boolean hover = inside(mouseX, mouseY, cx, y, cw, 14);
			roundFill(g, cx, y, cw, 14, R_MED, active ? color : withAlpha(color, hover ? 0x60 : 0x35));
			roundOutline(g, cx, y, cw, 14, R_MED, active ? lighten(color) : withAlpha(color, 0xC0));
			spaced(g, label, cx + 6, y + 3, active ? 0xFFFFFFFF : lighten(color), 1);
			int chosen = i;
			hits.add(new Hit(cx, y, cw, 14, () -> {
				category = chosen;
				scroll = 0;
			}));
			cx += cw + 4;
		}

		// Search
		int sx = cx + 4;
		int sw = x + w - sx;
		if (sw >= 50) {
			roundFill(g, sx, y, sw, 14, R_MED, searchFocused ? 0x60000000 : 0x40000000);
			roundOutline(g, sx, y, sw, 14, R_MED, searchFocused ? GargConfig.get().accentColor : LINE);
			boolean caret = searchFocused && (System.currentTimeMillis() / 500) % 2 == 0;
			String shown = search.isEmpty() && !searchFocused ? "search..." : search + (caret ? "_" : "");
			g.text(this.font, this.font.plainSubstrByWidth(shown, sw - 8), sx + 4, y + 3,
					search.isEmpty() && !searchFocused ? MUTED : TEXT, false);
			hits.add(new Hit(sx, y, sw, 14, () -> searchFocused = true));
		}

		// Tiles
		List<HudModule> list = new ArrayList<>();
		String q = search.toLowerCase(Locale.ROOT).trim();
		for (HudModule m : Modules.ALL) {
			if (category != 0 && !CATEGORIES[category].equals(m.category())) {
				continue;
			}
			if (!q.isEmpty() && !m.name.toLowerCase(Locale.ROOT).contains(q)
					&& !m.description().toLowerCase(Locale.ROOT).contains(q)) {
				continue;
			}
			list.add(m);
		}

		gridX = x;
		gridY = y + 22;
		gridW = w - 6;
		gridH = h - 22;
		int cols = gridW >= 330 ? 3 : 2;
		int gap = 6;
		int tileW = (gridW - gap * (cols - 1)) / cols;
		int tileH = 26;
		int rows = (list.size() + cols - 1) / cols;
		int contentH = rows * (tileH + gap) - gap;
		maxScroll = Math.max(0, contentH - gridH);
		scroll = Math.max(0, Math.min(scroll, maxScroll));

		if (list.isEmpty()) {
			g.text(this.font, "No mods match.", gridX, gridY + 4, MUTED, false);
			return;
		}

		g.enableScissor(gridX, gridY, gridX + gridW, gridY + gridH);
		boolean mouseInGrid = inside(mouseX, mouseY, gridX, gridY, gridW, gridH) && options == null;
		for (int i = 0; i < list.size(); i++) {
			HudModule m = list.get(i);
			int tx = gridX + (i % cols) * (tileW + gap);
			int ty = gridY + (i / cols) * (tileH + gap) - (int) scroll;
			if (ty + tileH < gridY || ty > gridY + gridH) {
				continue;
			}
			int gearX = tx + tileW - 20;
			boolean hoverTile = mouseInGrid && inside(mouseX, mouseY, tx, ty, tileW - 20, tileH);
			boolean hoverGear = mouseInGrid && inside(mouseX, mouseY, gearX, ty, 20, tileH);

			roundFill(g, tx, ty, tileW, tileH, R_BIG, hoverTile || hoverGear ? TILE_HOVER : TILE);
			int border = m.state.enabled ? ON : OFF;
			roundOutline(g, tx, ty, tileW, tileH, R_BIG, hoverTile ? lighten(border) : border);

			g.item(icon(m), tx + 5, ty + 5);
			String name = fit(m.name, tileW - 25 - 24);
			g.text(this.font, name, tx + 25, ty + 9, m.state.enabled ? TEXT : MUTED, false);

			// Gear, separated by a thin line
			g.fill(gearX, ty + 5, gearX + 1, ty + tileH - 5, DIVIDER);
			gear(g, gearX + 10, ty + tileH / 2, hoverGear ? 0xFFFFFFFF : MUTED);

			int top = Math.max(ty, gridY);
			int bottom = Math.min(ty + tileH, gridY + gridH);
			if (bottom > top) {
				hits.add(new Hit(tx, top, tileW - 20, bottom - top, () -> {
					m.state.enabled = !m.state.enabled;
					GargConfig.get().save();
				}));
				hits.add(new Hit(gearX, top, 20, bottom - top, () -> options = m));
			}
		}
		g.disableScissor();

		if (maxScroll > 0) {
			int trackX = gridX + gridW + 3;
			int thumbH = Math.max(14, gridH * gridH / contentH);
			int thumbY = gridY + (int) ((gridH - thumbH) * (scroll / maxScroll));
			g.fill(trackX, gridY, trackX + 2, gridY + gridH, DIVIDER);
			roundFill(g, trackX - 1, thumbY, 4, thumbH, R_SMALL, LINE);
		}
	}

	/** Small box for one module: on/off, reset its position, or jump to the layout editor. */
	private void drawOptions(GuiGraphicsExtractor g, int mouseX, int mouseY) {
		HudModule m = options;
		int w = 170;
		int h = 92;
		int x = (this.width - w) / 2;
		int y = (this.height - h) / 2;
		// Clicking outside closes it (added first, so the box's own hits win).
		hits.add(new Hit(0, 0, this.width, this.height, () -> options = null));
		g.fill(0, 0, this.width, this.height, 0x50000000);
		roundFill(g, x, y, w, h, R_BIG, 0xF0121418);
		roundOutline(g, x, y, w, h, R_BIG, m.state.enabled ? ON : OFF);
		hits.add(new Hit(x, y, w, h, () -> { }));

		g.item(icon(m), x + 8, y + 7);
		g.text(this.font, m.name, x + 28, y + 7, TEXT, false);
		g.text(this.font, fit(m.description(), w - 36), x + 28, y + 17, MUTED, false);

		int by = y + 34;
		optionButton(g, x + 8, by, w - 16, m.state.enabled ? "Turn off" : "Turn on", mouseX, mouseY, () -> {
			m.state.enabled = !m.state.enabled;
			GargConfig.get().save();
		});
		optionButton(g, x + 8, by + 18, (w - 20) / 2, "Reset position", mouseX, mouseY, () -> {
			GargConfig.get().modules.remove(m.id);
			Modules.init();
			options = null;
		});
		optionButton(g, x + 12 + (w - 20) / 2, by + 18, (w - 20) / 2, "Move", mouseX, mouseY, () -> {
			options = null;
			this.minecraft.setScreen(new HudEditorScreen(this));
		});
		optionButton(g, x + 8, by + 36, w - 16, "Close", mouseX, mouseY, () -> options = null);
	}

	private void optionButton(GuiGraphicsExtractor g, int x, int y, int w, String label, int mouseX, int mouseY, Runnable action) {
		boolean hover = inside(mouseX, mouseY, x, y, w, 15);
		roundFill(g, x, y, w, 15, R_MED, hover ? 0x50FFFFFF : 0x25FFFFFF);
		roundOutline(g, x, y, w, 15, R_MED, hover ? 0xA0FFFFFF : LINE);
		g.centeredText(this.font, label, x + w / 2, y + 4, TEXT);
		hits.add(new Hit(x, y, w, 15, action));
	}

	private void drawSettings(GuiGraphicsExtractor g, int x, int y, int w, int mouseX, int mouseY) {
		GargConfig cfg = GargConfig.get();
		int ry = y;
		ry = section(g, x, ry, w, "GAMEPLAY");
		ry = switchRow(g, x, ry, w, "Toggle sprint", "Press V to keep sprinting", cfg.toggleSprint, mouseX, mouseY, () -> {
			cfg.toggleSprint = !cfg.toggleSprint;
			if (!cfg.toggleSprint) {
				cfg.sprintToggled = false;
			}
		});
		ry = switchRow(g, x, ry, w, "Toggle sneak", "Bind a key for it in Controls", cfg.toggleSneak, mouseX, mouseY, () -> {
			cfg.toggleSneak = !cfg.toggleSneak;
			if (!cfg.toggleSneak) {
				cfg.sneakToggled = false;
			}
		});
		ry = switchRow(g, x, ry, w, "Smooth zoom", "Cinematic camera while zooming (C)", cfg.smoothZoom, mouseX, mouseY,
				() -> cfg.smoothZoom = !cfg.smoothZoom);
		ry = cycleRow(g, x, ry, w, "Zoom FOV", cfg.zoomFov + "°", mouseX, mouseY,
				() -> cfg.zoomFov = Math.max(30, cfg.zoomFov - 5),
				() -> cfg.zoomFov = Math.min(70, cfg.zoomFov + 5));

		ry = section(g, x, ry + 4, w, "LOOK");
		ry = cycleRow(g, x, ry, w, "Accent color", ACCENT_NAMES[indexOf(ACCENTS, cfg.accentColor)], mouseX, mouseY,
				() -> cfg.accentColor = ACCENTS[step(ACCENTS, cfg.accentColor, -1)],
				() -> cfg.accentColor = ACCENTS[step(ACCENTS, cfg.accentColor, 1)]);
		ry = cycleRow(g, x, ry, w, "HUD text color", TEXT_NAMES[indexOf(TEXT_COLORS, cfg.textColor)], mouseX, mouseY,
				() -> cfg.textColor = TEXT_COLORS[step(TEXT_COLORS, cfg.textColor, -1)],
				() -> cfg.textColor = TEXT_COLORS[step(TEXT_COLORS, cfg.textColor, 1)]);
		int alpha = cfg.background ? (cfg.backgroundColor >>> 24) : 0;
		ry = cycleRow(g, x, ry, w, "HUD backgrounds", BG_NAMES[indexOf(BG_ALPHAS, alpha)], mouseX, mouseY,
				() -> setBackground(BG_ALPHAS[step(BG_ALPHAS, alpha, -1)]),
				() -> setBackground(BG_ALPHAS[step(BG_ALPHAS, alpha, 1)]));
		ry = switchRow(g, x, ry, w, "Text shadow", "Drop shadow under HUD text", cfg.textShadow, mouseX, mouseY,
				() -> cfg.textShadow = !cfg.textShadow);

		ry = section(g, x, ry + 4, w, "LAYOUT");
		boolean armed = System.currentTimeMillis() - resetArmedAt < 3000;
		optionButton(g, x, ry, 140, armed ? "Click again to reset" : "Reset HUD layout", mouseX, mouseY, () -> {
			if (System.currentTimeMillis() - resetArmedAt < 3000) {
				Modules.resetLayout();
				resetArmedAt = 0;
			} else {
				resetArmedAt = System.currentTimeMillis();
			}
		});
	}

	private int section(GuiGraphicsExtractor g, int x, int y, int w, String title) {
		spaced(g, title, x, y, MUTED, 1);
		g.fill(x + spacedWidth(title, 1) + 6, y + 4, x + w, y + 5, DIVIDER);
		return y + 13;
	}

	private int switchRow(GuiGraphicsExtractor g, int x, int y, int w, String label, String hint, boolean value,
			int mouseX, int mouseY, Runnable action) {
		boolean hover = inside(mouseX, mouseY, x, y, w, 20);
		roundFill(g, x, y, w, 20, R_BIG, hover ? TILE_HOVER : TILE);
		roundOutline(g, x, y, w, 20, R_BIG, value ? ON : OFF);
		g.text(this.font, label, x + 6, y + 6, TEXT, false);
		int hx = x + 12 + this.font.width(label);
		g.text(this.font, fit(hint, Math.max(0, x + w - 34 - hx)), hx, y + 6, MUTED, false);
		String state = value ? "ON" : "OFF";
		g.text(this.font, state, x + w - 6 - this.font.width(state), y + 6, value ? ON : OFF, false);
		hits.add(new Hit(x, y, w, 20, () -> {
			action.run();
			GargConfig.get().save();
		}));
		return y + 23;
	}

	private int cycleRow(GuiGraphicsExtractor g, int x, int y, int w, String label, String value,
			int mouseX, int mouseY, Runnable prev, Runnable next) {
		roundFill(g, x, y, w, 20, R_BIG, TILE);
		roundOutline(g, x, y, w, 20, R_BIG, LINE);
		g.text(this.font, label, x + 6, y + 6, TEXT, false);
		int boxW = 96;
		int bx = x + w - boxW - 4;
		arrow(g, bx, y + 3, "<", mouseX, mouseY, prev);
		arrow(g, bx + boxW - 14, y + 3, ">", mouseX, mouseY, next);
		g.centeredText(this.font, value, bx + boxW / 2, y + 6, TEXT);
		return y + 23;
	}

	private void arrow(GuiGraphicsExtractor g, int x, int y, String label, int mouseX, int mouseY, Runnable action) {
		boolean hover = inside(mouseX, mouseY, x, y, 14, 14);
		roundFill(g, x, y, 14, 14, R_MED, hover ? 0x50FFFFFF : 0x25FFFFFF);
		g.centeredText(this.font, label, x + 7, y + 3, TEXT);
		hits.add(new Hit(x, y, 14, 14, () -> {
			action.run();
			GargConfig.get().save();
		}));
	}

	private int tabButton(GuiGraphicsExtractor g, int x, int y, String label, boolean active, int mouseX, int mouseY, Runnable action) {
		int w = spacedWidth(label, 2) + 18;
		boolean hover = inside(mouseX, mouseY, x, y, w, 16);
		roundFill(g, x, y, w, 16, R_MED, active ? 0x40FFFFFF : hover ? 0x25FFFFFF : 0x12FFFFFF);
		roundOutline(g, x, y, w, 16, R_MED, active ? 0xB0FFFFFF : LINE);
		spaced(g, label, x + 9, y + 4, active ? 0xFFFFFFFF : MUTED, 2);
		hits.add(new Hit(x, y, w, 16, action));
		return x + w;
	}

	/** A small gear: a ring with eight teeth. */
	private static void gear(GuiGraphicsExtractor g, int cx, int cy, int color) {
		g.fill(cx - 3, cy - 3, cx + 3, cy + 3, color);
		g.fill(cx - 1, cy - 1, cx + 1, cy + 1, 0xFF15171C);
		g.fill(cx - 1, cy - 5, cx + 1, cy - 3, color);
		g.fill(cx - 1, cy + 3, cx + 1, cy + 5, color);
		g.fill(cx - 5, cy - 1, cx - 3, cy + 1, color);
		g.fill(cx + 3, cy - 1, cx + 5, cy + 1, color);
		g.fill(cx - 4, cy - 4, cx - 2, cy - 2, color);
		g.fill(cx + 2, cy - 4, cx + 4, cy - 2, color);
		g.fill(cx - 4, cy + 2, cx - 2, cy + 4, color);
		g.fill(cx + 2, cy + 2, cx + 4, cy + 4, color);
	}

	// ---- rounded shapes (the game only draws square rectangles, so corners are stepped pixel by pixel) ----

	private static final int[] R_SMALL = {1};
	private static final int[] R_MED = {2, 1};
	private static final int[] R_BIG = {4, 2, 1, 1};

	private static final int TL = 1;
	private static final int TR = 2;
	private static final int BL = 4;
	private static final int BR = 8;
	private static final int ALL = TL | TR | BL | BR;

	/** Filled rectangle with rounded corners. {@code r[i]} is how far row i of a corner is pulled in. */
	private static void roundFill(GuiGraphicsExtractor g, int x, int y, int w, int h, int[] r, int corners, int color) {
		int k = Math.min(r.length, h / 2);
		for (int i = 0; i < k; i++) {
			int lt = (corners & TL) != 0 ? r[i] : 0;
			int rt = (corners & TR) != 0 ? r[i] : 0;
			int lb = (corners & BL) != 0 ? r[i] : 0;
			int rb = (corners & BR) != 0 ? r[i] : 0;
			g.fill(x + lt, y + i, x + w - rt, y + i + 1, color);
			g.fill(x + lb, y + h - 1 - i, x + w - rb, y + h - i, color);
		}
		g.fill(x, y + k, x + w, y + h - k, color);
	}

	private static void roundFill(GuiGraphicsExtractor g, int x, int y, int w, int h, int[] r, int color) {
		roundFill(g, x, y, w, h, r, ALL, color);
	}

	/** One-pixel outline that follows the same rounded corners as {@link #roundFill}. */
	private static void roundOutline(GuiGraphicsExtractor g, int x, int y, int w, int h, int[] r, int color) {
		int k = Math.min(r.length, h / 2);
		g.fill(x + r[0], y, x + w - r[0], y + 1, color);
		g.fill(x + r[0], y + h - 1, x + w - r[0], y + h, color);
		for (int i = 1; i <= k; i++) {
			int in = i < k ? r[i] : 0;
			int end = Math.max(r[i - 1], in + 1);
			g.fill(x + in, y + i, x + end, y + i + 1, color);
			g.fill(x + w - end, y + i, x + w - in, y + i + 1, color);
			g.fill(x + in, y + h - 1 - i, x + end, y + h - i, color);
			g.fill(x + w - end, y + h - 1 - i, x + w - in, y + h - i, color);
		}
		g.fill(x, y + k + 1, x + 1, y + h - k - 1, color);
		g.fill(x + w - 1, y + k + 1, x + w, y + h - k - 1, color);
	}

	/** Shortens text to fit, ending with "...". */
	private String fit(String s, int maxW) {
		if (this.font.width(s) <= maxW) {
			return s;
		}
		return this.font.plainSubstrByWidth(s, Math.max(0, maxW - this.font.width("..."))).trim() + "...";
	}

	// ---- letter-spaced capitals for headings, tabs and chips ----

	private void spaced(GuiGraphicsExtractor g, String s, int x, int y, int color, int spacing) {
		int cx = x;
		for (int i = 0; i < s.length(); i++) {
			String c = String.valueOf(s.charAt(i));
			g.text(this.font, c, cx, y, color, false);
			cx += this.font.width(c) + spacing;
		}
	}

	private int spacedWidth(String s, int spacing) {
		int w = 0;
		for (int i = 0; i < s.length(); i++) {
			w += this.font.width(String.valueOf(s.charAt(i))) + spacing;
		}
		return Math.max(0, w - spacing);
	}

	private void spacedCentered(GuiGraphicsExtractor g, String s, int centerX, int y, int color, int spacing) {
		spaced(g, s, centerX - spacedWidth(s, spacing) / 2, y, color, spacing);
	}

	// ---- icons ----

	private ItemStack icon(HudModule m) {
		return icons.computeIfAbsent(m.id, id -> new ItemStack(iconItem(id)));
	}

	private static Item iconItem(String id) {
		return switch (id) {
			case "fps" -> Items.REDSTONE;
			case "cps" -> Items.STONE_BUTTON;
			case "coords" -> Items.MAP;
			case "ping" -> Items.ENDER_EYE;
			case "clock" -> Items.CLOCK;
			case "sprint" -> Items.FEATHER;
			case "keystrokes" -> Items.OAK_BUTTON;
			case "armor" -> Items.IRON_CHESTPLATE;
			case "potions" -> Items.POTION;
			case "reach" -> Items.IRON_SWORD;
			case "combo" -> Items.BLAZE_POWDER;
			case "speed" -> Items.SUGAR;
			case "items" -> Items.TOTEM_OF_UNDYING;
			case "compass" -> Items.COMPASS;
			case "memory" -> Items.COMPARATOR;
			case "server" -> Items.NAME_TAG;
			case "target" -> Items.TARGET;
			case "armor_icons" -> Items.DIAMOND_CHESTPLATE;
			case "health" -> Items.GOLDEN_APPLE;
			case "daytime" -> Items.SUNFLOWER;
			case "biome" -> Items.GRASS_BLOCK;
			case "light" -> Items.TORCH;
			case "session" -> Items.BOOK;
			case "nearby" -> Items.PLAYER_HEAD;
			case "rotation" -> Items.SPYGLASS;
			case "cooldown" -> Items.DIAMOND_SWORD;
			case "lowhealth" -> Items.REDSTONE_BLOCK;
			case "durability" -> Items.ANVIL;
			case "invfull" -> Items.CHEST;
			case "helditem" -> Items.COBBLESTONE;
			case "xp" -> Items.EXPERIENCE_BOTTLE;
			case "nethercoords" -> Items.OBSIDIAN;
			case "death" -> Items.RECOVERY_COMPASS;
			case "weather" -> Items.WATER_BUCKET;
			case "chunk" -> Items.FILLED_MAP;
			case "entities" -> Items.ZOMBIE_HEAD;
			default -> Items.PAPER;
		};
	}

	// ---------------------------------------------------------------------
	// Input

	@Override
	public boolean mouseClicked(MouseButtonEvent event, boolean doubleClick) {
		if (event.button() == 0) {
			searchFocused = false;
			for (int i = hits.size() - 1; i >= 0; i--) {
				Hit hit = hits.get(i);
				if (hit.contains(event.x(), event.y())) {
					hit.action().run();
					return true;
				}
			}
		}
		return super.mouseClicked(event, doubleClick);
	}

	@Override
	public boolean mouseScrolled(double mouseX, double mouseY, double scrollX, double scrollY) {
		if (tab == Tab.MODS && options == null && inside(mouseX, mouseY, gridX, gridY, gridW + 8, gridH)) {
			scroll = Math.max(0, Math.min(maxScroll, scroll - scrollY * 16));
			return true;
		}
		return super.mouseScrolled(mouseX, mouseY, scrollX, scrollY);
	}

	@Override
	public boolean keyPressed(KeyEvent event) {
		int key = event.key();
		if (options != null && key == 256) { // escape closes the options box first
			options = null;
			return true;
		}
		if (searchFocused) {
			if (key == 259) { // backspace
				if (!search.isEmpty()) {
					search = search.substring(0, search.length() - 1);
					scroll = 0;
				}
				return true;
			}
			if (key == 256 || key == 257) { // escape / enter
				searchFocused = false;
				return true;
			}
		}
		return super.keyPressed(event);
	}

	@Override
	public boolean charTyped(CharacterEvent event) {
		if (searchFocused && event.isAllowedChatCharacter() && search.length() < 24) {
			search += event.codepointAsString();
			scroll = 0;
			return true;
		}
		return super.charTyped(event);
	}

	@Override
	public void onClose() {
		GargConfig.get().save();
		super.onClose();
	}

	@Override
	public boolean isPauseScreen() {
		return false;
	}

	// ---------------------------------------------------------------------
	// Helpers

	private static void setBackground(int alpha) {
		GargConfig cfg = GargConfig.get();
		cfg.background = alpha > 0;
		if (alpha > 0) {
			cfg.backgroundColor = (alpha << 24) | (cfg.backgroundColor & 0x00FFFFFF);
		}
	}

	private static boolean inside(double mx, double my, int x, int y, int w, int h) {
		return mx >= x && my >= y && mx < x + w && my < y + h;
	}

	private static int indexOf(int[] values, int v) {
		for (int i = 0; i < values.length; i++) {
			if (values[i] == v) {
				return i;
			}
		}
		int best = 0;
		long bestDist = Long.MAX_VALUE;
		for (int i = 0; i < values.length; i++) {
			long d = Math.abs((long) values[i] - v);
			if (d < bestDist) {
				bestDist = d;
				best = i;
			}
		}
		return best;
	}

	private static int step(int[] values, int current, int dir) {
		return Math.floorMod(indexOf(values, current) + dir, values.length);
	}

	private static int withAlpha(int argb, int alpha) {
		return (alpha << 24) | (argb & 0x00FFFFFF);
	}

	private static int lighten(int argb) {
		int r = Math.min(255, ((argb >> 16) & 0xFF) + 50);
		int g = Math.min(255, ((argb >> 8) & 0xFF) + 50);
		int b = Math.min(255, (argb & 0xFF) + 50);
		return 0xFF000000 | (r << 16) | (g << 8) | b;
	}

	private static int darken(int argb) {
		int r = ((argb >> 16) & 0xFF) * 6 / 10;
		int g = ((argb >> 8) & 0xFF) * 6 / 10;
		int b = (argb & 0xFF) * 6 / 10;
		return 0xE0000000 | (r << 16) | (g << 8) | b;
	}
}
