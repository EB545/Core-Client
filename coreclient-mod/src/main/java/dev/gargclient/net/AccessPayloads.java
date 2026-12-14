package dev.gargclient.net;

import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.Identifier;

import net.fabricmc.fabric.api.networking.v1.PayloadTypeRegistry;

/**
 * The handshake that lets a server switch the ANARCHY modules on for its players.
 *
 * <p>On join the client sends {@link AccessRequest} with a fresh random nonce. A server running CoreClient answers
 * with {@link AccessResponse}, echoing that nonce, and sends a new response (same nonce) whenever the owner changes
 * the setting. The client only believes a response that carries the nonce of its current connection, so an answer
 * can never carry over from an older session or another server. Servers without CoreClient never answer, and the
 * modules stay locked there.
 */
public final class AccessPayloads {
	private AccessPayloads() {
	}

	public record AccessRequest(long nonce) implements CustomPacketPayload {
		public static final Type<AccessRequest> TYPE = new Type<>(Identifier.fromNamespaceAndPath("coreclient", "access_request"));
		public static final StreamCodec<RegistryFriendlyByteBuf, AccessRequest> CODEC =
				StreamCodec.composite(ByteBufCodecs.LONG, AccessRequest::nonce, AccessRequest::new);

		@Override
		public Type<AccessRequest> type() {
			return TYPE;
		}
	}

	public record AccessResponse(long nonce, boolean allowed) implements CustomPacketPayload {
		public static final Type<AccessResponse> TYPE = new Type<>(Identifier.fromNamespaceAndPath("coreclient", "access_response"));
		public static final StreamCodec<RegistryFriendlyByteBuf, AccessResponse> CODEC = StreamCodec.composite(
				ByteBufCodecs.LONG, AccessResponse::nonce, ByteBufCodecs.BOOL, AccessResponse::allowed, AccessResponse::new);

		@Override
		public Type<AccessResponse> type() {
			return TYPE;
		}
	}

	private static boolean registered;

	/** Called from the common entrypoint, on both clients and servers. */
	public static void register() {
		if (registered) {
			return;
		}
		registered = true;
		PayloadTypeRegistry.serverboundPlay().register(AccessRequest.TYPE, AccessRequest.CODEC);
		PayloadTypeRegistry.clientboundPlay().register(AccessResponse.TYPE, AccessResponse.CODEC);
	}
}
