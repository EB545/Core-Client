package dev.gargclient.mixin;

import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

import net.minecraft.client.renderer.LightmapRenderStateExtractor;
import net.minecraft.client.renderer.state.LightmapRenderState;

import dev.gargclient.Features;

/** Fullbright: light the world as if night vision were at full strength. Your brightness setting is untouched. */
@Mixin(LightmapRenderStateExtractor.class)
abstract class LightmapMixin {
	@Inject(method = "extract", at = @At("TAIL"))
	private void coreclient$fullbright(LightmapRenderState state, float partialTick, CallbackInfo ci) {
		if (Features.fullbright()) {
			state.nightVisionEffectIntensity = 1.0f;
			state.brightness = Math.max(state.brightness, 1.0f);
		}
	}
}
