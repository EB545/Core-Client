package dev.gargclient.mixin;

import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

import net.minecraft.world.entity.Entity;

import dev.gargclient.Features;

/** While freelook or freecam is on, the mouse turns the camera instead of your player. */
@Mixin(Entity.class)
abstract class EntityTurnMixin {
	@Inject(method = "turn", at = @At("HEAD"), cancellable = true)
	private void coreclient$turnCamera(double dx, double dy, CallbackInfo ci) {
		if (Features.consumeTurn((Entity) (Object) this, dx, dy)) {
			ci.cancel();
		}
	}
}
