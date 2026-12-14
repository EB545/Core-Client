package dev.gargclient.screen;

import java.util.ArrayList;
import java.util.List;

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

import dev.gargclient.Features;
import dev.gargclient.GargConfig;
import dev.gargclient.module.HudModule;
import dev.gargclient.module.Modules;

/** The Right Shift menu. The layout and drawing live in {@link MenuView}; this hooks it up to the game. */
public final class ModMenuScreen extends Screen {
	// Poppins, bundled in assets/coreclient/font. Characters Inter lacks fall back to the game's own font.
	private static final Style REGULAR = Style.EMPTY.withFont(new FontDescription.Resource(Identifier.fromNamespaceAndPath("coreclient", "ui")));
	private static final Style BOLD = Style.EMPTY.withFont(new FontDescription.Resource(Identifier.fromNamespaceAndPath("coreclient", "ui_bold")));
	private static final Style SMALL = Style.EMPTY.withFont(new FontDescription.Resource(Identifier.fromNamespaceAndPath("coreclient", "ui_small")));
	// Lucide line icons (ISC licence), bundled in assets/coreclient/font/icons.ttf.
	private static final Style ICON = Style.EMPTY.withFont(new FontDescription.Resource(Identifier.fromNamespaceAndPath("coreclient", "icons")));

	private static Component styled(String s, MenuView.Style style) {
		return Component.literal(s).withStyle(switch (style) {
			case REGULAR -> REGULAR;
			case BOLD -> BOLD;
			case SMALL -> SMALL;
			case ICON -> ICON;
		});
	}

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
		public int icon() {
			return iconFor(m.id);
		}

		@Override
		public boolean isNew() {
			return Modules.isNew(m.id);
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
		public String anarchyStatus() {
			return dev.gargclient.anarchy.AnarchyLock.reason();
		}

		@Override
		public boolean flag(String key) {
			GargConfig cfg = GargConfig.get();
			return switch (key) {
				case "toggleSprint" -> cfg.toggleSprint;
				case "toggleSneak" -> cfg.toggleSneak;
				case "smoothZoom" -> cfg.smoothZoom;
				case "textShadow" -> cfg.textShadow;
				case "fullbright" -> cfg.fullbright;
				case "freelook" -> cfg.freelook;
				case "customOutline" -> cfg.customOutline;
				case "customHitColor" -> cfg.customHitColor;
				case "customCrosshair" -> cfg.customCrosshair;
				case "crosshairOutline" -> cfg.crosshairOutline;
				case "crosshairDot" -> cfg.crosshairDot;
				case "fly" -> cfg.fly;
				case "inSingleplayer" -> Minecraft.getInstance().hasSingleplayerServer();
				case "autoTotem" -> cfg.autoTotem;
				case "autoArmor" -> cfg.autoArmor;
				case "autoEat" -> cfg.autoEat;
				case "noFall" -> cfg.noFall;
				case "noSlow" -> cfg.noSlow;
				case "espPlayers" -> cfg.espPlayers;
				case "espStorage" -> cfg.espStorage;
				case "espOres" -> cfg.espOres;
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
				case "fullbright" -> cfg.fullbright = !cfg.fullbright;
				case "freelook" -> cfg.freelook = !cfg.freelook;
				case "customOutline" -> cfg.customOutline = !cfg.customOutline;
				case "customHitColor" -> {
					cfg.customHitColor = !cfg.customHitColor;
					Features.applyHitColor();
				}
				case "customCrosshair" -> cfg.customCrosshair = !cfg.customCrosshair;
				case "crosshairOutline" -> cfg.crosshairOutline = !cfg.crosshairOutline;
				case "crosshairDot" -> cfg.crosshairDot = !cfg.crosshairDot;
				case "fly" -> cfg.fly = !cfg.fly;
				case "autoTotem" -> cfg.autoTotem = !cfg.autoTotem;
				case "autoArmor" -> cfg.autoArmor = !cfg.autoArmor;
				case "autoEat" -> cfg.autoEat = !cfg.autoEat;
				case "noFall" -> cfg.noFall = !cfg.noFall;
				case "noSlow" -> cfg.noSlow = !cfg.noSlow;
				case "espPlayers" -> cfg.espPlayers = !cfg.espPlayers;
				case "espStorage" -> cfg.espStorage = !cfg.espStorage;
				case "espOres" -> cfg.espOres = !cfg.espOres;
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
				case "outlineColor" -> cfg.outlineColor;
				case "outlineWidth" -> cfg.outlineWidth;
				case "hitColor" -> cfg.hitColor;
				case "crosshairStyle" -> cfg.crosshairStyle;
				case "crosshairSize" -> cfg.crosshairSize;
				case "crosshairGap" -> cfg.crosshairGap;
				case "crosshairThickness" -> cfg.crosshairThickness;
				case "crosshairColor" -> cfg.crosshairColor;
				case "flySpeed" -> cfg.flySpeed;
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
				case "outlineColor" -> cfg.outlineColor = value;
				case "outlineWidth" -> cfg.outlineWidth = value;
				case "hitColor" -> {
					cfg.hitColor = value;
					Features.applyHitColor();
				}
				case "crosshairStyle" -> cfg.crosshairStyle = value;
				case "crosshairSize" -> cfg.crosshairSize = value;
				case "crosshairGap" -> cfg.crosshairGap = value;
				case "crosshairThickness" -> cfg.crosshairThickness = value;
				case "crosshairColor" -> cfg.crosshairColor = value;
				case "flySpeed" -> cfg.flySpeed = value;
				default -> {
				}
			}
			cfg.save();
		}

		@Override
		public void resetLayout() {
			Modules.resetLayout();
			GargConfig.get().save();
		}

		@Override
		public List<String> profiles() {
			GargConfig cfg = GargConfig.get();
			cfg.ensureProfiles();
			return new ArrayList<>(cfg.profiles.keySet());
		}

		@Override
		public String activeProfile() {
			return GargConfig.get().profile;
		}

		@Override
		public void switchProfile(String name) {
			GargConfig.get().switchProfile(name);
		}

		@Override
		public void newProfile() {
			GargConfig.get().newProfile();
		}

		@Override
		public boolean renameProfile(String from, String to) {
			return GargConfig.get().renameProfile(from, to);
		}

		@Override
		public void deleteProfile(String name) {
			GargConfig.get().deleteProfile(name);
		}
	}

	// ---- icons: Lucide codepoints in assets/coreclient/font/icons.ttf ----

	private static int iconFor(String id) {
		return switch (id) {
			case "fps" -> 0xE1BF; // gauge
			case "cps" -> 0xE120; // mouse-pointer-click
			case "coords" -> 0xE111; // map-pin
			case "ping" -> 0xE1AE; // wifi
			case "clock" -> 0xE087; // clock
			case "sprint" -> 0xE3B9; // footprints
			case "keystrokes" -> 0xE284; // keyboard
			case "armor" -> 0xE158; // shield
			case "potions" -> 0xE0D5; // flask-conical
			case "reach" -> 0xE14B; // ruler
			case "combo" -> 0xE0D2; // flame
			case "speed" -> 0xE1B4; // zap
			case "items" -> 0xE129; // package
			case "compass" -> 0xE09B; // compass
			case "memory" -> 0xE0A9; // cpu
			case "server" -> 0xE153; // server
			case "target" -> 0xE0AC; // crosshair
			case "armor_icons" -> 0xE517; // shield-half
			case "health" -> 0xE0F2; // heart
			case "daytime" -> 0xE178; // sun
			case "biome" -> 0xE2F5; // trees
			case "light" -> 0xE1C2; // lightbulb
			case "session" -> 0xE1E0; // timer
			case "nearby" -> 0xE1A4; // users
			case "rotation" -> 0xE2EA; // rotate-3d
			case "cooldown" -> 0xE2B4; // swords
			case "lowhealth" -> 0xE36E; // heart-pulse
			case "durability" -> 0xE1B1; // wrench
			case "invfull" -> 0xE2C8; // backpack
			case "helditem" -> 0xE1D7; // hand
			case "xp" -> 0xE412; // sparkles
			case "nethercoords" -> 0xE529; // layers
			case "death" -> 0xE221; // skull
			case "weather" -> 0xE08E; // cloud-rain
			case "chunk" -> 0xE0E9; // grid-3x3
			case "entities" -> 0xE20E; // ghost
			case "saturation" -> 0xE25B; // drumstick
			case "arrows" -> 0xE493; // move-up-right
			case "pearl" -> 0xE345; // circle-dot
			case "distance" -> 0xE1C6; // move-horizontal
			case "lookingat" -> 0xE0BA; // eye
			case "falldist" -> 0xE1E1; // arrow-big-down
			case "air" -> 0xE654; // bubbles
			case "online" -> 0xE46E; // users-round
			case "gamemode" -> 0xE0DF; // gamepad-2
			case "date" -> 0xE063; // calendar
			default -> 0xE29C; // puzzle
		};
	}
}
