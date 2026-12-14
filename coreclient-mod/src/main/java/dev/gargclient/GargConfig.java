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

	// Visuals (work everywhere)
	public boolean fullbright = false;
	public boolean freelook = true;
	public boolean customOutline = false;
	public int outlineColor = 0xFF4C8BF5;
	public int outlineWidth = 2;
	public boolean customHitColor = false;
	public int hitColor = 0xFF4C8BF5;

	// Crosshair
	public boolean customCrosshair = false;
	public int crosshairStyle = 0;
	public int crosshairSize = 4;
	public int crosshairGap = 2;
	public int crosshairThickness = 1;
	public int crosshairColor = 0xFFFFFFFF;
	public boolean crosshairOutline = true;
	public boolean crosshairDot = false;

	// Singleplayer only
	public boolean fly = false;
	/** Flying speed multiplier, 1 to 5. */
	public int flySpeed = 2;

	// Anarchy (only run on servers AnarchyLock allows; all off by default)
	public boolean autoTotem = false;
	public boolean autoArmor = false;
	public boolean autoEat = false;
	public boolean noFall = false;
	public boolean noSlow = false;
	public boolean espPlayers = false;
	public boolean espStorage = false;
	public boolean espOres = false;

	public Map<String, ModuleState> modules = new LinkedHashMap<>();

	/** A saved HUD setup: which mods are on, where they sit, and the HUD style. */
	public static final class Profile {
		public Map<String, ModuleState> modules = new LinkedHashMap<>();
		public boolean background;
		public int backgroundColor;
		public int textColor;
		public int accentColor;
		public boolean textShadow;
	}

	/** Profiles by name, in the order they're listed. The current setup is always the active profile's. */
	public Map<String, Profile> profiles = new LinkedHashMap<>();
	public String profile = "Default";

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
		if (profiles != null && profile != null) {
			profiles.put(profile, snapshot());
		}
		try {
			Files.createDirectories(FILE.getParent());
			Files.writeString(FILE, GSON.toJson(this));
		} catch (IOException e) {
			GargClient.LOGGER.warn("Could not save {}", FILE, e);
		}
	}

	// ---- profiles ----

	/** Make sure the active profile exists and holds the current setup. */
	public void ensureProfiles() {
		if (profiles == null) {
			profiles = new LinkedHashMap<>();
		}
		if (profile == null || profile.isBlank()) {
			profile = "Default";
		}
		if (!profiles.containsKey(profile)) {
			profiles.put(profile, snapshot());
		}
	}

	private Profile snapshot() {
		Profile p = new Profile();
		for (Map.Entry<String, ModuleState> e : modules.entrySet()) {
			ModuleState m = e.getValue();
			p.modules.put(e.getKey(), new ModuleState(m.enabled, m.x, m.y));
		}
		p.background = background;
		p.backgroundColor = backgroundColor;
		p.textColor = textColor;
		p.accentColor = accentColor;
		p.textShadow = textShadow;
		return p;
	}

	/** Store the current setup in the active profile. */
	public void saveProfile() {
		ensureProfiles();
		profiles.put(profile, snapshot());
	}

	/** Save the current setup, then load another profile into it. */
	public void switchProfile(String name) {
		Profile target = profiles.get(name);
		if (target == null || name.equals(profile)) {
			return;
		}
		saveProfile();
		// Copy into the existing state objects: the modules hold references to them.
		for (Map.Entry<String, ModuleState> e : target.modules.entrySet()) {
			ModuleState from = e.getValue();
			ModuleState to = modules.computeIfAbsent(e.getKey(), k -> new ModuleState(from.enabled, from.x, from.y));
			to.enabled = from.enabled;
			to.x = from.x;
			to.y = from.y;
		}
		background = target.background;
		backgroundColor = target.backgroundColor;
		textColor = target.textColor;
		accentColor = target.accentColor;
		textShadow = target.textShadow;
		profile = name;
		save();
	}

	/** A new profile holding the current setup, made active. Returns its name. */
	public String newProfile() {
		saveProfile();
		int n = profiles.size() + 1;
		String name = "Profile " + n;
		while (profiles.containsKey(name)) {
			name = "Profile " + ++n;
		}
		profile = name;
		profiles.put(name, snapshot());
		save();
		return name;
	}

	/** Rename keeping its place in the list. False if the new name is empty or taken. */
	public boolean renameProfile(String from, String to) {
		String clean = to == null ? "" : to.trim();
		if (clean.isEmpty() || !profiles.containsKey(from)) {
			return false;
		}
		if (clean.equals(from)) {
			return true;
		}
		if (profiles.containsKey(clean)) {
			return false;
		}
		Map<String, Profile> renamed = new LinkedHashMap<>();
		for (Map.Entry<String, Profile> e : profiles.entrySet()) {
			renamed.put(e.getKey().equals(from) ? clean : e.getKey(), e.getValue());
		}
		profiles = renamed;
		if (profile.equals(from)) {
			profile = clean;
		}
		save();
		return true;
	}

	/** Delete a profile (never the last one). Deleting the active one switches to the first left. */
	public void deleteProfile(String name) {
		if (profiles.size() <= 1 || !profiles.containsKey(name)) {
			return;
		}
		if (name.equals(profile)) {
			String next = null;
			for (String n : profiles.keySet()) {
				if (!n.equals(name)) {
					next = n;
					break;
				}
			}
			switchProfile(next);
		}
		profiles.remove(name);
		save();
	}

	/** State for a module, created with its defaults the first time. */
	public ModuleState module(String id, boolean enabled, int x, int y) {
		return modules.computeIfAbsent(id, k -> new ModuleState(enabled, x, y));
	}
}
