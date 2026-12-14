package dev.gargclient;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.LinkedHashMap;
import java.util.Map;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;

import net.fabricmc.loader.api.FabricLoader;

/** Saved to config/coreclient.json (older versions used config/gargclient.json). */
public final class GargConfig {
	private static final Gson GSON = new GsonBuilder().setPrettyPrinting().create();
	private static final Path FILE = FabricLoader.getInstance().getConfigDir().resolve("coreclient.json");
	private static final Path OLD_FILE = FabricLoader.getInstance().getConfigDir().resolve("gargclient.json");

	public static final class ModuleState {
		public boolean enabled = true;
		public int x;
		public int y;

		public ModuleState() {
		}

		public ModuleState(boolean enabled, int x, int y) {
			this.enabled = enabled;
			this.x = x;
			this.y = y;
		}
	}

	// Style
	public boolean background = true;
	public int backgroundColor = 0x6F000000;
	public int textColor = 0xFFFFFFFF;
	public int accentColor = 0xFF4C8BF5;
	public boolean textShadow = true;

	// Features
	public boolean toggleSprint = true;
	/** Whether toggle sprint is currently on (remembered between sessions). */
	public boolean sprintToggled = false;
	public boolean toggleSneak = true;
	/** Whether toggle sneak is currently on. Not remembered: you always start standing. */
	public transient boolean sneakToggled = false;
	/** FOV used while zooming (vanilla allows 30-110). */
	public int zoomFov = 30;
	public boolean smoothZoom = true;

	public Map<String, ModuleState> modules = new LinkedHashMap<>();

	private static GargConfig instance;

	public static GargConfig get() {
		if (instance == null) {
			instance = load();
		}
		return instance;
	}

	private static GargConfig load() {
		// Keep the HUD layout from when the mod was called GargClient.
		Path from = Files.exists(FILE) ? FILE : OLD_FILE;
		if (Files.exists(from)) {
			try {
				GargConfig cfg = GSON.fromJson(Files.readString(from), GargConfig.class);
				if (cfg != null) {
					if (cfg.modules == null) {
						cfg.modules = new LinkedHashMap<>();
					}
					return cfg;
				}
			} catch (Exception e) {
				GargClient.LOGGER.warn("Could not read {}, using defaults", from, e);
			}
		}
		return new GargConfig();
	}

	public void save() {
		try {
			Files.createDirectories(FILE.getParent());
			Files.writeString(FILE, GSON.toJson(this));
		} catch (IOException e) {
			GargClient.LOGGER.warn("Could not save {}", FILE, e);
		}
	}

	/** State for a module, created with its defaults the first time. */
	public ModuleState module(String id, boolean enabled, int x, int y) {
		return modules.computeIfAbsent(id, k -> new ModuleState(enabled, x, y));
	}
}
