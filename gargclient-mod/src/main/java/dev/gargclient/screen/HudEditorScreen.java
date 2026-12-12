package dev.gargclient.screen;

import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.components.Button;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.input.MouseButtonEvent;
import net.minecraft.network.chat.Component;

import dev.gargclient.CpsTracker;
import dev.gargclient.GargConfig;
import dev.gargclient.module.HudModule;
import dev.gargclient.module.Modules;

/**
 * Drag modules to move them, right-click to turn them on/off.
 * Opened with Right Shift (rebindable in Controls).
 */
public final class HudEditorScreen extends Screen {
	private HudModule dragging;
	private int grabX;
	private int grabY;

	public HudEditorScreen() {
		super(Component.translatable("gargclient.editor.title"));
	}

	@Override
	protected void init() {
		GargConfig cfg = GargConfig.get();
		int w = 110;
		int gap = 4;
		int total = w * 4 + gap * 3;
		int x = (this.width - total) / 2;
		int y = this.height - 28;

		this.addRenderableWidget(Button.builder(sprintLabel(), b -> {
			cfg.toggleSprint = !cfg.toggleSprint;
			if (!cfg.toggleSprint) {
				cfg.sprintToggled = false;
			}
			b.setMessage(sprintLabel());
		}).bounds(x, y, w, 20).build());

		this.addRenderableWidget(Button.builder(backgroundLabel(), b -> {
			cfg.background = !cfg.background;
			b.setMessage(backgroundLabel());
		}).bounds(x + (w + gap), y, w, 20).build());

		this.addRenderableWidget(Button.builder(Component.literal("Reset layout"), b -> Modules.resetLayout())
				.bounds(x + (w + gap) * 2, y, w, 20).build());

		this.addRenderableWidget(Button.builder(Component.literal("Done"), b -> this.onClose())
				.bounds(x + (w + gap) * 3, y, w, 20).build());
	}

	private static Component sprintLabel() {
		return Component.literal("Toggle sprint: " + (GargConfig.get().toggleSprint ? "ON" : "OFF"));
	}

	private static Component backgroundLabel() {
		return Component.literal("Backgrounds: " + (GargConfig.get().background ? "ON" : "OFF"));
	}

	@Override
	public void extractRenderState(GuiGraphicsExtractor graphics, int mouseX, int mouseY, float delta) {
		super.extractRenderState(graphics, mouseX, mouseY, delta);
		CpsTracker.sample(this.minecraft);

		if (dragging != null) {
			dragging.state.x = mouseX - grabX;
			dragging.state.y = mouseY - grabY;
		}

		for (HudModule m : Modules.ALL) {
			int x = m.clampedX(this.minecraft);
			int y = m.clampedY(this.minecraft);
			int w = m.width(this.minecraft);
			int h = m.height(this.minecraft);
			m.draw(graphics, this.minecraft, x, y, true);
			boolean hover = inside(m, mouseX, mouseY);
			int outline = !m.state.enabled ? 0xFFAA3333 : (hover || m == dragging ? 0xFFFFFFFF : 0x80FFFFFF);
			graphics.outline(x - 1, y - 1, w + 2, h + 2, outline);
			if (!m.state.enabled) {
				graphics.fill(x, y, x + w, y + h, 0x90300000);
				graphics.text(this.font, m.name + " (off)", x + 2, y + 2, 0xFFFF8080, true);
			}
		}

		String help = "Drag to move · Right-click to turn on/off · Esc to save";
		graphics.text(this.font, help, (this.width - this.font.width(help)) / 2, this.height - 42, 0xFFDDDDDD, true);
	}

	private boolean inside(HudModule m, double mx, double my) {
		int x = m.clampedX(this.minecraft);
		int y = m.clampedY(this.minecraft);
		return mx >= x && my >= y && mx < x + m.width(this.minecraft) && my < y + m.height(this.minecraft);
	}

	private HudModule moduleAt(double mx, double my) {
		// Topmost (last drawn) first.
		for (int i = Modules.ALL.size() - 1; i >= 0; i--) {
			HudModule m = Modules.ALL.get(i);
			if (inside(m, mx, my)) {
				return m;
			}
		}
		return null;
	}

	@Override
	public boolean mouseClicked(MouseButtonEvent event, boolean doubleClick) {
		if (super.mouseClicked(event, doubleClick)) {
			return true; // a button handled it
		}
		HudModule m = moduleAt(event.x(), event.y());
		if (m == null) {
			return false;
		}
		if (event.button() == 1) {
			m.state.enabled = !m.state.enabled;
			return true;
		}
		if (event.button() == 0) {
			// Store clamped position so dragging starts where the module is drawn.
			m.state.x = m.clampedX(this.minecraft);
			m.state.y = m.clampedY(this.minecraft);
			dragging = m;
			grabX = (int) event.x() - m.state.x;
			grabY = (int) event.y() - m.state.y;
			return true;
		}
		return false;
	}

	@Override
	public boolean mouseReleased(MouseButtonEvent event) {
		if (dragging != null) {
			dragging.state.x = dragging.clampedX(this.minecraft);
			dragging.state.y = dragging.clampedY(this.minecraft);
			dragging = null;
			return true;
		}
		return super.mouseReleased(event);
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
}
