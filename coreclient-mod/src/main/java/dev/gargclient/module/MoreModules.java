package dev.gargclient.module;

import java.util.ArrayList;
import java.util.List;

import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.player.AbstractClientPlayer;
import net.minecraft.client.player.LocalPlayer;
import net.minecraft.client.renderer.RenderPipelines;
import net.minecraft.core.BlockPos;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;

import dev.gargclient.CombatTracker;
import dev.gargclient.GargConfig;

/** Modules added in CoreClient 1.5: target HUD, armor icons, health, world info and more. */
final class MoreModules {
	private MoreModules() {
	}

	static void addTo(List<HudModule> all) {
		all.add(new TargetHud());
		all.add(new ArmorIcons());
		all.add(new Health());
		all.add(new DayTime());
		all.add(new BiomeName());
		all.add(new LightLevel());
		all.add(new SessionTimer());
		all.add(new NearbyPlayers());
		all.add(new Rotation());
	}

	/** Green when full, yellow at half, red when low. */
	static int healthColor(float fraction) {
		fraction = Math.max(0f, Math.min(1f, fraction));
		int r;
		int g;
		if (fraction > 0.5f) {
			r = (int) (255 * (1f - fraction) * 2f);
			g = 255;
		} else {
			r = 255;
			g = (int) (255 * fraction * 2f);
		}
		return 0xFF000000 | (r << 16) | (g << 8) | 0x40;
	}

	// ---------------------------------------------------------------------

	/** Name, health bar and distance of the last thing you hit. */
	static final class TargetHud extends HudModule {
		private static final int W = 124;
		private static final int H = 34;

		TargetHud() {
			super("target", "Target HUD", true, 200, 60);
		}

		@Override
		public String category() {
			return "Combat";
		}

		@Override
		public String description() {
			return "Health of the last player or mob you hit";
		}

		@Override
		public int width(Minecraft mc) {
			return W;
		}

		@Override
		public int height(Minecraft mc) {
			return H;
		}

		@Override
		public boolean hasContent(Minecraft mc) {
			return CombatTracker.target() != null;
		}

		@Override
		public void draw(GuiGraphicsExtractor g, Minecraft mc, int x, int y, boolean editing) {
			LivingEntity t = CombatTracker.target();
			String name;
			float hp;
			float max;
			float absorb;
			double dist;
			if (t != null) {
				name = t.getDisplayName().getString();
				hp = t.getHealth();
				max = Math.max(1f, t.getMaxHealth());
				absorb = t.getAbsorptionAmount();
				dist = mc.player == null ? 0 : mc.player.distanceTo(t);
			} else if (editing) {
				name = "Steve";
				hp = 14f;
				max = 20f;
				absorb = 4f;
				dist = 3.1;
			} else {
				return;
			}
			GargConfig cfg = GargConfig.get();
			box(g, x, y, W, H);
			g.fill(x, y, x + 2, y + H, cfg.accentColor);

			String shown = mc.font.width(name) > W - 10 ? mc.font.plainSubstrByWidth(name, W - 16) + "…" : name;
			text(g, mc.font, shown, x + 6, y + 4, cfg.textColor);

			String hpText = String.format("%.1f", hp) + (absorb > 0 ? " +" + String.format("%.0f", absorb) : "");
			g.blitSprite(RenderPipelines.GUI_TEXTURED, absorb > 0 ? IconRowsModule.HEART_ABSORB : IconRowsModule.HEART,
					x + 6, y + 14, 9, 9);
			text(g, mc.font, hpText, x + 18, y + 15, healthColor(hp / max));
			String d = String.format("%.1fm", dist);
			text(g, mc.font, d, x + W - 4 - mc.font.width(d), y + 15, 0xFFAAAAAA);

			int barX = x + 6;
			int barW = W - 12;
			int barY = y + H - 6;
			g.fill(barX, barY, barX + barW, barY + 3, 0x80000000);
			int fill = (int) (barW * Math.max(0f, Math.min(1f, hp / max)));
			g.fill(barX, barY, barX + fill, barY + 3, healthColor(hp / max));
			if (absorb > 0) {
				int a = (int) (barW * Math.min(1f, absorb / max));
				g.fill(barX, barY - 1, barX + a, barY, 0xFFFFD34D);
			}
		}
	}

	/** Armor and held item as icons, with durability next to each. */
	/** Armor, main hand and offhand side by side like a mini hotbar, with durability under each. */
	static final class ArmorIcons extends HudModule {
		private static final EquipmentSlot[] SLOTS = {
				EquipmentSlot.HEAD, EquipmentSlot.CHEST, EquipmentSlot.LEGS, EquipmentSlot.FEET, EquipmentSlot.MAINHAND, EquipmentSlot.OFFHAND
		};

		ArmorIcons() {
			super("armor_icons", "Armor bar", false, 4, 230);
		}

		@Override
		public String category() {
			return "Player";
		}

		@Override
		public String description() {
			return "Gear in a row with durability under each";
		}

		private static List<ItemStack> stacks(Minecraft mc, boolean editing) {
			List<ItemStack> out = new ArrayList<>();
			if (mc.player != null) {
				for (EquipmentSlot slot : SLOTS) {
					ItemStack s = mc.player.getItemBySlot(slot);
					if (!s.isEmpty()) {
						out.add(s);
					}
				}
			}
			if (out.isEmpty() && editing) {
				out.add(new ItemStack(Items.DIAMOND_HELMET));
				out.add(new ItemStack(Items.DIAMOND_CHESTPLATE));
				out.add(new ItemStack(Items.DIAMOND_LEGGINGS));
				out.add(new ItemStack(Items.DIAMOND_BOOTS));
			}
			return out;
		}

		private static String label(ItemStack s) {
			if (s.isDamageableItem() && s.getMaxDamage() > 0) {
				return Math.round(100f * (s.getMaxDamage() - s.getDamageValue()) / s.getMaxDamage()) + "%";
			}
			return s.getCount() > 1 ? Integer.toString(s.getCount()) : "";
		}

		private static int cell(Minecraft mc) {
			return Math.max(18, mc.font.width("100%") + 2);
		}

		@Override
		public boolean hasContent(Minecraft mc) {
			return !stacks(mc, false).isEmpty();
		}

		@Override
		public int width(Minecraft mc) {
			return PAD * 2 + Math.max(1, stacks(mc, true).size()) * cell(mc);
		}

		@Override
		public int height(Minecraft mc) {
			return PAD * 2 + 16 + 2 + mc.font.lineHeight;
		}

		@Override
		public void draw(GuiGraphicsExtractor g, Minecraft mc, int x, int y, boolean editing) {
			List<ItemStack> stacks = stacks(mc, editing);
			if (stacks.isEmpty()) {
				return;
			}
			int cell = cell(mc);
			box(g, x, y, PAD * 2 + stacks.size() * cell, height(mc));
			int cx = x + PAD;
			for (ItemStack s : stacks) {
				g.item(s, cx + (cell - 16) / 2, y + PAD);
				String l = label(s);
				int color = s.isDamageableItem()
						? healthColor(1f - (float) s.getDamageValue() / Math.max(1, s.getMaxDamage()))
						: GargConfig.get().textColor;
				text(g, mc.font, l, cx + (cell - mc.font.width(l)) / 2, y + PAD + 18, color);
				cx += cell;
			}
		}
	}

	static final class Health extends IconRowsModule {
		Health() {
			super("health", "Health & hunger", false, 4, 260);
		}

		@Override
		public String category() {
			return "Player";
		}

		@Override
		public String description() {
			return "Exact health, food and saturation";
		}

		@Override
		protected List<Row> rows(Minecraft mc, boolean editing) {
			LocalPlayer p = mc.player;
			if (editing) {
				return List.of(Row.sprite(HEART, 9, "18.5 / 20", healthColor(18.5f / 20f)),
						Row.sprite(HEART_ABSORB, 9, "+4", 0xFFFFD34D),
						Row.sprite(FOOD, 9, "20  (5.0 sat)", 0));
			}
			if (p == null) {
				return List.of();
			}
			List<Row> out = new ArrayList<>();
			out.add(Row.sprite(HEART, 9, String.format("%.1f / %.0f", p.getHealth(), p.getMaxHealth()),
					healthColor(p.getHealth() / Math.max(1f, p.getMaxHealth()))));
			if (p.getAbsorptionAmount() > 0) {
				out.add(Row.sprite(HEART_ABSORB, 9, String.format("+%.0f", p.getAbsorptionAmount()), 0xFFFFD34D));
			}
			out.add(Row.sprite(FOOD, 9, p.getFoodData().getFoodLevel()
					+ String.format("  (%.1f sat)", p.getFoodData().getSaturationLevel()), 0));
			return out;
		}
	}

	static final class DayTime extends LinesModule {
		DayTime() {
			super("daytime", "Day & time", false, 200, 52);
		}

		@Override
		public String category() {
			return "World";
		}

		@Override
		public String description() {
			return "In-game day and time";
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			if (mc.level == null) {
				return editing ? List.of("Day 3  14:30") : List.of();
			}
			long t = mc.level.getOverworldClockTime();
			long day = t / 24000L + 1;
			long tod = Math.floorMod(t, 24000L);
			int hours = (int) ((tod / 1000L + 6) % 24);
			int minutes = (int) (tod % 1000L * 60L / 1000L);
			return List.of("Day " + day + "  " + String.format("%02d:%02d", hours, minutes));
		}
	}

	static final class BiomeName extends LinesModule {
		BiomeName() {
			super("biome", "Biome", false, 200, 68);
		}

		@Override
		public String category() {
			return "World";
		}

		@Override
		public String description() {
			return "The biome you are standing in";
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			if (mc.level == null || mc.player == null) {
				return editing ? List.of("Plains") : List.of();
			}
			String id = mc.level.getBiome(mc.player.blockPosition()).getRegisteredName();
			return List.of(pretty(id));
		}

		/** "minecraft:dark_forest" -> "Dark Forest". */
		static String pretty(String id) {
			String path = id.contains(":") ? id.substring(id.indexOf(':') + 1) : id;
			StringBuilder b = new StringBuilder();
			for (String part : path.split("[_/]")) {
				if (part.isEmpty()) {
					continue;
				}
				if (b.length() > 0) {
					b.append(' ');
				}
				b.append(Character.toUpperCase(part.charAt(0))).append(part.substring(1));
			}
			return b.toString();
		}
	}

	static final class LightLevel extends LinesModule {
		LightLevel() {
			super("light", "Light level", false, 200, 84);
		}

		@Override
		public String category() {
			return "World";
		}

		@Override
		public String description() {
			return "Light at your feet (mobs spawn at 0)";
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			if (mc.level == null || mc.player == null) {
				return editing ? List.of("Light 12") : List.of();
			}
			BlockPos pos = mc.player.blockPosition();
			return List.of("Light " + mc.level.getMaxLocalRawBrightness(pos));
		}
	}

	static final class SessionTimer extends LinesModule {
		private static long startedAt;

		SessionTimer() {
			super("session", "Session timer", false, 110, 68);
		}

		@Override
		public String category() {
			return "Info";
		}

		@Override
		public String description() {
			return "How long you have been in this world";
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			if (mc.player == null) {
				startedAt = 0;
				return editing ? List.of("Session 0:12:34") : List.of();
			}
			if (startedAt == 0) {
				startedAt = System.currentTimeMillis();
			}
			long s = (System.currentTimeMillis() - startedAt) / 1000L;
			return List.of(String.format("Session %d:%02d:%02d", s / 3600, s / 60 % 60, s % 60));
		}
	}

	static final class NearbyPlayers extends LinesModule {
		private static final double RANGE = 64;

		NearbyPlayers() {
			super("nearby", "Nearby players", false, 110, 84);
		}

		@Override
		public String category() {
			return "Combat";
		}

		@Override
		public String description() {
			return "Players within 64 blocks and the closest one";
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			if (mc.level == null || mc.player == null) {
				return editing ? List.of("Players near: 3", "Closest: Alex 8.4m") : List.of();
			}
			int count = 0;
			AbstractClientPlayer closest = null;
			double best = Double.MAX_VALUE;
			for (AbstractClientPlayer other : mc.level.players()) {
				if (other == mc.player || other.isSpectator()) {
					continue;
				}
				double d = mc.player.distanceTo(other);
				if (d > RANGE) {
					continue;
				}
				count++;
				if (d < best) {
					best = d;
					closest = other;
				}
			}
			if (closest == null) {
				return List.of("Players near: 0");
			}
			return List.of("Players near: " + count,
					"Closest: " + closest.getName().getString() + String.format(" %.1fm", best));
		}
	}

	static final class Rotation extends LinesModule {
		Rotation() {
			super("rotation", "Yaw & pitch", false, 200, 100);
		}

		@Override
		public String category() {
			return "World";
		}

		@Override
		public String description() {
			return "Exact camera angles";
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			if (mc.player == null) {
				return editing ? List.of("Yaw 90.0  Pitch 12.5") : List.of();
			}
			float yaw = ((mc.player.getYRot() % 360f) + 540f) % 360f - 180f;
			return List.of(String.format("Yaw %.1f  Pitch %.1f", yaw, mc.player.getXRot()));
		}
	}
}
