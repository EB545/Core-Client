package dev.gargclient;

import com.mojang.blaze3d.platform.NativeImage;
import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;

import net.minecraft.client.CameraType;
import net.minecraft.client.DeltaTracker;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.player.LocalPlayer;
import net.minecraft.client.renderer.ShapeRenderer;
import net.minecraft.client.renderer.rendertype.RenderTypes;
import net.minecraft.client.renderer.state.level.BlockOutlineRenderState;
import net.minecraft.client.renderer.texture.DynamicTexture;
import net.minecraft.client.server.IntegratedServer;
import net.minecraft.core.BlockPos;
import net.minecraft.network.chat.Component;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.util.Mth;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.phys.Vec3;

import net.fabricmc.fabric.api.client.rendering.v1.hud.HudElement;
import net.fabricmc.fabric.api.client.rendering.v1.level.LevelRenderContext;

import dev.gargclient.screen.CrosshairShape;

/**
 * Freelook, freecam, singleplayer fly, fullbright, block outline, hit colour and the custom crosshair.
 * Fly only runs in singleplayer, freecam in singleplayer and where the anarchy lock is open; everything else is visual and works anywhere.
 */
public final class Features {
	private Features() {
	}

	private static final float VANILLA_FLY_SPEED = 0.05f;
	private static final int VANILLA_HIT = 0xB2FF0000;

	// ---- freelook: look around without turning, in third person ----
	private static boolean freelooking;
	private static float freeYaw;
	private static float freePitch;
	private static CameraType cameraBeforeFreelook;

	// ---- freecam: fly the camera away from your player (singleplayer) ----
	private static boolean freecam;
	private static Vec3 camPos = Vec3.ZERO;
	private static Vec3 camPrev = Vec3.ZERO;
	private static float camYaw;
	private static float camPitch;

	// ---- fly (singleplayer) ----
	private static LocalPlayer flyAppliedTo;
	private static boolean flyApplied;
	private static int flySpeedApplied;

	/** The hurt-overlay texture, set by OverlayTextureMixin when the game creates it. */
	public static DynamicTexture overlayTexture;

	public static boolean freecamActive() {
		return freecam;
	}

	public static boolean freelookActive() {
		return freelooking;
	}

	/** Called every client tick. */
	public static void tick(Minecraft mc, boolean freelookKeyDown, boolean freecamPressed, boolean flyPressed, boolean fullbrightPressed) {
		GargConfig cfg = GargConfig.get();
		LocalPlayer player = mc.player;

		if (fullbrightPressed) {
			cfg.fullbright = !cfg.fullbright;
			cfg.save();
			actionBar(mc, "Fullbright " + (cfg.fullbright ? "on" : "off"));
		}
		if (flyPressed) {
			if (mc.hasSingleplayerServer()) {
				cfg.fly = !cfg.fly;
				cfg.save();
				actionBar(mc, "Fly " + (cfg.fly ? "on" : "off"));
			} else {
				actionBar(mc, "Fly only works in singleplayer");
			}
		}

		// Freelook: held key, normal gameplay only.
		boolean wantFreelook = cfg.freelook && freelookKeyDown && player != null && mc.screen == null && !freecam;
		if (wantFreelook && !freelooking) {
			freelooking = true;
			freeYaw = player.getYRot();
			freePitch = player.getXRot();
			cameraBeforeFreelook = mc.options.getCameraType();
			if (cameraBeforeFreelook.isFirstPerson()) {
				mc.options.setCameraType(CameraType.THIRD_PERSON_BACK);
			}
		} else if (!wantFreelook && freelooking) {
			freelooking = false;
			if (cameraBeforeFreelook != null) {
				mc.options.setCameraType(cameraBeforeFreelook);
			}
		}

		// Freecam: toggled, singleplayer only, off as soon as that stops being true.
		if (freecamPressed) {
			if (freecam) {
				freecam = false;
			} else if (player != null && freecamAllowed(mc)) {
				freecam = true;
				camPos = mc.gameRenderer.getMainCamera().position();
				camPrev = camPos;
				camYaw = player.getYRot();
				camPitch = player.getXRot();
			} else if (player != null) {
				actionBar(mc, "Freecam only works in singleplayer and on anarchy servers");
			}
		}
		if (freecam && (player == null || !freecamAllowed(mc))) {
			freecam = false;
		}
		if (freecam) {
			moveFreecam(mc);
		}

		syncFly(mc, cfg);
	}

	private static boolean freecamAllowed(Minecraft mc) {
		return mc.hasSingleplayerServer() || dev.gargclient.anarchy.AnarchyLock.unlocked();
	}

	private static void actionBar(Minecraft mc, String text) {
		if (mc.player != null) {
			mc.player.sendOverlayMessage(Component.literal(text));
		}
	}

	private static void moveFreecam(Minecraft mc) {
		camPrev = camPos;
		double forward = (mc.options.keyUp.isDown() ? 1 : 0) - (mc.options.keyDown.isDown() ? 1 : 0);
		double strafe = (mc.options.keyLeft.isDown() ? 1 : 0) - (mc.options.keyRight.isDown() ? 1 : 0);
		double up = (mc.options.keyJump.isDown() ? 1 : 0) - (mc.options.keyShift.isDown() ? 1 : 0);
		double speed = mc.options.keySprint.isDown() ? 1.4 : 0.6;
		float yaw = camYaw * Mth.DEG_TO_RAD;
		float pitch = camPitch * Mth.DEG_TO_RAD;
		// Forward follows where the camera looks, up and down included.
		double fx = -Mth.sin(yaw) * Mth.cos(pitch);
		double fy = -Mth.sin(pitch);
		double fz = Mth.cos(yaw) * Mth.cos(pitch);
		double sx = Mth.cos(yaw);
		double sz = Mth.sin(yaw);
		Vec3 move = new Vec3(fx * forward + sx * strafe, fy * forward + up, fz * forward + sz * strafe);
		if (move.lengthSqr() > 1.0E-6) {
			camPos = camPos.add(move.normalize().scale(speed));
		}
	}

	/** Camera position between the last two ticks. */
	public static Vec3 freecamPos(float partialTick) {
		return camPrev.lerp(camPos, partialTick);
	}

	public static float freecamYaw() {
		return camYaw;
	}

	public static float freecamPitch() {
		return camPitch;
	}

	/** Mouse turning: rotate the free camera instead of the player while freelook or freecam is on. */
	public static boolean consumeTurn(Entity entity, double dx, double dy) {
		Minecraft mc = Minecraft.getInstance();
		if (entity != mc.player) {
			return false;
		}
		if (freecam) {
			camYaw += (float) dx * 0.15f;
			camPitch = Mth.clamp(camPitch + (float) dy * 0.15f, -90f, 90f);
			return true;
		}
		if (freelooking) {
			freeYaw += (float) dx * 0.15f;
			freePitch = Mth.clamp(freePitch + (float) dy * 0.15f, -90f, 90f);
			return true;
		}
		return false;
	}

	/** The camera's yaw for an entity: the free one while freelooking. */
	public static float cameraYaw(Entity entity, float normal) {
		return freelooking && entity == Minecraft.getInstance().player ? freeYaw : normal;
	}

	public static float cameraPitch(Entity entity, float normal) {
		return freelooking && entity == Minecraft.getInstance().player ? freePitch : normal;
	}

	// ---- fly ----

	/** Apply fly and fly speed on the singleplayer server, only when something changed. */
	private static void syncFly(Minecraft mc, GargConfig cfg) {
		LocalPlayer player = mc.player;
		IntegratedServer server = mc.getSingleplayerServer();
		if (player == null || server == null) {
			flyAppliedTo = null;
			return;
		}
		boolean want = cfg.fly;
		int speed = Mth.clamp(cfg.flySpeed, 1, 5);
		if (player == flyAppliedTo && want == flyApplied && speed == flySpeedApplied) {
			return;
		}
		boolean wasOn = flyApplied && player == flyAppliedTo;
		flyAppliedTo = player;
		flyApplied = want;
		flySpeedApplied = speed;
		if (!want && !wasOn) {
			return; // never touched this player's abilities, leave them alone
		}
		java.util.UUID id = player.getUUID();
		server.execute(() -> {
			ServerPlayer sp = server.getPlayerList().getPlayer(id);
			if (sp == null) {
				return;
			}
			boolean naturalFlight = sp.isCreative() || sp.isSpectator();
			if (want) {
				sp.getAbilities().mayfly = true;
				sp.getAbilities().setFlyingSpeed(VANILLA_FLY_SPEED * speed);
			} else {
				sp.getAbilities().setFlyingSpeed(VANILLA_FLY_SPEED);
				if (!naturalFlight) {
					sp.getAbilities().mayfly = false;
					sp.getAbilities().flying = false;
				}
			}
			sp.onUpdateAbilities();
		});
	}

	// ---- fullbright ----

	public static boolean fullbright() {
		return GargConfig.get().fullbright;
	}

	// ---- hit colour ----

	/** Recolour the red hurt overlay (or put the vanilla red back). Call on the render thread. */
	public static void applyHitColor() {
		DynamicTexture texture = overlayTexture;
		if (texture == null) {
			return;
		}
		GargConfig cfg = GargConfig.get();
		int color = cfg.customHitColor ? (0xB2 << 24) | (cfg.hitColor & 0x00FFFFFF) : VANILLA_HIT;
		NativeImage pixels = texture.getPixels();
		if (pixels == null) {
			return;
		}
		// Rows 0-7 hold the hurt tint; rows 8-15 are the white flash, left alone.
		for (int y = 0; y < 8; y++) {
			for (int x = 0; x < 16; x++) {
				pixels.setPixel(x, y, color);
			}
		}
		texture.upload();
	}

	// ---- block outline ----

	/** Fabric's BEFORE_BLOCK_OUTLINE: draw our own outline and return false, or let vanilla draw it. */
	public static boolean blockOutline(LevelRenderContext ctx, BlockOutlineRenderState state) {
		GargConfig cfg = GargConfig.get();
		if (!cfg.customOutline || state == null) {
			return true;
		}
		Vec3 cam = ctx.levelState().cameraRenderState.pos;
		BlockPos pos = state.pos();
		PoseStack pose = ctx.poseStack();
		VertexConsumer lines = ctx.bufferSource().getBuffer(RenderTypes.lines());
		ShapeRenderer.renderShape(pose, lines, state.shape(), pos.getX() - cam.x, pos.getY() - cam.y, pos.getZ() - cam.z,
				cfg.outlineColor, Mth.clamp(cfg.outlineWidth, 1, 6));
		return false;
	}

	// ---- crosshair ----

	public static CrosshairShape.Settings crosshair() {
		GargConfig cfg = GargConfig.get();
		return new CrosshairShape.Settings(cfg.crosshairStyle, cfg.crosshairSize, cfg.crosshairGap,
				cfg.crosshairThickness, cfg.crosshairColor, cfg.crosshairOutline, cfg.crosshairDot);
	}

	/** Wraps the vanilla crosshair: draws ours when the custom crosshair is on. */
	public static HudElement crosshairElement(HudElement vanilla) {
		return (GuiGraphicsExtractor g, DeltaTracker delta) -> {
			if (!GargConfig.get().customCrosshair) {
				vanilla.extractRenderState(g, delta);
				return;
			}
			Minecraft mc = Minecraft.getInstance();
			if (freecam || mc.player == null || !mc.options.getCameraType().isFirstPerson()) {
				return;
			}
			int cx = mc.getWindow().getGuiScaledWidth() / 2;
			int cy = mc.getWindow().getGuiScaledHeight() / 2;
			CrosshairShape.draw(g::fill, cx, cy, crosshair());
		};
	}
}
