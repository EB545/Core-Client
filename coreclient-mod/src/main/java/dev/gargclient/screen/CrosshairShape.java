package dev.gargclient.screen;

/** Draws the custom crosshair with plain rectangles, so the HUD and the menu preview share one shape. */
public final class CrosshairShape {
	public static final String[] STYLES = {"Cross", "T", "Circle", "Dot"};
	public static final int CROSS = 0;
	public static final int T = 1;
	public static final int CIRCLE = 2;
	public static final int DOT = 3;

	/** Something that fills rectangles: GuiGraphicsExtractor in game, the menu's canvas in the preview. */
	public interface Fill {
		void fill(int x1, int y1, int x2, int y2, int color);
	}

	public record Settings(int style, int size, int gap, int thickness, int color, boolean outline, boolean dot) {
	}

	private static final int OUTLINE = 0xC0000000;

	private CrosshairShape() {
	}

	/** Draws centred on (cx, cy). */
	public static void draw(Fill f, int cx, int cy, Settings s) {
		int t = Math.max(1, s.thickness());
		int len = Math.max(1, s.size());
		int gap = Math.max(0, s.gap());
		// Rectangles centred on the middle pixel, so an odd thickness lines up exactly.
		int lo = -(t / 2);
		int hi = lo + t;
		if (s.outline()) {
			shape(f, cx, cy, s, t, len, gap, lo, hi, 1, OUTLINE);
		}
		shape(f, cx, cy, s, t, len, gap, lo, hi, 0, s.color());
	}

	private static void shape(Fill f, int cx, int cy, Settings s, int t, int len, int gap, int lo, int hi, int grow, int color) {
		switch (s.style()) {
			case CIRCLE -> ring(f, cx, cy, len + gap, t, grow, color);
			case DOT -> rect(f, cx + lo - 1, cy + lo - 1, cx + hi + 1, cy + hi + 1, grow, color);
			default -> {
				int near = gap + 1;
				int far = gap + 1 + len;
				rect(f, cx - far, cy + lo, cx - near + 1, cy + hi, grow, color); // left
				rect(f, cx + near, cy + lo, cx + far + 1, cy + hi, grow, color); // right
				rect(f, cx + lo, cy + near, cx + hi, cy + far + 1, grow, color); // bottom
				if (s.style() != T) {
					rect(f, cx + lo, cy - far, cx + hi, cy - near + 1, grow, color); // top
				}
			}
		}
		if (s.dot() && s.style() != DOT) {
			rect(f, cx + lo, cy + lo, cx + hi, cy + hi, grow, color);
		}
	}

	private static void rect(Fill f, int x1, int y1, int x2, int y2, int grow, int color) {
		f.fill(x1 - grow, y1 - grow, x2 + grow, y2 + grow, color);
	}

	/** A ring drawn one row at a time. */
	private static void ring(Fill f, int cx, int cy, int radius, int t, int grow, int color) {
		double outer = radius + 0.5 + grow;
		double inner = Math.max(0, radius + 0.5 - t - grow);
		int r = (int) Math.ceil(outer);
		for (int dy = -r; dy <= r; dy++) {
			int start = Integer.MIN_VALUE;
			for (int dx = -r; dx <= r + 1; dx++) {
				double d = Math.sqrt(dx * dx + dy * dy);
				boolean in = dx <= r && d <= outer && d >= inner;
				if (in && start == Integer.MIN_VALUE) {
					start = dx;
				} else if (!in && start != Integer.MIN_VALUE) {
					f.fill(cx + start, cy + dy, cx + dx, cy + dy + 1, color);
					start = Integer.MIN_VALUE;
				}
			}
		}
	}
}
