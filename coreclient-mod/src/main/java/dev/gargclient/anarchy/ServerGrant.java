package dev.gargclient.anarchy;

import java.security.SecureRandom;

import net.fabricmc.fabric.api.client.networking.v1.ClientPlayConnectionEvents;
import net.fabricmc.fabric.api.client.networking.v1.ClientPlayNetworking;

import dev.gargclient.net.AccessPayloads.AccessRequest;
import dev.gargclient.net.AccessPayloads.AccessResponse;

/**
 * Client half of the permission system: asks the server on every join and keeps its latest answer.
 * Nothing here can be set from the client: the only way to "allowed" is a response from the server you're on,
 * carrying this connection's nonce. Leaving the server forgets it.
 */
public final class ServerGrant {
	private ServerGrant() {
	}

	private static final SecureRandom RANDOM = new SecureRandom();
	private static volatile long nonce;
	private static volatile boolean allowed;

	public static boolean allowed() {
		return allowed;
	}

	public static void init() {
		ClientPlayNetworking.registerGlobalReceiver(AccessResponse.TYPE, (payload, ctx) -> {
			if (nonce != 0 && payload.nonce() == nonce) {
				allowed = payload.allowed();
			}
		});
		ClientPlayConnectionEvents.JOIN.register((handler, sender, mc) -> {
			allowed = false;
			long n;
			do {
				n = RANDOM.nextLong();
			} while (n == 0);
			nonce = n;
			if (ClientPlayNetworking.canSend(AccessRequest.TYPE)) {
				ClientPlayNetworking.send(new AccessRequest(n));
			}
		});
		ClientPlayConnectionEvents.DISCONNECT.register((handler, mc) -> reset());
	}

	private static void reset() {
		allowed = false;
		nonce = 0;
	}
}
