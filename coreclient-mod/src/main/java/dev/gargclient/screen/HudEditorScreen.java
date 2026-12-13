package dev.gargclient.screen;

import java.util.ArrayList;
import java.util.List;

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
 * HUD layout editor: drag modules to move them (they snap to screen edges, the center and other modules),
 * right-click to turn them on/off. Opened from the Right Shift menu.
 */
public final class HudEditorScreen extends Screen {
	/** How close (in GUI pixels) an edge must be before it snaps. */
	private static final int SNAP = 4;

	private final Screen parent;
	private HudModule dragging;
	private int grabX;
	private int grabY;
	private Integer guideX;
	private Integer guideY;

	public HudEditorScreen() {
		this(null);
	}

	/** @param parent screen to go back to (the Right Shift menu), or null to just close. */
	public HudEditorScreen(Screen parent) {
		super(Component.translatable("coreclient.editor.title"));
		this.parent = parent;
	}

	@Override
	protected void init() {
		int w = 110;
		int gap = 4;
		int total = w * 3 + gap * 2;
		int x = (this.width - total) / 2;
		int y = this.height - 28;

		this.addRenderableWidget(Button.builder(Component.literal("Back to menu"), b -> back())
				.bounds(x, y, w, 20).build());
		this.addRenderableWidget(Button.builder(Component.literal("Reset layout"), b -> Modules.resetLayout())
				.bounds(x + (w + gap), y, w, 20).build());
		this.addRenderableWidget(Button.builder(Component.literal("Done"), b -> {
			GargConfig.get().save();
			super.onClose();
		}).bounds(x + (w + gap) * 2, y, w, 20).build());
	}

	private void back() {
		GargConfig.get().save();
		if (parent != null) {
			this.minecraft.setScreen(parent);
		} else {
			super.onClose();
		}
	}

	@Override
	public void extractRenderState(GuiGraphicsExtractor graphics, int mouseX, int mouseY, float delta) {
		super.extractRenderState(graphics, mouseX, mouseY, delta);
		CpsTracker.sample(this.minecraft);
		int accent = GargConfig.get().accentColor;

		if (dragging != null) {
			dragging.state.x = mouseX - grabX;
			dragging.state.y = mouseY - grabY;
			snap(dragging);
			int guide = (accent & 0x00FFFFFF) | 0xA0000000;
			if (guideX != null) {
				graphics.fill(guideX, 0, guideX + 1, this.height, guide);
			}
			if (guideY != null) {
				graphics.fill(0, guideY, this.width, guideY + 1, guide);
			}
		}

		for (HudModule m : Modules.ALL) {
			int x = m.clampedX(this.minecraft);
			int y = m.clampedY(this.minecraft);
			int w = m.width(this.minecraft);
			int h = m.height(this.minecraft);
			m.draw(graphics, this.minecraft, x, y, true);
			boolean hover = inside(m, mouseX, mouseY);
			int outline = !m.state.enabled ? 0xFFAA3333 : (m == dragging ? accent : hover ? 0xFFFFFFFF : 0x80FFFFFF);
			graphics.outline(x - 1, y - 1, w + 2, h + 2, outline);
			if (!m.state.enabled) {
				graphics.fill(x, y, x + w, y + h, 0x90300000);
				graphics.text(this.font, m.name + " (off)", x + 2, y + 2, 0xFFFF8080, true);
			}
		}

		String help = "Drag to move (snaps to edges) · Right-click to turn on/off · Esc to go back";
		graphics.text(this.font, help, (this.width - this.font.width(help)) / 2, this.height - 42, 0xFFDDDDDD, true);
	}

	/** Snap the dragged module to screen edges, the screen center and other modules' edges. */
	private void snap(HudModule m) {
		guideX = null;
		guideY = null;
		int w = m.width(this.minecraft);
		int h = m.height(this.minecraft);

		List<Integer> xs = new ArrayList<>(List.of(0, this.width / 2, this.width));
		List<Integer> ys = new ArrayList<>(List.of(0, this.height / 2, this.height));
		for (HudModule o : Modules.ALL) {
			if (o == m || !o.state.enabled) {
				continue;
			}
			int ox = o.clampedX(this.minecraft);
			int oy = o.clampedY(this.minecraft);
			xs.add(ox);
			xs.add(ox + o.width(this.minecraft));
			ys.add(oy);
			ys.add(oy + o.height(this.minecraft));
		}

		int[] sx = snapAxis(m.state.x, w, xs);
		if (sx != null) {
			m.state.x = sx[1];
			guideX = sx[0];
		}
		int[] sy = snapAxis(m.state.y, h, ys);
		if (sy != null) {
			m.state.y = sy[1];
			guideY = sy[0];
		}
	}

	/**
	 * Tries the start, center and end of a module (position {@code pos}, length {@code size}) against each line.
	 * Returns {line, new position} for the first match, or null.
	 */
	private static int[] snapAxis(int pos, int size, List<Integer> lines) {
		int[] offsets = {0, size / 2, size};
		for (int line : lines) {
			for (int off : offsets) {
				if (Math.abs(pos + off - line) <= SNAP) {
					return new int[] {line, line - off};
				}
			}
		}
		return null;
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
			guideX = null;
			guideY = null;
			return true;
		}
		return super.mouseReleased(event);
	}

	@Override
	public void onClose() {
		back();
	}

	@Override
	public boolean isPauseScreen() {
		return false;
	}
}
