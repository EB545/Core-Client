package dev.gargclient.module;

import java.util.List;

import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.renderer.RenderPipelines;
import net.minecraft.resources.Identifier;
import net.minecraft.world.item.ItemStack;

import dev.gargclient.GargConfig;

/**
 * A HUD module made of rows: an icon followed by text. The icon is either an item (drawn like in the hotbar)
 * or one of the game's own GUI sprites (hearts, food, effect icons).
 */
public abstract class IconRowsModule extends HudModule {
	/** Hearts and food are 9 px sprites. */
	protected static final Identifier HEART = Identifier.withDefaultNamespace("hud/heart/full");
	protected static final Identifier HEART_ABSORB = Identifier.withDefaultNamespace("hud/heart/absorbing_full");
	protected static final Identifier FOOD = Identifier.withDefaultNamespace("hud/food_full");
	protected static final Identifier ARMOR = Identifier.withDefaultNamespace("hud/armor_full");

	/** One row. Exactly one of {@code item} and {@code sprite} is used; {@code color} 0 means the HUD text color. */
	public record Row(ItemStack item, Identifier sprite, int spriteSize, String text, int color) {
		public static Row item(ItemStack item, String text, int color) {
			return new Row(item, null, 0, text, color);
		}

		public static Row sprite(Identifier sprite, int size, String text, int color) {
			return new Row(null, sprite, size, text, color);
		}
	}

	private static final int GAP = 3;

	protected IconRowsModule(String id, String name, boolean enabledByDefault, int defaultX, int defaultY) {
		super(id, name, enabledByDefault, defaultX, defaultY);
	}

	/** Rows to show right now. When {@code editing} and there is nothing real to show, return sample rows. */
	protected abstract List<Row> rows(Minecraft mc, boolean editing);

	private List<Row> shown(Minecraft mc) {
		List<Row> r = rows(mc, false);
		return r.isEmpty() ? rows(mc, true) : r;
	}

	private static int iconSize(Row r) {
		return r.item() != null ? 16 : r.spriteSize();
	}

	private static int rowHeight(List<Row> rows) {
		int h = 9;
		for (Row r : rows) {
			h = Math.max(h, iconSize(r));
		}
		return h + 1;
	}

	private static int iconColumn(List<Row> rows) {
		int w = 0;
		for (Row r : rows) {
			w = Math.max(w, iconSize(r));
		}
		return w;
	}

	@Override
	public boolean hasContent(Minecraft mc) {
		return !rows(mc, false).isEmpty();
	}

	@Override
	public int width(Minecraft mc) {
		List<Row> rows = shown(mc);
		int text = 0;
		for (Row r : rows) {
			text = Math.max(text, mc.font.width(r.text()));
		}
		return PAD * 2 + iconColumn(rows) + GAP + text;
	}

	@Override
	public int height(Minecraft mc) {
		List<Row> rows = shown(mc);
		return PAD * 2 + Math.max(1, rows.size()) * rowHeight(rows) - 1;
	}

	@Override
	public void draw(GuiGraphicsExtractor g, Minecraft mc, int x, int y, boolean editing) {
		List<Row> rows = rows(mc, false);
		if (rows.isEmpty()) {
			if (!editing) {
				return;
			}
			rows = rows(mc, true);
		}
		int rowH = rowHeight(rows);
		int iconCol = iconColumn(rows);
		box(g, x, y, PAD * 2 + iconCol + GAP + maxText(mc, rows), PAD * 2 + rows.size() * rowH - 1);
		int ry = y + PAD;
		for (Row r : rows) {
			int size = iconSize(r);
			int ix = x + PAD + (iconCol - size) / 2;
			int iy = ry + (rowH - 1 - size) / 2;
			if (r.item() != null) {
				g.item(r.item(), ix, iy);
			} else if (r.sprite() != null) {
				g.blitSprite(RenderPipelines.GUI_TEXTURED, r.sprite(), ix, iy, size, size);
			}
			int color = r.color() != 0 ? r.color() : GargConfig.get().textColor;
			text(g, mc.font, r.text(), x + PAD + iconCol + GAP, ry + (rowH - 1 - 8) / 2, color);
			ry += rowH;
		}
	}

	private static int maxText(Minecraft mc, List<Row> rows) {
		int w = 0;
		for (Row r : rows) {
			w = Math.max(w, mc.font.width(r.text()));
		}
		return w;
	}

	/** Green when full, yellow at half, red when low. */
	protected static int durabilityColor(ItemStack s) {
		if (!s.isDamageableItem() || s.getMaxDamage() <= 0) {
			return 0;
		}
		float left = 1f - (float) s.getDamageValue() / s.getMaxDamage();
		return MoreModules.healthColor(left);
	}
}
