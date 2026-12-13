package dev.gargclient.module;

import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphicsExtractor;

import dev.gargclient.GargConfig;

/** One draggable thing on the HUD. Positions are in GUI-scaled pixels from the top-left. */
public abstract class HudModule {
	public static final int PAD = 3;

	public final String id;
	public final String name;
	public final GargConfig.ModuleState state;

	protected HudModule(String id, String name, boolean enabledByDefault, int defaultX, int defaultY) {
		this.id = id;
		this.name = name;
		this.state = GargConfig.get().module(id, enabledByDefault, defaultX, defaultY);
	}

	public abstract int width(Minecraft mc);

	public abstract int height(Minecraft mc);

	/** Draw at (x, y). In the editor, modules with nothing to show draw a preview instead. */
	public abstract void draw(GuiGraphicsExtractor g, Minecraft mc, int x, int y, boolean editing);

	/** Group shown in the Right Shift menu: Combat, Player, World or Info. */
	public String category() {
		return "Info";
	}

	/** One line about what the module shows, for the Right Shift menu. */
	public String description() {
		return "";
	}

	/** Whether there is anything to show right now (e.g. potions only with effects). */
	public boolean hasContent(Minecraft mc) {
		return true;
	}

	/** Keep the module fully on screen when the window shrinks. */
	public int clampedX(Minecraft mc) {
		int max = mc.getWindow().getGuiScaledWidth() - width(mc);
		return Math.max(0, Math.min(state.x, Math.max(0, max)));
	}

	public int clampedY(Minecraft mc) {
		int max = mc.getWindow().getGuiScaledHeight() - height(mc);
		return Math.max(0, Math.min(state.y, Math.max(0, max)));
	}

	// ---- drawing helpers ----

	protected static void box(GuiGraphicsExtractor g, int x, int y, int w, int h) {
		GargConfig cfg = GargConfig.get();
		if (cfg.background) {
			g.fill(x, y, x + w, y + h, cfg.backgroundColor);
		}
	}

	protected static void text(GuiGraphicsExtractor g, Font font, String s, int x, int y, int color) {
		g.text(font, s, x, y, color, GargConfig.get().textShadow);
	}
}
