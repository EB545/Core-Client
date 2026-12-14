package dev.gargclient.module;

import java.time.LocalTime;
import java.time.format.DateTimeFormatter;
import java.util.ArrayList;
import java.util.List;

import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.Gui;
import net.minecraft.client.multiplayer.ClientPacketListener;
import net.minecraft.client.multiplayer.PlayerInfo;
import net.minecraft.client.player.LocalPlayer;
import net.minecraft.client.multiplayer.ServerData;
import net.minecraft.world.effect.MobEffectInstance;
import net.minecraft.world.effect.MobEffects;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;

import dev.gargclient.CombatTracker;
import dev.gargclient.CpsTracker;
import dev.gargclient.GargConfig;
import dev.gargclient.GargClient;

/** All built-in modules. Order here = draw order. */
public final class Modules {
	public static final List<HudModule> ALL = new ArrayList<>();

	private Modules() {
	}

	public static void init() {
		ALL.clear();
		ALL.add(new Fps());
		ALL.add(new Cps());
		ALL.add(new Coords());
		ALL.add(new Ping());
		ALL.add(new Clock());
		ALL.add(new SprintStatus());
		ALL.add(new KeystrokesModule());
		ALL.add(new Armor());
		ALL.add(new Potions());
		ALL.add(new Reach());
		ALL.add(new Combo());
		ALL.add(new Speed());
		ALL.add(new ItemCounter());
		ALL.add(new Compass());
		ALL.add(new Memory());
		ALL.add(new ServerAddress());
		MoreModules.addTo(ALL);
		ExtraModules.addTo(ALL);
		NewModules.addTo(ALL);
	}

	/** Whether a module is one of the recently added ones (the NEW chip in the menu). */
	public static boolean isNew(String id) {
		return NewModules.IDS.contains(id);
	}

	public static void resetLayout() {
		GargConfig.get().modules.clear();
		init();
	}

	// ---------------------------------------------------------------------

	static final class Fps extends LinesModule {
		Fps() {
			super("fps", "FPS", true, 4, 4);
		}

		@Override
		public String category() {
			return "Info";
		}

		@Override
		public String description() {
			return "Frames per second";
		}


		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			return List.of(mc.getFps() + " FPS");
		}
	}

	static final class Cps extends LinesModule {
		Cps() {
			super("cps", "CPS", true, 4, 20);
		}

		@Override
		public String category() {
			return "Combat";
		}

		@Override
		public String description() {
			return "Left and right clicks per second";
		}


		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			return List.of(CpsTracker.left() + " | " + CpsTracker.right() + " CPS");
		}
	}

	static final class Coords extends LinesModule {
		Coords() {
			super("coords", "Coordinates", true, 4, 36);
		}

		@Override
		public String category() {
			return "World";
		}

		@Override
		public String description() {
			return "Your X, Y, Z and facing";
		}


		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			LocalPlayer p = mc.player;
			if (p == null) {
				return editing ? List.of("X: 0  Y: 64  Z: 0", "Facing: NORTH") : List.of();
			}
			return List.of(
					"X: " + p.getBlockX() + "  Y: " + p.getBlockY() + "  Z: " + p.getBlockZ(),
					"Facing: " + p.getDirection().name());
		}
	}

	static final class Ping extends LinesModule {
		Ping() {
			super("ping", "Ping", true, 4, 62);
		}

		@Override
		public String category() {
			return "Info";
		}

		@Override
		public String description() {
			return "Your latency to the server";
		}


		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			ClientPacketListener conn = mc.getConnection();
			if (conn == null || mc.player == null || mc.hasSingleplayerServer()) {
				return editing ? List.of("42 ms") : List.of();
			}
			PlayerInfo info = conn.getPlayerInfo(mc.player.getUUID());
			return info == null ? List.of() : List.of(info.getLatency() + " ms");
		}
	}

	static final class Clock extends LinesModule {
		private static final DateTimeFormatter FMT = DateTimeFormatter.ofPattern("HH:mm");

		Clock() {
			super("clock", "Clock", false, 4, 78);
		}

		@Override
		public String category() {
			return "Info";
		}

		@Override
		public String description() {
			return "Real-world time";
		}


		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			return List.of(LocalTime.now().format(FMT));
		}
	}

	static final class SprintStatus extends LinesModule {
		SprintStatus() {
			super("sprint", "Sprint status", true, 4, 94);
		}

		@Override
		public String category() {
			return "Player";
		}

		@Override
		public String description() {
			return "Shows when you are sprinting";
		}


		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			GargConfig cfg = GargConfig.get();
			if (cfg.toggleSneak && cfg.sneakToggled) {
				return List.of("[Sneaking (Toggled)]");
			}
			if (cfg.toggleSprint && cfg.sprintToggled) {
				return List.of("[Sprinting (Toggled)]");
			}
			if (mc.player != null && mc.player.isSprinting()) {
				return List.of("[Sprinting (Vanilla)]");
			}
			return editing ? List.of("[Sprinting (Toggled)]") : List.of();
		}
	}

	static final class Armor extends IconRowsModule {
		private static final EquipmentSlot[] SLOTS = {
				EquipmentSlot.HEAD, EquipmentSlot.CHEST, EquipmentSlot.LEGS, EquipmentSlot.FEET, EquipmentSlot.MAINHAND
		};

		Armor() {
			super("armor", "Armor status", true, 4, 196);
		}

		@Override
		public String category() {
			return "Player";
		}

		@Override
		public String description() {
			return "Armor and held item with durability";
		}

		@Override
		protected List<Row> rows(Minecraft mc, boolean editing) {
			List<Row> out = new ArrayList<>();
			if (!editing && mc.player != null) {
				for (EquipmentSlot slot : SLOTS) {
					ItemStack s = mc.player.getItemBySlot(slot);
					if (s.isEmpty()) {
						continue;
					}
					String text;
					if (s.isDamageableItem()) {
						text = (s.getMaxDamage() - s.getDamageValue()) + "/" + s.getMaxDamage();
					} else {
						text = s.getCount() > 1 ? "x" + s.getCount() : "";
					}
					out.add(Row.item(s, text, durabilityColor(s)));
				}
			}
			if (editing) {
				out.add(Row.item(new ItemStack(Items.DIAMOND_HELMET), "363/363", 0xFF55FF40));
				out.add(Row.item(new ItemStack(Items.DIAMOND_CHESTPLATE), "412/528", 0xFF98FF40));
				out.add(Row.item(new ItemStack(Items.DIAMOND_SWORD), "1561/1561", 0xFF55FF40));
			}
			return out;
		}
	}

	static final class Potions extends IconRowsModule {
		Potions() {
			super("potions", "Potion effects", true, 330, 4);
		}

		@Override
		public String category() {
			return "Player";
		}

		@Override
		public String description() {
			return "Active effects with their icons";
		}

		@Override
		protected List<Row> rows(Minecraft mc, boolean editing) {
			List<Row> out = new ArrayList<>();
			if (!editing && mc.player != null) {
				for (MobEffectInstance e : mc.player.getActiveEffects()) {
					String name = e.getEffect().value().getDisplayName().getString();
					String level = e.getAmplifier() > 0 ? " " + roman(e.getAmplifier() + 1) : "";
					// Blink in the last 10 seconds, like the vanilla effect icons.
					int color = !e.isInfiniteDuration() && e.getDuration() < 200 && (System.currentTimeMillis() / 400) % 2 == 0
							? 0xFFFF7070 : 0;
					out.add(Row.sprite(Gui.getMobEffectSprite(e.getEffect()), 12, name + level + "  " + duration(e), color));
				}
			}
			if (editing) {
				out.add(Row.sprite(Gui.getMobEffectSprite(MobEffects.SPEED), 12, "Speed II  1:30", 0));
				out.add(Row.sprite(Gui.getMobEffectSprite(MobEffects.STRENGTH), 12, "Strength  0:45", 0));
			}
			return out;
		}

		private static String duration(MobEffectInstance e) {
			if (e.isInfiniteDuration()) {
				return "**:**";
			}
			int secs = e.getDuration() / 20;
			return (secs / 60) + ":" + String.format("%02d", secs % 60);
		}

		private static String roman(int n) {
			String[] r = {"I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X"};
			return n >= 1 && n <= 10 ? r[n - 1] : Integer.toString(n);
		}
	}

	static final class Reach extends LinesModule {
		Reach() {
			super("reach", "Reach", true, 110, 4);
		}

		@Override
		public String category() {
			return "Combat";
		}

		@Override
		public String description() {
			return "Distance of your last hit";
		}


		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			double r = CombatTracker.reach();
			if (r < 0) {
				return editing ? List.of("3.12 blocks") : List.of();
			}
			return List.of(String.format("%.2f blocks", r));
		}
	}

	static final class Combo extends LinesModule {
		Combo() {
			super("combo", "Combo", true, 110, 20);
		}

		@Override
		public String category() {
			return "Combat";
		}

		@Override
		public String description() {
			return "Hits in a row without being hit";
		}


		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			int c = CombatTracker.combo();
			if (c < 2) {
				return editing ? List.of("4 Combo") : List.of();
			}
			return List.of(c + " Combo");
		}
	}

	static final class Speed extends LinesModule {
		Speed() {
			super("speed", "Speed", false, 110, 36);
		}

		@Override
		public String category() {
			return "Player";
		}

		@Override
		public String description() {
			return "Your horizontal speed";
		}


		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			return List.of(String.format("%.1f b/s", CombatTracker.speed()));
		}
	}

	static final class ItemCounter extends IconRowsModule {
		ItemCounter() {
			super("items", "Item counter", true, 110, 52);
		}

		@Override
		public String category() {
			return "Combat";
		}

		@Override
		public String description() {
			return "Totems, gapples, pearls, arrows";
		}

		private static int count(Inventory inv, Item... items) {
			int n = 0;
			for (int i = 0; i < inv.getContainerSize(); i++) {
				ItemStack s = inv.getItem(i);
				for (Item it : items) {
					if (s.is(it)) {
						n += s.getCount();
					}
				}
			}
			return n;
		}

		private static void add(List<Row> out, Item icon, int n) {
			if (n > 0) {
				out.add(Row.item(new ItemStack(icon), Integer.toString(n), 0));
			}
		}

		@Override
		protected List<Row> rows(Minecraft mc, boolean editing) {
			List<Row> out = new ArrayList<>();
			if (!editing && mc.player != null) {
				Inventory inv = mc.player.getInventory();
				add(out, Items.TOTEM_OF_UNDYING, count(inv, Items.TOTEM_OF_UNDYING));
				add(out, Items.GOLDEN_APPLE, count(inv, Items.GOLDEN_APPLE, Items.ENCHANTED_GOLDEN_APPLE));
				add(out, Items.ENDER_PEARL, count(inv, Items.ENDER_PEARL));
				add(out, Items.ARROW, count(inv, Items.ARROW, Items.SPECTRAL_ARROW, Items.TIPPED_ARROW));
			}
			if (editing) {
				add(out, Items.TOTEM_OF_UNDYING, 2);
				add(out, Items.GOLDEN_APPLE, 12);
				add(out, Items.ENDER_PEARL, 16);
			}
			return out;
		}
	}

	static final class Compass extends LinesModule {
		private static final String[] NAMES = {"N", "NE", "E", "SE", "S", "SW", "W", "NW"};

		Compass() {
			super("compass", "Compass", false, 200, 4);
		}

		@Override
		public String category() {
			return "World";
		}

		@Override
		public String description() {
			return "Heading in degrees";
		}


		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			if (mc.player == null) {
				return editing ? List.of("NW  315°") : List.of();
			}
			// Minecraft's yaw 0 faces south; turn it into a heading from north.
			float heading = ((mc.player.getYRot() + 180f) % 360f + 360f) % 360f;
			String name = NAMES[Math.round(heading / 45f) % 8];
			return List.of(name + "  " + Math.round(heading) + "°");
		}
	}

	static final class Memory extends LinesModule {
		Memory() {
			super("memory", "Memory", false, 200, 20);
		}

		@Override
		public String category() {
			return "Info";
		}

		@Override
		public String description() {
			return "Java memory in use";
		}


		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			Runtime rt = Runtime.getRuntime();
			long used = (rt.totalMemory() - rt.freeMemory()) / (1024 * 1024);
			long max = rt.maxMemory() / (1024 * 1024);
			return List.of("Mem " + used + " / " + max + " MB");
		}
	}

	static final class ServerAddress extends LinesModule {
		ServerAddress() {
			super("server", "Server address", false, 200, 36);
		}

		@Override
		public String category() {
			return "Info";
		}

		@Override
		public String description() {
			return "The server you are on";
		}


		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			if (mc.hasSingleplayerServer()) {
				return List.of("Singleplayer");
			}
			ServerData data = mc.getCurrentServer();
			if (data == null) {
				return editing ? List.of("play.example.net") : List.of();
			}
			return List.of(data.ip);
		}
	}

	/** Used by the editor so the mod doesn't need to know module types. */
	public static void log() {
		GargClient.LOGGER.info("CoreClient loaded {} modules", ALL.size());
	}
}
