package dev.gargclient.module;

import java.util.List;

import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphicsExtractor;

import dev.gargclient.GargConfig;

/** A module that shows one or more lines of text in a box. */
public abstract class LinesModule extends HudModule {
	protected LinesModule(String id, String name, boolean on, int x, int y) {
		super(id, name, on, x, y);
	}

	/** Lines to show. When editing and there is no live data, return sample lines. */
	protected abstract List<String> lines(Minecraft mc, boolean editing);

	@Override
	public boolean hasContent(Minecraft mc) {
		return !lines(mc, false).isEmpty();
	}

	@Override
	public int width(Minecraft mc) {
		int w = 0;
		for (String l : lines(mc, true)) {
			w = Math.max(w, mc.font.width(l));
		}
		return w + PAD * 2;
	}

	@Override
	public int height(Minecraft mc) {
		int n = Math.max(1, lines(mc, true).size());
		return n * (mc.font.lineHeight + 1) - 1 + PAD * 2;
	}

	@Override
	public void draw(GuiGraphicsExtractor g, Minecraft mc, int x, int y, boolean editing) {
		List<String> lines = lines(mc, editing);
		if (lines.isEmpty()) {
			return;
		}
		int w = 0;
		for (String l : lines) {
			w = Math.max(w, mc.font.width(l));
		}
		int h = lines.size() * (mc.font.lineHeight + 1) - 1 + PAD * 2;
		box(g, x, y, w + PAD * 2, h);
		int color = GargConfig.get().textColor;
		int ty = y + PAD;
		for (String l : lines) {
			text(g, mc.font, l, x + PAD, ty, color);
			ty += mc.font.lineHeight + 1;
		}
	}
}
