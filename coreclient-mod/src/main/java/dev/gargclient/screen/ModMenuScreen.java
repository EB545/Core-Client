package dev.gargclient.screen;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.input.CharacterEvent;
import net.minecraft.client.input.KeyEvent;
import net.minecraft.client.input.MouseButtonEvent;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.FontDescription;
import net.minecraft.network.chat.Style;
import net.minecraft.resources.Identifier;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;

import dev.gargclient.GargConfig;
import dev.gargclient.module.HudModule;
import dev.gargclient.module.Modules;

/** The Right Shift menu. The layout and drawing live in {@link MenuView}; this hooks it up to the game. */
public final class ModMenuScreen extends Screen {
	// Inter, bundled in assets/coreclient/font. Characters Inter lacks fall back to the game's own font.
	private static final Style REGULAR = Style.EMPTY.withFont(new FontDescription.Resource(Identifier.fromNamespaceAndPath("coreclient", "inter")));
	private static final Style BOLD = Style.EMPTY.withFont(new FontDescription.Resource(Identifier.fromNamespaceAndPath("coreclient", "inter_bold")));
	private static final Style SMALL = Style.EMPTY.withFont(new FontDescription.Resource(Identifier.fromNamespaceAndPath("coreclient", "inter_small")));

	private static Component styled(String s, MenuView.Style style) {
		return Component.literal(s).withStyle(switch (style) {
			case REGULAR -> REGULAR;
			case BOLD -> BOLD;
			case SMALL -> SMALL;
		});
	}

	private final Map<String, ItemStack> icons = new HashMap<>();
	private final MenuView view = new MenuView(new GameModel());

	public ModMenuScreen() {
		super(Component.translatable("coreclient.menu.title"));
	}

	@Override
	public void extractRenderState(GuiGraphicsExtractor g, int mouseX, int mouseY, float delta) {
		super.extractRenderState(g, mouseX, mouseY, delta);
		view.width = this.width;
		view.height = this.height;
		view.render(new GameCanvas(g), mouseX, mouseY, System.currentTimeMillis());
	}

	@Override
	public boolean mouseClicked(MouseButtonEvent event, boolean doubleClick) {
		if (event.button() == 0 && view.click(event.x(), event.y())) {
			return true;
		}
		return super.mouseClicked(event, doubleClick);
	}

	@Override
	public boolean mouseScrolled(double mouseX, double mouseY, double scrollX, double scrollY) {
		return view.scroll(mouseX, mouseY, scrollY) || super.mouseScrolled(mouseX, mouseY, scrollX, scrollY);
	}

	@Override
	public boolean keyPressed(KeyEvent event) {
		if (view.key(event.key())) {
			return true;
		}
		return super.keyPressed(event);
	}

	@Override
	public boolean charTyped(CharacterEvent event) {
		if (event.isAllowedChatCharacter() && view.typed(event.codepointAsString())) {
			return true;
		}
		return super.charTyped(event);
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

	// ---------------------------------------------------------------------

	private final class GameCanvas implements MenuView.Canvas {
		private final GuiGraphicsExtractor g;

		GameCanvas(GuiGraphicsExtractor g) {
			this.g = g;
		}

		@Override
		public void fill(int x1, int y1, int x2, int y2, int color) {
			g.fill(x1, y1, x2, y2, color);
		}

		@Override
		public void text(String s, int x, int y, int color, MenuView.Style style) {
			g.text(font, styled(s, style), x, y, color, false);
		}

		@Override
		public int width(String s, MenuView.Style style) {
			return font.width(styled(s, style));
		}

		@Override
		public void icon(String modId, int x, int y) {
			g.item(icons.computeIfAbsent(modId, id -> new ItemStack(iconItem(id))), x, y);
		}

		@Override
		public void preview(String modId, int x, int y, int w, int h) {
			HudModule m = module(modId);
			if (m == null) {
				return;
			}
			Minecraft mc = Minecraft.getInstance();
			int mw = m.width(mc);
			int mh = m.height(mc);
			m.draw(g, mc, x + (w - mw) / 2, y + (h - mh) / 2, true);
		}

		@Override
		public void scissor(int x1, int y1, int x2, int y2) {
			g.enableScissor(x1, y1, x2, y2);
		}

		@Override
		public void noScissor() {
			g.disableScissor();
		}
	}

	private record ModEntry(HudModule m) implements MenuView.Mod {
		@Override
		public String id() {
			return m.id;
		}

		@Override
		public String name() {
			return m.name;
		}

		@Override
		public String description() {
			return m.description();
		}

		@Override
		public String category() {
			return m.category();
		}

		@Override
		public boolean enabled() {
			return m.state.enabled;
		}

		@Override
		public int x() {
			return m.state.x;
		}

		@Override
		public int y() {
			return m.state.y;
		}
	}

	private static HudModule module(String id) {
		for (HudModule m : Modules.ALL) {
			if (m.id.equals(id)) {
				return m;
			}
		}
		return null;
	}

	private final class GameModel implements MenuView.Model {
		@Override
		public List<? extends MenuView.Mod> mods() {
			List<ModEntry> out = new ArrayList<>(Modules.ALL.size());
			for (HudModule m : Modules.ALL) {
				out.add(new ModEntry(m));
			}
			return out;
		}

		@Override
		public void toggle(MenuView.Mod mod) {
			HudModule m = module(mod.id());
			if (m != null) {
				m.state.enabled = !m.state.enabled;
				GargConfig.get().save();
			}
		}

		@Override
		public void setAll(boolean on) {
			for (HudModule m : Modules.ALL) {
				m.state.enabled = on;
			}
			GargConfig.get().save();
		}

		@Override
		public void resetPosition(MenuView.Mod mod) {
			GargConfig.get().modules.remove(mod.id());
			Modules.init();
			GargConfig.get().save();
		}

		@Override
		public void openEditor() {
			minecraft.setScreen(new HudEditorScreen(ModMenuScreen.this));
		}

		@Override
		public void close() {
			onClose();
		}

		@Override
		public boolean flag(String key) {
			GargConfig cfg = GargConfig.get();
			return switch (key) {
				case "toggleSprint" -> cfg.toggleSprint;
				case "toggleSneak" -> cfg.toggleSneak;
				case "smoothZoom" -> cfg.smoothZoom;
				case "textShadow" -> cfg.textShadow;
				default -> false;
			};
		}

		@Override
		public void flip(String key) {
			GargConfig cfg = GargConfig.get();
			switch (key) {
				case "toggleSprint" -> {
					cfg.toggleSprint = !cfg.toggleSprint;
					if (!cfg.toggleSprint) {
						cfg.sprintToggled = false;
					}
				}
				case "toggleSneak" -> {
					cfg.toggleSneak = !cfg.toggleSneak;
					if (!cfg.toggleSneak) {
						cfg.sneakToggled = false;
					}
				}
				case "smoothZoom" -> cfg.smoothZoom = !cfg.smoothZoom;
				case "textShadow" -> cfg.textShadow = !cfg.textShadow;
				default -> {
				}
			}
			cfg.save();
		}

		@Override
		public int value(String key) {
			GargConfig cfg = GargConfig.get();
			return switch (key) {
				case "zoomFov" -> cfg.zoomFov;
				case "accentColor" -> cfg.accentColor;
				case "textColor" -> cfg.textColor;
				case "bgAlpha" -> cfg.background ? cfg.backgroundColor >>> 24 : 0;
				default -> 0;
			};
		}

		@Override
		public void set(String key, int value) {
			GargConfig cfg = GargConfig.get();
			switch (key) {
				case "zoomFov" -> cfg.zoomFov = value;
				case "accentColor" -> cfg.accentColor = value;
				case "textColor" -> cfg.textColor = value;
				case "bgAlpha" -> {
					cfg.background = value > 0;
					if (value > 0) {
						cfg.backgroundColor = (value << 24) | (cfg.backgroundColor & 0x00FFFFFF);
					}
				}
				default -> {
				}
			}
			cfg.save();
		}

		@Override
		public void resetLayout() {
			Modules.resetLayout();
		}
	}

	// ---- icons ----

	private static Item iconItem(String id) {
		return switch (id) {
			case "fps" -> Items.REDSTONE;
			case "cps" -> Items.STONE_BUTTON;
			case "coords" -> Items.MAP;
			case "ping" -> Items.ENDER_EYE;
			case "clock" -> Items.CLOCK;
			case "sprint" -> Items.FEATHER;
			case "keystrokes" -> Items.OAK_BUTTON;
			case "armor" -> Items.IRON_CHESTPLATE;
			case "potions" -> Items.POTION;
			case "reach" -> Items.IRON_SWORD;
			case "combo" -> Items.BLAZE_POWDER;
			case "speed" -> Items.SUGAR;
			case "items" -> Items.TOTEM_OF_UNDYING;
			case "compass" -> Items.COMPASS;
			case "memory" -> Items.COMPARATOR;
			case "server" -> Items.NAME_TAG;
			case "target" -> Items.TARGET;
			case "armor_icons" -> Items.DIAMOND_CHESTPLATE;
			case "health" -> Items.GOLDEN_APPLE;
			case "daytime" -> Items.SUNFLOWER;
			case "biome" -> Items.GRASS_BLOCK;
			case "light" -> Items.TORCH;
			case "session" -> Items.BOOK;
			case "nearby" -> Items.PLAYER_HEAD;
			case "rotation" -> Items.SPYGLASS;
			case "cooldown" -> Items.DIAMOND_SWORD;
			case "lowhealth" -> Items.REDSTONE_BLOCK;
			case "durability" -> Items.ANVIL;
			case "invfull" -> Items.CHEST;
			case "helditem" -> Items.COBBLESTONE;
			case "xp" -> Items.EXPERIENCE_BOTTLE;
			case "nethercoords" -> Items.OBSIDIAN;
			case "death" -> Items.RECOVERY_COMPASS;
			case "weather" -> Items.WATER_BUCKET;
			case "chunk" -> Items.FILLED_MAP;
			case "entities" -> Items.ZOMBIE_HEAD;
			default -> Items.PAPER;
		};
	}
}
