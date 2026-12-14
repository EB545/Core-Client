package dev.gargclient;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import com.mojang.blaze3d.platform.InputConstants;

import net.minecraft.client.DeltaTracker;
import net.minecraft.client.KeyMapping;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.resources.Identifier;
import net.minecraft.world.InteractionResult;

import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientLifecycleEvents;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.fabricmc.fabric.api.client.keymapping.v1.KeyMappingHelper;
import net.fabricmc.fabric.api.client.rendering.v1.hud.HudElementRegistry;
import net.fabricmc.fabric.api.client.rendering.v1.hud.VanillaHudElements;
import net.fabricmc.fabric.api.client.rendering.v1.level.LevelRenderEvents;
import net.fabricmc.fabric.api.event.player.AttackEntityCallback;

import dev.gargclient.anarchy.Anarchy;
import dev.gargclient.anarchy.Esp;
import dev.gargclient.anarchy.ServerGrant;
import dev.gargclient.module.HudModule;
import dev.gargclient.module.Modules;
import dev.gargclient.screen.HudEditorScreen;
import dev.gargclient.screen.ModMenuScreen;

public final class GargClient implements ClientModInitializer {
	public static final String MOD_ID = "coreclient";
	public static final Logger LOGGER = LoggerFactory.getLogger(MOD_ID);

	private static final KeyMapping.Category CATEGORY =
			KeyMapping.Category.register(Identifier.fromNamespaceAndPath(MOD_ID, "main"));

	private static KeyMapping editorKey;
	private static KeyMapping zoomKey;
	private static KeyMapping sprintKey;
	private static KeyMapping sneakKey;
	private static KeyMapping freelookKey;
	private static KeyMapping freecamKey;
	private static KeyMapping flyKey;
	private static KeyMapping fullbrightKey;

	// Zoom restores these when the key is released.
	private static boolean zooming;
	private static int savedFov;
	private static boolean savedSmooth;

	@Override
	public void onInitializeClient() {
		GargConfig.get();
		Modules.init();
		ServerGrant.init();
		Modules.log();

		editorKey = KeyMappingHelper.registerKeyMapping(new KeyMapping(
				"key.coreclient.editor", InputConstants.Type.KEYSYM, InputConstants.KEY_RSHIFT, CATEGORY));
		zoomKey = KeyMappingHelper.registerKeyMapping(new KeyMapping(
				"key.coreclient.zoom", InputConstants.Type.KEYSYM, InputConstants.KEY_C, CATEGORY));
		sprintKey = KeyMappingHelper.registerKeyMapping(new KeyMapping(
				"key.coreclient.toggle_sprint", InputConstants.Type.KEYSYM, InputConstants.KEY_V, CATEGORY));
		// Unbound by default (-1): set a key for it in Controls.
		sneakKey = KeyMappingHelper.registerKeyMapping(new KeyMapping(
				"key.coreclient.toggle_sneak", InputConstants.Type.KEYSYM, -1, CATEGORY));
		freelookKey = KeyMappingHelper.registerKeyMapping(new KeyMapping(
				"key.coreclient.freelook", InputConstants.Type.KEYSYM, InputConstants.KEY_LALT, CATEGORY));
		freecamKey = KeyMappingHelper.registerKeyMapping(new KeyMapping(
				"key.coreclient.freecam", InputConstants.Type.KEYSYM, InputConstants.KEY_F4, CATEGORY));
		flyKey = KeyMappingHelper.registerKeyMapping(new KeyMapping(
				"key.coreclient.fly", InputConstants.Type.KEYSYM, -1, CATEGORY));
		fullbrightKey = KeyMappingHelper.registerKeyMapping(new KeyMapping(
				"key.coreclient.fullbright", InputConstants.Type.KEYSYM, -1, CATEGORY));

		// Custom crosshair (falls back to vanilla's when it's off) and block outline.
		HudElementRegistry.replaceElement(VanillaHudElements.CROSSHAIR, Features::crosshairElement);
		LevelRenderEvents.BEFORE_BLOCK_OUTLINE.register(Features::blockOutline);
		LevelRenderEvents.END_MAIN.register(Esp::render);

		HudElementRegistry.attachElementBefore(
				VanillaHudElements.CHAT, Identifier.fromNamespaceAndPath(MOD_ID, "hud"), GargClient::extractHud);

		ClientTickEvents.END_CLIENT_TICK.register(GargClient::tick);

		// Reach + combo: this event also fires on the client when you hit something.
		AttackEntityCallback.EVENT.register((player, level, hand, entity, hit) -> {
			Minecraft mc = Minecraft.getInstance();
			if (mc.player != null && player == mc.player) {
				CombatTracker.onAttack(mc.player, entity);
			}
			return InteractionResult.PASS;
		});
		ClientLifecycleEvents.CLIENT_STOPPING.register(mc -> {
			stopZoom(mc);
			GargConfig.get().save();
		});
	}

	private static void tick(Minecraft mc) {
		GargConfig cfg = GargConfig.get();
		CombatTracker.tick(mc);

		boolean freecamPressed = false;
		while (freecamKey.consumeClick()) {
			freecamPressed = !freecamPressed;
		}
		boolean flyPressed = false;
		while (flyKey.consumeClick()) {
			flyPressed = !flyPressed;
		}
		boolean fullbrightPressed = false;
		while (fullbrightKey.consumeClick()) {
			fullbrightPressed = !fullbrightPressed;
		}
		Features.tick(mc, freelookKey.isDown(), freecamPressed, flyPressed, fullbrightPressed);
		Anarchy.tick(mc);
		Esp.tick(mc);

		while (editorKey.consumeClick()) {
			if (mc.screen == null) {
				mc.setScreen(new ModMenuScreen());
			}
		}

		while (sprintKey.consumeClick()) {
			if (cfg.toggleSprint) {
				cfg.sprintToggled = !cfg.sprintToggled;
				if (!cfg.sprintToggled) {
					mc.options.keySprint.setDown(false);
				}
				cfg.save();
			}
		}
		if (cfg.toggleSprint && cfg.sprintToggled && mc.player != null && mc.screen == null) {
			mc.options.keySprint.setDown(true);
		}

		while (sneakKey.consumeClick()) {
			if (cfg.toggleSneak) {
				cfg.sneakToggled = !cfg.sneakToggled;
				if (!cfg.sneakToggled) {
					mc.options.keyShift.setDown(false);
				}
			}
		}
		if (cfg.toggleSneak && cfg.sneakToggled && mc.player != null && mc.screen == null) {
			mc.options.keyShift.setDown(true);
		}

		// Zoom: lower the FOV while held (vanilla's lowest is 30) and smooth the camera.
		if (zoomKey.isDown() && mc.screen == null) {
			if (!zooming) {
				zooming = true;
				savedFov = mc.options.fov().get();
				savedSmooth = mc.options.smoothCamera;
				mc.options.fov().set(Math.max(30, Math.min(110, cfg.zoomFov)));
				if (cfg.smoothZoom) {
					mc.options.smoothCamera = true;
				}
			}
		} else {
			stopZoom(mc);
		}
	}

	private static void stopZoom(Minecraft mc) {
		if (zooming) {
			zooming = false;
			mc.options.fov().set(savedFov);
			mc.options.smoothCamera = savedSmooth;
		}
	}

	private static void extractHud(GuiGraphicsExtractor graphics, DeltaTracker delta) {
		Minecraft mc = Minecraft.getInstance();
		CpsTracker.sample(mc);
		if (mc.options.hideGui || mc.player == null || mc.screen instanceof HudEditorScreen) {
			return;
		}
		for (HudModule m : Modules.ALL) {
			if (m.state.enabled && m.hasContent(mc)) {
				m.draw(graphics, mc, m.clampedX(mc), m.clampedY(mc), false);
			}
		}
	}
}
