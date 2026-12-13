package dev.gargclient.module;

import net.minecraft.client.KeyMapping;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphicsExtractor;

import dev.gargclient.CpsTracker;
import dev.gargclient.GargConfig;

/** W/A/S/D, mouse buttons with CPS, and the space bar. */
public final class KeystrokesModule extends HudModule {
	private static final int KEY = 22;
	private static final int GAP = 2;
	private static final int WIDTH = KEY * 3 + GAP * 2;
	private static final int SPACE_H = 10;

	KeystrokesModule() {
		super("keystrokes", "Keystrokes", true, 4, 112);
	}

	@Override
	public String category() {
		return "Combat";
	}

	@Override
	public String description() {
		return "WASD, mouse buttons and space";
	}

	@Override
	public int width(Minecraft mc) {
		return WIDTH;
	}

	@Override
	public int height(Minecraft mc) {
		return KEY * 3 + GAP * 3 + SPACE_H;
	}

	@Override
	public void draw(GuiGraphicsExtractor g, Minecraft mc, int x, int y, boolean editing) {
		var o = mc.options;
		Font font = mc.font;
		// Row 1: W
		key(g, font, x + KEY + GAP, y, KEY, KEY, label(o.keyUp, "W"), o.keyUp.isDown());
		// Row 2: A S D
		int r2 = y + KEY + GAP;
		key(g, font, x, r2, KEY, KEY, label(o.keyLeft, "A"), o.keyLeft.isDown());
		key(g, font, x + KEY + GAP, r2, KEY, KEY, label(o.keyDown, "S"), o.keyDown.isDown());
		key(g, font, x + (KEY + GAP) * 2, r2, KEY, KEY, label(o.keyRight, "D"), o.keyRight.isDown());
		// Row 3: mouse buttons (half width each)
		int r3 = r2 + KEY + GAP;
		int half = (WIDTH - GAP) / 2;
		mouse(g, font, x, r3, half, "LMB", CpsTracker.left(), o.keyAttack.isDown());
		mouse(g, font, x + half + GAP, r3, WIDTH - half - GAP, "RMB", CpsTracker.right(), o.keyUse.isDown());
		// Row 4: space bar
		int r4 = r3 + KEY + GAP;
		boolean jump = o.keyJump.isDown();
		g.fill(x, r4, x + WIDTH, r4 + SPACE_H, jump ? 0xC0FFFFFF : GargConfig.get().backgroundColor);
		int barW = WIDTH / 2;
		int barX = x + (WIDTH - barW) / 2;
		int barY = r4 + SPACE_H / 2;
		g.fill(barX, barY, barX + barW, barY + 1, jump ? 0xFF000000 : GargConfig.get().textColor);
	}

	private static String label(KeyMapping k, String fallback) {
		String s = k.getTranslatedKeyMessage().getString();
		return s.isEmpty() || s.length() > 3 ? fallback : s.toUpperCase();
	}

	private static void key(GuiGraphicsExtractor g, Font font, int x, int y, int w, int h, String label, boolean down) {
		g.fill(x, y, x + w, y + h, down ? 0xC0FFFFFF : GargConfig.get().backgroundColor);
		int color = down ? 0xFF000000 : GargConfig.get().textColor;
		int tx = x + (w - font.width(label)) / 2;
		int ty = y + (h - font.lineHeight) / 2 + 1;
		g.text(font, label, tx, ty, color, !down && GargConfig.get().textShadow);
	}

	private static void mouse(GuiGraphicsExtractor g, Font font, int x, int y, int w, String label, int cps, boolean down) {
		g.fill(x, y, x + w, y + KEY, down ? 0xC0FFFFFF : GargConfig.get().backgroundColor);
		int color = down ? 0xFF000000 : GargConfig.get().textColor;
		boolean shadow = !down && GargConfig.get().textShadow;
		g.text(font, label, x + (w - font.width(label)) / 2, y + 3, color, shadow);
		String c = cps + " CPS";
		g.text(font, c, x + (w - font.width(c)) / 2, y + 3 + font.lineHeight, color, shadow);
	}
}
