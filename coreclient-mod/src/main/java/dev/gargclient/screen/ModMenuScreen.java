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

import dev.gargclient.GargConfig;
import dev.gargclient.module.HudModule;
import dev.gargclient.module.Modules;

/**
 * The Right Shift menu: turn modules on and off, change settings, or open the HUD layout editor.
 * Everything is drawn by hand so it can look like a client menu rather than a vanilla options screen.
 */
public final class ModMenuScreen extends Screen {
	// Palette
	private static final int DIM = 0x99000000;
	private static final int PANEL = 0xF2121318;
	private static final int SIDEBAR = 0xF20C0D11;
	private static final int CARD = 0xFF1A1C23;
	private static final int CARD_HOVER = 0xFF22252E;
	private static final int LINE = 0xFF2A2D36;
	private static final int TEXT = 0xFFEDEEF2;
	private static final int MUTED = 0xFF8B909C;
	private static final int OFF = 0xFF3A3E49;

	private static final String[] CATEGORIES = {"All", "Combat", "Player", "World", "Info"};

	private static final int[] ACCENTS = {0xFF55FFFF, 0xFFF28C38, 0xFFA678FF, 0xFF4ADE80, 0xFFFF5C5C, 0xFFFF6FB5, 0xFFFFD34D};
	private static final String[] ACCENT_NAMES = {"Cyan", "Orange", "Purple", "Green", "Red", "Pink", "Gold"};
	private static final int[] TEXT_COLORS = {0xFFFFFFFF, 0xFFD0D3DA, 0xFF55FFFF, 0xFFFFFF55, 0xFF55FF55, 0xFFFF88CC};
	private static final String[] TEXT_NAMES = {"White", "Silver", "Aqua", "Yellow", "Lime", "Pink"};
	private static final int[] BG_ALPHAS = {0x00, 0x40, 0x6F, 0xA0, 0xD0};
	private static final String[] BG_NAMES = {"Off", "Light", "Normal", "Dark", "Solid"};

	private enum Tab { MODULES, SETTINGS }

	/** A clickable rectangle collected while drawing. */
	private record Hit(int x, int y, int w, int h, Runnable action) {
		boolean contains(double mx, double my) {
			return mx >= x && my >= y && mx < x + w && my < y + h;
		}
	}

	private final List<Hit> hits = new ArrayList<>();
	private final Map<String, Float> knobs = new HashMap<>();
	private final long openedAt = System.currentTimeMillis();

	private static Tab tab = Tab.MODULES;
	private static String category = "All";
	private String search = "";
	private boolean searchFocused;
	private double scroll;
	private int maxScroll;
	private long resetArmedAt;

	// Content area of the current frame, for scrolling.
	private int listX;
	private int listY;
	private int listW;
	private int listH;

	public ModMenuScreen() {
		super(Component.translatable("coreclient.menu.title"));
	}

	@Override
	public void extractRenderState(GuiGraphicsExtractor g, int mouseX, int mouseY, float delta) {
		super.extractRenderState(g, mouseX, mouseY, delta);
		hits.clear();
		GargConfig cfg = GargConfig.get();
		int accent = cfg.accentColor;

		float open = Math.min(1f, (System.currentTimeMillis() - openedAt) / 140f);
		g.fill(0, 0, this.width, this.height, scaleAlpha(DIM, open));

		int pw = Math.min(460, this.width - 20);
		int ph = Math.min(300, this.height - 20);
		int px = (this.width - pw) / 2;
		int py = (this.height - ph) / 2 + (int) ((1f - open) * 8);
		int side = 104;

		// Panel + sidebar
		g.fill(px, py, px + pw, py + ph, PANEL);
		g.fill(px, py, px + side, py + ph, SIDEBAR);
		g.outline(px - 1, py - 1, pw + 2, ph + 2, LINE);
		g.fill(px + side, py, px + side + 1, py + ph, LINE);

		// Logo
		int lx = px + 12;
		int ly = py + 12;
		g.fill(lx, ly, lx + 12, ly + 12, accent);
		g.text(this.font, "C", lx + 3, ly + 2, 0xFF0C0D11, false);
		g.text(this.font, "CORE", lx + 17, ly + 2, TEXT, false);
		g.text(this.font, "CLIENT", lx + 17 + this.font.width("CORE"), ly + 2, accent, false);

		// Navigation
		int ny = py + 40;
		ny = navItem(g, px, ny, side, "Modules", tab == Tab.MODULES, mouseX, mouseY, () -> {
			tab = Tab.MODULES;
			scroll = 0;
		});
		ny = navItem(g, px, ny, side, "Settings", tab == Tab.SETTINGS, mouseX, mouseY, () -> {
			tab = Tab.SETTINGS;
			scroll = 0;
			searchFocused = false;
		});
		ny += 6;
		ny = navItem(g, px, ny, side, "Edit HUD layout", false, mouseX, mouseY,
				() -> this.minecraft.setScreen(new HudEditorScreen(this)));

		int on = 0;
		for (HudModule m : Modules.ALL) {
			if (m.state.enabled) {
				on++;
			}
		}
		String count = on + " / " + Modules.ALL.size() + " on";
		g.text(this.font, count, px + 12, py + ph - 34, MUTED, false);
		button(g, px + 10, py + ph - 22, side - 20, 14, "Done", true, mouseX, mouseY, this::onClose);

		int cx = px + side + 12;
		int cw = pw - side - 24;
		if (tab == Tab.MODULES) {
			drawModules(g, cx, py + 10, cw, ph - 20, mouseX, mouseY, delta);
		} else {
			drawSettings(g, cx, py + 10, cw, ph - 20, mouseX, mouseY);
		}
	}

	// ---- Modules tab ----

	private void drawModules(GuiGraphicsExtractor g, int x, int y, int w, int h, int mouseX, int mouseY, float delta) {
		GargConfig cfg = GargConfig.get();

		// Category chips
		int cx = x;
		for (String c : CATEGORIES) {
			int cw = this.font.width(c) + 12;
			boolean active = c.equals(category);
			boolean hover = inside(mouseX, mouseY, cx, y, cw, 14);
			g.fill(cx, y, cx + cw, y + 14, active ? cfg.accentColor : hover ? CARD_HOVER : CARD);
			g.text(this.font, c, cx + 6, y + 3, active ? 0xFF0C0D11 : TEXT, false);
			String chosen = c;
			hits.add(new Hit(cx, y, cw, 14, () -> {
				category = chosen;
				scroll = 0;
			}));
			cx += cw + 4;
		}

		// Search box
		int sw = Math.max(70, Math.min(120, x + w - cx - 4));
		int sx = x + w - sw;
		g.fill(sx, y, sx + sw, y + 14, searchFocused ? CARD_HOVER : CARD);
		g.outline(sx, y, sw, 14, searchFocused ? cfg.accentColor : LINE);
		boolean caret = searchFocused && (System.currentTimeMillis() / 500) % 2 == 0;
		String shown = search.isEmpty() && !searchFocused ? "Search…" : search + (caret ? "_" : "");
		shown = this.font.plainSubstrByWidth(shown, sw - 8);
		g.text(this.font, shown, sx + 4, y + 3, search.isEmpty() && !searchFocused ? MUTED : TEXT, false);
		hits.add(new Hit(sx, y, sw, 14, () -> searchFocused = true));

		// Module cards
		List<HudModule> shownMods = new ArrayList<>();
		String q = search.toLowerCase(Locale.ROOT).trim();
		for (HudModule m : Modules.ALL) {
			if (!category.equals("All") && !category.equals(m.category())) {
				continue;
			}
			if (!q.isEmpty() && !m.name.toLowerCase(Locale.ROOT).contains(q)
					&& !m.description().toLowerCase(Locale.ROOT).contains(q)) {
				continue;
			}
			shownMods.add(m);
		}

		listX = x;
		listY = y + 22;
		listW = w;
		listH = h - 22;
		int cols = w >= 300 ? 2 : 1;
		int gap = 6;
		int cardW = (w - gap * (cols - 1)) / cols;
		int cardH = 36;
		int rows = (shownMods.size() + cols - 1) / cols;
		int contentH = rows * (cardH + gap) - gap;
		maxScroll = Math.max(0, contentH - listH);
		scroll = Math.max(0, Math.min(scroll, maxScroll));

		if (shownMods.isEmpty()) {
			g.text(this.font, "No modules match.", listX, listY + 4, MUTED, false);
			return;
		}

		g.enableScissor(listX, listY, listX + listW, listY + listH);
		for (int i = 0; i < shownMods.size(); i++) {
			HudModule m = shownMods.get(i);
			int col = i % cols;
			int row = i / cols;
			int bx = listX + col * (cardW + gap);
			int by = listY + row * (cardH + gap) - (int) scroll;
			if (by + cardH < listY || by > listY + listH) {
				continue;
			}
			boolean visibleHover = inside(mouseX, mouseY, listX, listY, listW, listH);
			boolean hover = visibleHover && inside(mouseX, mouseY, bx, by, cardW, cardH);
			g.fill(bx, by, bx + cardW, by + cardH, hover ? CARD_HOVER : CARD);
			if (m.state.enabled) {
				g.fill(bx, by, bx + 2, by + cardH, cfg.accentColor);
			}
			int textW = cardW - 44;
			g.text(this.font, this.font.plainSubstrByWidth(m.name, textW), bx + 9, by + 7, TEXT, false);
			String desc = m.description().isEmpty() ? m.category() : m.description();
			g.text(this.font, this.font.plainSubstrByWidth(desc, textW), bx + 9, by + 20, MUTED, false);
			toggle(g, bx + cardW - 30, by + (cardH - 10) / 2, m.id, m.state.enabled, delta);

			// Only clickable where the card is inside the visible list.
			int top = Math.max(by, listY);
			int bottom = Math.min(by + cardH, listY + listH);
			if (bottom > top) {
				hits.add(new Hit(bx, top, cardW, bottom - top, () -> {
					m.state.enabled = !m.state.enabled;
					GargConfig.get().save();
				}));
			}
		}
		g.disableScissor();

		// Scrollbar
		if (maxScroll > 0) {
			int trackX = listX + listW + 4;
			int thumbH = Math.max(16, listH * listH / (contentH));
			int thumbY = listY + (int) ((listH - thumbH) * (scroll / maxScroll));
			g.fill(trackX, listY, trackX + 2, listY + listH, LINE);
			g.fill(trackX, thumbY, trackX + 2, thumbY + thumbH, cfg.accentColor);
		}
	}

	// ---- Settings tab ----

	private void drawSettings(GuiGraphicsExtractor g, int x, int y, int w, int h, int mouseX, int mouseY) {
		GargConfig cfg = GargConfig.get();
		g.text(this.font, "Settings", x, y + 2, TEXT, false);
		int ry = y + 20;

		ry = section(g, x, ry, w, "Gameplay");
		ry = switchRow(g, x, ry, w, "Toggle sprint", "Press V to keep sprinting", cfg.toggleSprint, mouseX, mouseY, () -> {
			cfg.toggleSprint = !cfg.toggleSprint;
			if (!cfg.toggleSprint) {
				cfg.sprintToggled = false;
			}
		});
		ry = switchRow(g, x, ry, w, "Smooth zoom", "Cinematic camera while zooming (C)", cfg.smoothZoom, mouseX, mouseY,
				() -> cfg.smoothZoom = !cfg.smoothZoom);
		ry = cycleRow(g, x, ry, w, "Zoom FOV", cfg.zoomFov + "°", mouseX, mouseY,
				() -> cfg.zoomFov = Math.max(30, cfg.zoomFov - 5),
				() -> cfg.zoomFov = Math.min(70, cfg.zoomFov + 5));

		ry = section(g, x, ry + 4, w, "Look");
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

		ry = section(g, x, ry + 4, w, "Layout");
		boolean armed = System.currentTimeMillis() - resetArmedAt < 3000;
		button(g, x, ry, 130, 16, armed ? "Click again to reset" : "Reset HUD layout", !armed, mouseX, mouseY, () -> {
			if (System.currentTimeMillis() - resetArmedAt < 3000) {
				Modules.resetLayout();
				resetArmedAt = 0;
			} else {
				resetArmedAt = System.currentTimeMillis();
			}
		});
		button(g, x + 136, ry, 120, 16, "Edit HUD layout", true, mouseX, mouseY,
				() -> this.minecraft.setScreen(new HudEditorScreen(this)));
	}

	private static void setBackground(int alpha) {
		GargConfig cfg = GargConfig.get();
		cfg.background = alpha > 0;
		if (alpha > 0) {
			cfg.backgroundColor = (alpha << 24) | (cfg.backgroundColor & 0x00FFFFFF);
		}
	}

	private int section(GuiGraphicsExtractor g, int x, int y, int w, String title) {
		g.text(this.font, title.toUpperCase(Locale.ROOT), x, y, GargConfig.get().accentColor, false);
		g.fill(x + this.font.width(title.toUpperCase(Locale.ROOT)) + 6, y + 4, x + w, y + 5, LINE);
		return y + 13;
	}

	private int switchRow(GuiGraphicsExtractor g, int x, int y, int w, String label, String hint, boolean value,
			int mouseX, int mouseY, Runnable action) {
		boolean hover = inside(mouseX, mouseY, x, y, w, 20);
		if (hover) {
			g.fill(x - 4, y, x + w, y + 20, CARD);
		}
		g.text(this.font, label, x, y + 6, TEXT, false);
		int hx = x + this.font.width(label) + 8;
		g.text(this.font, this.font.plainSubstrByWidth(hint, Math.max(0, w - (hx - x) - 40)), hx, y + 6, MUTED, false);
		toggle(g, x + w - 28, y + 5, "setting:" + label, value, 1f);
		hits.add(new Hit(x - 4, y, w + 4, 20, () -> {
			action.run();
			GargConfig.get().save();
		}));
		return y + 22;
	}

	private int cycleRow(GuiGraphicsExtractor g, int x, int y, int w, String label, String value,
			int mouseX, int mouseY, Runnable prev, Runnable next) {
		if (inside(mouseX, mouseY, x, y, w, 20)) {
			g.fill(x - 4, y, x + w, y + 20, CARD);
		}
		g.text(this.font, label, x, y + 6, TEXT, false);
		int boxW = 92;
		int bx = x + w - boxW;
		button(g, bx, y + 3, 14, 14, "<", true, mouseX, mouseY, () -> {
			prev.run();
			GargConfig.get().save();
		});
		button(g, bx + boxW - 14, y + 3, 14, 14, ">", true, mouseX, mouseY, () -> {
			next.run();
			GargConfig.get().save();
		});
		g.centeredText(this.font, value, bx + boxW / 2, y + 6, TEXT);
		return y + 22;
	}

	// ---- small widgets ----

	private int navItem(GuiGraphicsExtractor g, int px, int y, int side, String label, boolean active,
			int mouseX, int mouseY, Runnable action) {
		boolean hover = inside(mouseX, mouseY, px + 6, y, side - 12, 18);
		if (active || hover) {
			g.fill(px + 6, y, px + side - 6, y + 18, active ? CARD_HOVER : CARD);
		}
		if (active) {
			g.fill(px + 6, y + 3, px + 8, y + 15, GargConfig.get().accentColor);
		}
		g.text(this.font, label, px + 14, y + 5, active ? TEXT : MUTED, false);
		hits.add(new Hit(px + 6, y, side - 12, 18, action));
		return y + 20;
	}

	private void button(GuiGraphicsExtractor g, int x, int y, int w, int h, String label, boolean normal,
			int mouseX, int mouseY, Runnable action) {
		boolean hover = inside(mouseX, mouseY, x, y, w, h);
		int bg = !normal ? 0xFF8A2B2B : hover ? CARD_HOVER : CARD;
		g.fill(x, y, x + w, y + h, bg);
		g.outline(x, y, w, h, hover ? GargConfig.get().accentColor : LINE);
		g.centeredText(this.font, label, x + w / 2, y + (h - 8) / 2, TEXT);
		hits.add(new Hit(x, y, w, h, action));
	}

	/** A small pill switch whose knob slides. */
	private void toggle(GuiGraphicsExtractor g, int x, int y, String key, boolean on, float delta) {
		float target = on ? 1f : 0f;
		float pos = knobs.getOrDefault(key, target);
		pos += (target - pos) * Math.min(1f, 0.35f * Math.max(1f, delta));
		if (Math.abs(target - pos) < 0.01f) {
			pos = target;
		}
		knobs.put(key, pos);
		int w = 20;
		int h = 10;
		g.fill(x, y, x + w, y + h, mix(OFF, GargConfig.get().accentColor, pos));
		int kx = x + 1 + (int) ((w - h) * pos);
		g.fill(kx, y + 1, kx + h - 2, y + h - 1, 0xFFFFFFFF);
	}

	// ---- input ----

	@Override
	public boolean mouseClicked(MouseButtonEvent event, boolean doubleClick) {
		if (event.button() == 0) {
			// Clicking anywhere leaves the search box; clicking the box itself focuses it again.
			searchFocused = false;
			// Last added is drawn on top.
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
		if (tab == Tab.MODULES && inside(mouseX, mouseY, listX, listY, listW + 8, listH)) {
			scroll = Math.max(0, Math.min(maxScroll, scroll - scrollY * 18));
			return true;
		}
		return super.mouseScrolled(mouseX, mouseY, scrollX, scrollY);
	}

	@Override
	public boolean keyPressed(KeyEvent event) {
		if (searchFocused) {
			int key = event.key();
			if (key == 259) { // backspace
				if (!search.isEmpty()) {
					search = search.substring(0, search.length() - 1);
					scroll = 0;
				}
				return true;
			}
			if (key == 256 || key == 257) { // escape / enter: leave the search box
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

	// ---- helpers ----

	private static boolean inside(double mx, double my, int x, int y, int w, int h) {
		return mx >= x && my >= y && mx < x + w && my < y + h;
	}

	private static int indexOf(int[] values, int v) {
		for (int i = 0; i < values.length; i++) {
			if (values[i] == v) {
				return i;
			}
		}
		// Closest match, so colors set in older versions still show a name.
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

	private static int scaleAlpha(int argb, float f) {
		int a = (int) ((argb >>> 24) * f);
		return (a << 24) | (argb & 0x00FFFFFF);
	}

	private static int mix(int a, int b, float t) {
		int ar = (a >> 16) & 0xFF;
		int ag = (a >> 8) & 0xFF;
		int ab = a & 0xFF;
		int br = (b >> 16) & 0xFF;
		int bg = (b >> 8) & 0xFF;
		int bb = b & 0xFF;
		int r = (int) (ar + (br - ar) * t);
		int gg = (int) (ag + (bg - ag) * t);
		int bl = (int) (ab + (bb - ab) * t);
		return 0xFF000000 | (r << 16) | (gg << 8) | bl;
	}
}
