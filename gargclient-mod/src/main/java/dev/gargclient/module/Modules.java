package dev.gargclient.module;

import java.time.LocalTime;
import java.time.format.DateTimeFormatter;
import java.util.ArrayList;
import java.util.List;

import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientPacketListener;
import net.minecraft.client.multiplayer.PlayerInfo;
import net.minecraft.client.player.LocalPlayer;
import net.minecraft.world.effect.MobEffectInstance;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.item.ItemStack;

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
		protected List<String> lines(Minecraft mc, boolean editing) {
			return List.of(mc.getFps() + " FPS");
		}
	}

	static final class Cps extends LinesModule {
		Cps() {
			super("cps", "CPS", true, 4, 20);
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
		protected List<String> lines(Minecraft mc, boolean editing) {
			return List.of(LocalTime.now().format(FMT));
		}
	}

	static final class SprintStatus extends LinesModule {
		SprintStatus() {
			super("sprint", "Sprint status", true, 4, 94);
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			GargConfig cfg = GargConfig.get();
			if (cfg.toggleSprint && cfg.sprintToggled) {
				return List.of("[Sprinting (Toggled)]");
			}
			if (mc.player != null && mc.player.isSprinting()) {
				return List.of("[Sprinting (Vanilla)]");
			}
			return editing ? List.of("[Sprinting (Toggled)]") : List.of();
		}
	}

	static final class Armor extends LinesModule {
		private static final EquipmentSlot[] SLOTS = {
				EquipmentSlot.HEAD, EquipmentSlot.CHEST, EquipmentSlot.LEGS, EquipmentSlot.FEET, EquipmentSlot.MAINHAND
		};

		Armor() {
			super("armor", "Armor status", true, 4, 196);
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			List<String> out = new ArrayList<>();
			if (mc.player != null) {
				for (EquipmentSlot slot : SLOTS) {
					ItemStack s = mc.player.getItemBySlot(slot);
					if (s.isEmpty()) {
						continue;
					}
					String name = s.getHoverName().getString();
					if (s.isDamageableItem()) {
						int left = s.getMaxDamage() - s.getDamageValue();
						out.add(name + "  " + left + "/" + s.getMaxDamage());
					} else if (s.getCount() > 1) {
						out.add(name + "  x" + s.getCount());
					} else {
						out.add(name);
					}
				}
			}
			if (out.isEmpty() && editing) {
				out.add("Diamond Helmet  363/363");
				out.add("Diamond Sword  1561/1561");
			}
			return out;
		}
	}

	static final class Potions extends LinesModule {
		Potions() {
			super("potions", "Potion effects", true, 330, 4);
		}

		@Override
		protected List<String> lines(Minecraft mc, boolean editing) {
			List<String> out = new ArrayList<>();
			if (mc.player != null) {
				for (MobEffectInstance e : mc.player.getActiveEffects()) {
					String name = e.getEffect().value().getDisplayName().getString();
					String level = e.getAmplifier() > 0 ? " " + roman(e.getAmplifier() + 1) : "";
					out.add(name + level + "  " + duration(e));
				}
			}
			if (out.isEmpty() && editing) {
				out.add("Speed II  1:30");
				out.add("Strength  0:45");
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

	/** Used by the editor so GargClient doesn't need to know module types. */
	public static void log() {
		GargClient.LOGGER.info("GargClient loaded {} modules", ALL.size());
	}
}
