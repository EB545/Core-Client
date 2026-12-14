package dev.gargclient.mixin;

import org.spongepowered.asm.mixin.Final;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Shadow;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

import net.minecraft.client.renderer.texture.DynamicTexture;
import net.minecraft.client.renderer.texture.OverlayTexture;

import dev.gargclient.Features;

/** Remembers the hurt-tint texture so the hit colour can be changed. */
@Mixin(OverlayTexture.class)
abstract class OverlayTextureMixin {
	@Shadow
	@Final
	private DynamicTexture texture;

	@Inject(method = "<init>", at = @At("TAIL"))
	private void coreclient$rememberTexture(CallbackInfo ci) {
		Features.overlayTexture = texture;
		Features.applyHitColor();
	}
}
