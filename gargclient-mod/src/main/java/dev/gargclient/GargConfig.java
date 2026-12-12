package dev.gargclient;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.LinkedHashMap;
import java.util.Map;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;

import net.fabricmc.loader.api.FabricLoader;

/** Saved to config/gargclient.json. */
public final class GargConfig {
	private static final Gson GSON = new GsonBuilder().setPrettyPrinting().create();
	private static final Path FILE = FabricLoader.getInstance().getConfigDir().resolve("gargclient.json");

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
	public int accentColor = 0xFF55FFFF;
	public boolean textShadow = true;

	// Features
	public boolean toggleSprint = true;
	/** Whether toggle sprint is currently on (remembered between sessions). */
	public boolean sprintToggled = false;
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
		if (Files.exists(FILE)) {
			try {
				GargConfig cfg = GSON.fromJson(Files.readString(FILE), GargConfig.class);
				if (cfg != null) {
					if (cfg.modules == null) {
						cfg.modules = new LinkedHashMap<>();
					}
					return cfg;
				}
			} catch (Exception e) {
				GargClient.LOGGER.warn("Could not read {}, using defaults", FILE, e);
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
