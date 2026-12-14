package dev.gargclient.server;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.mojang.brigadier.arguments.BoolArgumentType;

import net.minecraft.commands.Commands;
import net.minecraft.network.chat.Component;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerPlayer;

import net.fabricmc.api.ModInitializer;
import net.fabricmc.fabric.api.command.v2.CommandRegistrationCallback;
import net.fabricmc.fabric.api.networking.v1.ServerPlayConnectionEvents;
import net.fabricmc.fabric.api.networking.v1.ServerPlayNetworking;
import net.fabricmc.loader.api.FabricLoader;

import dev.gargclient.net.AccessPayloads;
import dev.gargclient.net.AccessPayloads.AccessRequest;
import dev.gargclient.net.AccessPayloads.AccessResponse;

/**
 * Server half of the permission system. Runs on dedicated servers and in singleplayer.
 *
 * <p>The owner flips one setting, "Allow on server", with {@code /coreclient allow true|false}. It is saved to
 * config/coreclient-server.json, so it survives restarts and reconnects, and every connected CoreClient player gets
 * the new answer straight away.
 */
public final class CoreServer implements ModInitializer {
	private static final Logger LOGGER = LoggerFactory.getLogger("coreclient-server");
	private static final Gson GSON = new GsonBuilder().setPrettyPrinting().create();
	private static final Path FILE = FabricLoader.getInstance().getConfigDir().resolve("coreclient-server.json");

	/** What's saved on disk. */
	private static final class Settings {
		boolean allowOnServer = false;
	}

	private static Settings settings = new Settings();
	/** Each connected CoreClient player's handshake nonce. */
	private static final Map<UUID, Long> nonces = new ConcurrentHashMap<>();

	@Override
	public void onInitialize() {
		AccessPayloads.register();
		load();

		ServerPlayNetworking.registerGlobalReceiver(AccessRequest.TYPE, (payload, ctx) -> {
			ServerPlayer player = ctx.player();
			nonces.put(player.getUUID(), payload.nonce());
			ServerPlayNetworking.send(player, new AccessResponse(payload.nonce(), settings.allowOnServer));
		});
		ServerPlayConnectionEvents.DISCONNECT.register((handler, server) -> nonces.remove(handler.getPlayer().getUUID()));

		CommandRegistrationCallback.EVENT.register((dispatcher, context, selection) -> dispatcher.register(
				Commands.literal("coreclient")
						.requires(Commands.hasPermission(Commands.LEVEL_OWNERS))
						.then(Commands.literal("allow")
								.executes(c -> {
									c.getSource().sendSuccess(() -> Component.literal("CoreClient anarchy modules: "
											+ (settings.allowOnServer ? "allowed on this server" : "not allowed on this server")), false);
									return 1;
								})
								.then(Commands.argument("allowed", BoolArgumentType.bool())
										.executes(c -> {
											boolean allow = BoolArgumentType.getBool(c, "allowed");
											setAllowed(c.getSource().getServer(), allow);
											c.getSource().sendSuccess(() -> Component.literal("CoreClient anarchy modules are now "
													+ (allow ? "allowed" : "not allowed") + " on this server"), true);
											return 1;
										})))));
	}

	public static boolean allowed() {
		return settings.allowOnServer;
	}

	/** Change the setting, save it and tell every connected CoreClient player at once. */
	public static void setAllowed(MinecraftServer server, boolean allow) {
		settings.allowOnServer = allow;
		save();
		for (ServerPlayer p : server.getPlayerList().getPlayers()) {
			Long nonce = nonces.get(p.getUUID());
			if (nonce != null && ServerPlayNetworking.canSend(p, AccessResponse.TYPE)) {
				ServerPlayNetworking.send(p, new AccessResponse(nonce, allow));
			}
		}
	}

	private static void load() {
		if (!Files.exists(FILE)) {
			save();
			return;
		}
		try {
			Settings s = GSON.fromJson(Files.readString(FILE), Settings.class);
			if (s != null) {
				settings = s;
			}
		} catch (Exception e) {
			LOGGER.warn("Could not read {}, anarchy modules stay not allowed", FILE, e);
			settings = new Settings();
		}
	}

	private static void save() {
		try {
			Files.createDirectories(FILE.getParent());
			Files.writeString(FILE, GSON.toJson(settings));
		} catch (IOException e) {
			LOGGER.warn("Could not save {}", FILE, e);
		}
	}
}
