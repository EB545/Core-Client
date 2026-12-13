package dev.gargclient.module;

import java.util.ArrayList;
import java.util.List;
import java.util.Optional;

import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.player.LocalPlayer;
import net.minecraft.core.BlockPos;
import net.minecraft.core.GlobalPos;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.level.Level;

import dev.gargclient.GargConfig;

/**
 * Quality-of-life and PvP modules added in CoreClient 1.6. All of them only show information the game
 * already gives the player; none of them change what the player can do on a server.
 */
final class ExtraModules {
	private ExtraModules() {
	}

	static void addTo(List<HudModule> all) {
		all.add(new AttackCooldown());
		all.add(new LowHealthWarning());
		all.add(new DurabilityWarning());
		all.add(new InventoryFull());
		all.add(new HeldItemCount());
		all.add(new Experience());
		all.add(new NetherCoords());
		all.add(new DeathPoint());
		all.add(new Weather());
		all.add(new ChunkInfo());
		all.add(new EntityCount());
	}

	/** On for half a second, off for half a second. */
	private static boolean blink() {
		return (System.currentTimeMillis() / 500) % 2 == 0;
	}

	// ---------------------------------------------------------------------
	// PvP

	/** How charged your next hit is, as a bar. Full = a full-damage hit. */
	static final class AttackCooldown extends HudModule {
		private static final int W = 70;
		private static final int H = 15;

		AttackCooldown() {
			super("cooldown", "Attack cooldown", false, 110, 100);
		}

		@Override
		public String category() {
			return "Combat";
		}

		@Override
		public String description() {
			return "How charged your next hit is";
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
		public void draw(GuiGraphicsExtractor g, Minecraft mc, int x, int y, boolean editing) {
			float charge = mc.player == null ? 0.8f : mc.player.getAttackStrengthScale(0f);
			charge = Math.max(0f, Math.min(1f, charge));
			GargConfig cfg = GargConfig.get();
			box(g, x, y, W, H);
			String label = Math.round(charge * 100) + "%";
			text(g, mc.font, label, x + PAD, y + PAD, charge >= 1f ? 0xFF55FF55 : cfg.textColor);
			int barX = x + PAD + mc.font.width("100%") + 4;
			int barW = x + W - PAD - barX;
			int barY = y + H / 2 - 1;
			g.fill(barX, barY, barX + barW, barY + 3, 0x80000000);
			g.fill(barX, barY, barX + (int) (barW * charge), barY + 3, charge >= 1f ? 0xFF55FF55 : cfg.accentColor);
		}
	}

	/** Red glow around the screen edges while your health is low. */
	static final class LowHealthWarning extends HudModule {
		private static final float THRESHOLD = 6f; // three hearts

		LowHealthWarning() {
			super("lowhealth", "Low health warning", true, 4, 150);
		}

		@Override
		public String category() {
			return "Combat";
		}

		@Override
		public String description() {
			return "Red screen edges below 3 hearts";
		}

		@Override
		public int width(Minecraft mc) {
			return mc.font.width("Low health glow") + PAD * 2;
		}

		@Override
		public int height(Minecraft mc) {
			return mc.font.lineHeight + PAD * 2;
		}

		@Override
		public boolean hasContent(Minecraft mc) {
			return mc.player != null && !mc.player.isCreative() && !mc.player.isSpectator()
					&& mc.player.getHealth() > 0 && mc.player.getHealth() <= THRESHOLD;
		}

		@Override
		public void draw(GuiGraphicsExtractor g, Minecraft mc, int x, int y, boolean editing) {
			if (editing) {
				// In the editor, show a label where the module sits; the glow itself covers the whole screen.
				box(g, x, y, width(mc), height(mc));
				text(g, mc.font, "Low health glow", x + PAD, y + PAD, 0xFFFF5555);
				return;
			}
			if (!hasContent(mc)) {
				return;
			}
			// Pulses faster the lower you are.
			float hp = mc.player.getHealth();
			double speed = 300 + hp * 80;
			float pulse = (float) (0.55 + 0.45 * Math.sin(System.currentTimeMillis() / speed));
			int sw = mc.getWindow().getGuiScaledWidth();
			int sh = mc.getWindow().getGuiScaledHeight();
			int depth = 24;
			for (int i = 0; i < depth; i++) {
				int a = (int) (110 * pulse * (1f - (float) i / depth));
				int c = (a << 24) | 0xC01010;
				g.fill(0, i, sw, i + 1, c);
				g.fill(0, sh - 1 - i, sw, sh - i, c);
				g.fill(i, depth, i + 1, sh - depth, c);
				g.fill(sw - 1 - i, depth, sw - i, sh - depth, c);
			}
		}
	}

	/** Blinks when a piece of armor or your held item is about to break. */
	/** Blinks when a piece of armor or your held item is about to break. */
	static final class DurabilityWarning extends IconRowsModule {
		private static final float LOW = 0.10f;
		private static final EquipmentSlot[] SLOTS = {
				EquipmentSlot.HEAD, EquipmentSlot.CHEST, EquipmentSlot.LEGS, EquipmentSlot.FEET, EquipmentSlot.MAINHAND, EquipmentSlot.OFFHAND
		};

		DurabilityWarning() {
			super("durability", "Durability warning", true, 200, 120);
		}

		@Override
		public String category() {
			return "Combat";
		}

		@Override
		public String description() {
			return "Warns when gear is under 10%";
		}

		@Override
		protected List<Row> rows(Minecraft mc, boolean editing) {
			List<Row> out = new ArrayList<>();
			if (editing) {
				out.add(Row.item(new ItemStack(Items.DIAMOND_BOOTS), "6% left!", 0xFFFF5050));
				return out;
			}
			if (mc.player != null) {
				for (EquipmentSlot slot : SLOTS) {
					ItemStack s = mc.player.getItemBySlot(slot);
					if (s.isEmpty() || !s.isDamageableItem() || s.getMaxDamage() <= 0) {
						continue;
					}
					float left = 1f - (float) s.getDamageValue() / s.getMaxDamage();
					if (left <= LOW) {
						out.add(Row.item(s, Math.round(left * 100) + "% left!", 0xFFFF5050));
					}
				}
			}
			return out;
		}

		@Override
		public void draw(GuiGraphicsExtractor g, Minecraft mc, int x, int y, boolean editing) {
			if (!editing && !blink()) {
				return;
			}
			super.draw(g, mc, x, y, editing);
		}
	}

	static final class InventoryFull extends LinesModule {
		InventoryFull() {
			super("invfull", "Inventory full", false, 200, 136);
		}

		@Override
		public String category() {
			return "Player";
		}

		@Override
		public String description() {
			return "Tells you when you can't pick anything up";
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			if (mc.player != null && mc.player.getInventory().getFreeSlot() == -1 && !mc.player.isCreative()) {
				return List.of("Inventory full!");
			}
			return editing ? List.of("Inventory full!") : List.of();
		}
	}

	/** How many of the held item you carry in total. */
	/** How many of the held item you carry in total. */
	static final class HeldItemCount extends IconRowsModule {
		HeldItemCount() {
			super("helditem", "Held item count", false, 4, 280);
		}

		@Override
		public String category() {
			return "Player";
		}

		@Override
		public String description() {
			return "Total of the held item in your inventory";
		}

		@Override
		protected List<Row> rows(Minecraft mc, boolean editing) {
			if (editing) {
				return List.of(Row.item(new ItemStack(Items.COBBLESTONE), "x320", 0));
			}
			LocalPlayer p = mc.player;
			if (p == null || p.getMainHandItem().isEmpty()) {
				return List.of();
			}
			ItemStack held = p.getMainHandItem();
			int total = 0;
			for (ItemStack s : p.getInventory().getNonEquipmentItems()) {
				if (ItemStack.isSameItem(s, held)) {
					total += s.getCount();
				}
			}
			ItemStack off = p.getOffhandItem();
			if (ItemStack.isSameItem(off, held)) {
				total += off.getCount();
			}
			return List.of(Row.item(held, "x" + total, 0));
		}
	}

	static final class Experience extends IconRowsModule {
		Experience() {
			super("xp", "Experience", false, 4, 296);
		}

		@Override
		public String category() {
			return "Player";
		}

		@Override
		public String description() {
			return "Level and progress to the next one";
		}

		@Override
		protected List<Row> rows(Minecraft mc, boolean editing) {
			if (editing) {
				return List.of(Row.item(new ItemStack(Items.EXPERIENCE_BOTTLE), "30  (42%)", 0xFF80FF20));
			}
			LocalPlayer p = mc.player;
			if (p == null) {
				return List.of();
			}
			return List.of(Row.item(new ItemStack(Items.EXPERIENCE_BOTTLE),
					p.experienceLevel + "  (" + Math.round(p.experienceProgress * 100) + "%)", 0xFF80FF20));
		}
	}

	// ---------------------------------------------------------------------
	// World / QoL

	/** Overworld coordinates turned into Nether ones (divide by 8) and back. */
	static final class NetherCoords extends LinesModule {
		NetherCoords() {
			super("nethercoords", "Nether coords", false, 300, 100);
		}

		@Override
		public String category() {
			return "World";
		}

		@Override
		public String description() {
			return "Matching portal coords in the other dimension";
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			if (mc.player == null || mc.level == null) {
				return editing ? List.of("Nether: 15, 64, -5") : List.of();
			}
			BlockPos pos = mc.player.blockPosition();
			if (mc.level.dimension() == Level.NETHER) {
				return List.of("Overworld: " + pos.getX() * 8 + ", " + pos.getY() + ", " + pos.getZ() * 8);
			}
			if (mc.level.dimension() == Level.OVERWORLD) {
				return List.of("Nether: " + Math.floorDiv(pos.getX(), 8) + ", " + pos.getY() + ", " + Math.floorDiv(pos.getZ(), 8));
			}
			return editing ? List.of("Nether: 15, 64, -5") : List.of();
		}
	}

	/** Where you last died, and how far away that is. Minecraft already tracks this for recovery compasses. */
	static final class DeathPoint extends LinesModule {
		DeathPoint() {
			super("death", "Last death", false, 300, 116);
		}

		@Override
		public String category() {
			return "World";
		}

		@Override
		public String description() {
			return "Coordinates of your last death";
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			if (mc.player == null || mc.level == null) {
				return editing ? List.of("Death: 120, 12, -340 (85m)") : List.of();
			}
			Optional<GlobalPos> death = mc.player.getLastDeathLocation();
			if (death.isEmpty()) {
				return editing ? List.of("Death: 120, 12, -340 (85m)") : List.of();
			}
			BlockPos p = death.get().pos();
			String line = "Death: " + p.getX() + ", " + p.getY() + ", " + p.getZ();
			if (death.get().dimension() == mc.level.dimension()) {
				line += " (" + Math.round(Math.sqrt(mc.player.blockPosition().distSqr(p))) + "m)";
			} else {
				line += " (other dimension)";
			}
			return List.of(line);
		}
	}

	static final class Weather extends LinesModule {
		Weather() {
			super("weather", "Weather", false, 300, 132);
		}

		@Override
		public String category() {
			return "World";
		}

		@Override
		public String description() {
			return "Clear, rain or thunder";
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			if (mc.level == null) {
				return editing ? List.of("Weather: Rain") : List.of();
			}
			String w = mc.level.isThundering() ? "Thunder" : mc.level.isRaining() ? "Rain" : "Clear";
			return List.of("Weather: " + w);
		}
	}

	static final class ChunkInfo extends LinesModule {
		ChunkInfo() {
			super("chunk", "Chunk position", false, 300, 148);
		}

		@Override
		public String category() {
			return "World";
		}

		@Override
		public String description() {
			return "Which chunk you are in, and where inside it";
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			if (mc.player == null) {
				return editing ? List.of("Chunk 7, -3  (in chunk 4, 11)") : List.of();
			}
			BlockPos p = mc.player.blockPosition();
			return List.of("Chunk " + (p.getX() >> 4) + ", " + (p.getZ() >> 4)
					+ "  (in chunk " + (p.getX() & 15) + ", " + (p.getZ() & 15) + ")");
		}
	}

	static final class EntityCount extends LinesModule {
		EntityCount() {
			super("entities", "Entity count", false, 300, 164);
		}

		@Override
		public String category() {
			return "Info";
		}

		@Override
		public String description() {
			return "Entities loaded around you (lag check)";
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			if (mc.level == null) {
				return editing ? List.of("Entities: 143") : List.of();
			}
			return List.of("Entities: " + mc.level.getEntityCount());
		}
	}
}
