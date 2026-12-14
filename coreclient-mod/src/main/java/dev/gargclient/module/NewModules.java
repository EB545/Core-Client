package dev.gargclient.module;

import java.time.LocalDate;
import java.time.format.DateTimeFormatter;
import java.util.List;
import java.util.Locale;
import java.util.Set;

import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientPacketListener;
import net.minecraft.client.player.LocalPlayer;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.EntityHitResult;
import net.minecraft.world.phys.HitResult;

/** Modules added in the menu redesign. They show up under NEW in the Right Shift menu. */
final class NewModules {
	/** Ids shown under the NEW chip. */
	static final Set<String> IDS = Set.of("saturation", "arrows", "online", "lookingat", "distance", "falldist", "air",
			"date", "gamemode", "pearl");

	private NewModules() {
	}

	static void addTo(List<HudModule> all) {
		all.add(new Saturation());
		all.add(new Arrows());
		all.add(new PearlCooldown());
		all.add(new TargetDistance());
		all.add(new LookingAt());
		all.add(new FallDistance());
		all.add(new AirSupply());
		all.add(new PlayersOnline());
		all.add(new GameModeName());
		all.add(new DateModule());
	}

	private static int count(Inventory inv, Item... items) {
		int n = 0;
		for (int i = 0; i < inv.getContainerSize(); i++) {
			ItemStack s = inv.getItem(i);
			for (Item item : items) {
				if (s.is(item)) {
					n += s.getCount();
				}
			}
		}
		return n;
	}

	// ---------------------------------------------------------------------

	static final class Saturation extends LinesModule {
		Saturation() {
			super("saturation", "Saturation", false, 400, 4);
		}

		@Override
		public String category() {
			return "Player";
		}

		@Override
		public String description() {
			return "Hidden food saturation";
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			LocalPlayer p = mc.player;
			if (p == null) {
				return editing ? List.of("Saturation: 12.6") : List.of();
			}
			return List.of(String.format(Locale.ROOT, "Saturation: %.1f", p.getFoodData().getSaturationLevel()));
		}
	}

	static final class Arrows extends LinesModule {
		Arrows() {
			super("arrows", "Arrow counter", false, 400, 20);
		}

		@Override
		public String category() {
			return "Combat";
		}

		@Override
		public String description() {
			return "Arrows left in your inventory";
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			if (mc.player == null) {
				return editing ? List.of("Arrows: 64") : List.of();
			}
			int n = count(mc.player.getInventory(), Items.ARROW, Items.SPECTRAL_ARROW, Items.TIPPED_ARROW);
			return List.of("Arrows: " + n);
		}
	}

	static final class PearlCooldown extends LinesModule {
		// Made on first use: building an ItemStack while the mod loads crashes ("Components not bound yet").
		private ItemStack pearl;

		private ItemStack pearl() {
			if (pearl == null) {
				pearl = new ItemStack(Items.ENDER_PEARL);
			}
			return pearl;
		}

		PearlCooldown() {
			super("pearl", "Pearl cooldown", false, 400, 36);
		}

		@Override
		public String category() {
			return "Combat";
		}

		@Override
		public String description() {
			return "Time until you can throw a pearl";
		}

		@Override
		public boolean hasContent(Minecraft mc) {
			return mc.player != null && mc.player.getCooldowns().isOnCooldown(pearl());
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			if (mc.player == null || !mc.player.getCooldowns().isOnCooldown(pearl())) {
				return editing ? List.of("Pearl: 0.8s") : List.of();
			}
			// Pearls have a one-second cooldown.
			float left = mc.player.getCooldowns().getCooldownPercent(pearl(), 0f);
			return List.of(String.format(Locale.ROOT, "Pearl: %.1fs", left));
		}
	}

	static final class TargetDistance extends LinesModule {
		TargetDistance() {
			super("distance", "Target distance", false, 400, 52);
		}

		@Override
		public String category() {
			return "Combat";
		}

		@Override
		public String description() {
			return "How far the entity you're looking at is";
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			Entity e = mc.crosshairPickEntity;
			if (mc.player == null || e == null) {
				return editing ? List.of("Distance: 3.1m") : List.of();
			}
			return List.of(String.format(Locale.ROOT, "Distance: %.1fm", mc.player.distanceTo(e)));
		}
	}

	static final class LookingAt extends LinesModule {
		LookingAt() {
			super("lookingat", "Looking at", false, 400, 68);
		}

		@Override
		public String category() {
			return "World";
		}

		@Override
		public String description() {
			return "Name of the block or mob under your crosshair";
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			HitResult hit = mc.hitResult;
			if (mc.level == null || hit == null || hit.getType() == HitResult.Type.MISS) {
				return editing ? List.of("Oak Log") : List.of();
			}
			if (hit instanceof EntityHitResult eh) {
				return List.of(eh.getEntity().getName().getString());
			}
			if (hit instanceof BlockHitResult bh) {
				return List.of(mc.level.getBlockState(bh.getBlockPos()).getBlock().getName().getString());
			}
			return List.of();
		}
	}

	static final class FallDistance extends LinesModule {
		FallDistance() {
			super("falldist", "Fall distance", false, 400, 84);
		}

		@Override
		public String category() {
			return "Player";
		}

		@Override
		public String description() {
			return "How far you've fallen, while falling";
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			if (mc.player == null || mc.player.fallDistance < 1.0) {
				return editing ? List.of("Falling: 6.0") : List.of();
			}
			return List.of(String.format(Locale.ROOT, "Falling: %.1f", mc.player.fallDistance));
		}
	}

	static final class AirSupply extends LinesModule {
		AirSupply() {
			super("air", "Air supply", false, 400, 100);
		}

		@Override
		public String category() {
			return "Player";
		}

		@Override
		public String description() {
			return "Breath left, only underwater";
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			LocalPlayer p = mc.player;
			if (p == null || !p.isUnderWater()) {
				return editing ? List.of("Air: 70%") : List.of();
			}
			int pct = Math.max(0, p.getAirSupply()) * 100 / Math.max(1, p.getMaxAirSupply());
			return List.of("Air: " + pct + "%");
		}
	}

	static final class PlayersOnline extends LinesModule {
		PlayersOnline() {
			super("online", "Players online", false, 400, 116);
		}

		@Override
		public String category() {
			return "Info";
		}

		@Override
		public String description() {
			return "Players on the server's tab list";
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			ClientPacketListener conn = mc.getConnection();
			if (conn == null) {
				return editing ? List.of("Online: 42") : List.of();
			}
			return List.of("Online: " + conn.getListedOnlinePlayers().size());
		}
	}

	static final class GameModeName extends LinesModule {
		GameModeName() {
			super("gamemode", "Game mode", false, 400, 132);
		}

		@Override
		public String category() {
			return "Info";
		}

		@Override
		public String description() {
			return "Survival, creative, adventure or spectator";
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			if (mc.gameMode == null) {
				return editing ? List.of("Survival") : List.of();
			}
			return List.of(mc.gameMode.getPlayerMode().getShortDisplayName().getString());
		}
	}

	static final class DateModule extends LinesModule {
		private static final DateTimeFormatter FORMAT = DateTimeFormatter.ofPattern("EEE d MMM yyyy", Locale.ENGLISH);

		DateModule() {
			super("date", "Date", false, 400, 148);
		}

		@Override
		public String category() {
			return "Info";
		}

		@Override
		public String description() {
			return "Today's date";
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			return List.of(LocalDate.now().format(FORMAT));
		}
	}
}
