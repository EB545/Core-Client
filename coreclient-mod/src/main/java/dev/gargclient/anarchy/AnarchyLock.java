package dev.gargclient.anarchy;

import java.util.List;
import java.util.Locale;

import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ServerData;
import net.minecraft.server.permissions.Permissions;

/**
 * Decides where the ANARCHY modules may run. They unlock only:
 * <ul>
 * <li>in singleplayer,</li>
 * <li>on a server whose owner turned on "Allow on server" (the server's own answer, see {@link ServerGrant}),</li>
 * <li>on a known anarchy server (address equal to, or ending in, one of {@link #SERVERS}),</li>
 * <li>on a server whose server-list description (MOTD) says "anarchy",</li>
 * <li>on a server where you are an operator (your own server).</li>
 * </ul>
 * Everywhere else they stay off. There is deliberately no way to add addresses from the game.
 */
public final class AnarchyLock {
	private AnarchyLock() {
	}

	/** Known anarchy servers. Subdomains count too (play.6b6t.org, mc.2b2t.org). */
	public static final List<String> SERVERS = List.of("2b2t.org", "9b9t.com", "6b6t.org", "10b10t.com", "8b8t.me");

	private static long checkedTick = -1;
	private static String reason;

	/** Null when locked, otherwise a short reason ("2b2t.org", "you're op here", ...). */
	public static String reason() {
		Minecraft mc = Minecraft.getInstance();
		long t = mc.level == null ? -2 : mc.level.getGameTime();
		if (t != checkedTick) {
			checkedTick = t;
			reason = compute(mc);
		}
		return reason;
	}

	public static boolean unlocked() {
		return reason() != null;
	}

	private static String compute(Minecraft mc) {
		if (mc.player == null) {
			return null;
		}
		if (mc.hasSingleplayerServer()) {
			return "singleplayer";
		}
		if (ServerGrant.allowed()) {
			return "allowed by this server";
		}
		ServerData server = mc.getCurrentServer();
		if (server != null) {
			String host = host(server.ip);
			for (String s : SERVERS) {
				if (host.equals(s) || host.endsWith("." + s)) {
					return s;
				}
			}
			if (server.motd != null && server.motd.getString().toLowerCase(Locale.ROOT).contains("anarchy")) {
				return "the server says it's anarchy";
			}
		}
		if (mc.player.permissions().hasPermission(Permissions.COMMANDS_GAMEMASTER)) {
			return "you're op here";
		}
		return null;
	}

	/** "Play.6B6T.org:25565" -> "play.6b6t.org". */
	static String host(String address) {
		if (address == null) {
			return "";
		}
		String h = address.trim().toLowerCase(Locale.ROOT);
		if (h.startsWith("[")) {
			int end = h.indexOf(']');
			return end > 0 ? h.substring(1, end) : h;
		}
		int colon = h.lastIndexOf(':');
		if (colon >= 0 && h.indexOf(':') == colon) {
			h = h.substring(0, colon);
		}
		while (h.endsWith(".")) {
			h = h.substring(0, h.length() - 1);
		}
		return h;
	}
}
