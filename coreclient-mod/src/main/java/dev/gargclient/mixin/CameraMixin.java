package dev.gargclient.mixin;

import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Shadow;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

import com.llamalad7.mixinextras.injector.wrapoperation.Operation;
import com.llamalad7.mixinextras.injector.wrapoperation.WrapOperation;

import net.minecraft.client.Camera;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.phys.Vec3;

import dev.gargclient.Features;

/** Freelook swaps in a free rotation; freecam moves the whole camera away from the player. */
@Mixin(Camera.class)
abstract class CameraMixin {
	@Shadow
	private boolean detached;

	@Shadow
	protected abstract void setRotation(float yRot, float xRot);

	@Shadow
	protected abstract void setPosition(Vec3 pos);

	@WrapOperation(method = "alignWithEntity",
			at = @At(value = "INVOKE", target = "Lnet/minecraft/world/entity/Entity;getViewYRot(F)F"))
	private float coreclient$freelookYaw(Entity entity, float partialTick, Operation<Float> original) {
		return Features.cameraYaw(entity, original.call(entity, partialTick));
	}

	@WrapOperation(method = "alignWithEntity",
			at = @At(value = "INVOKE", target = "Lnet/minecraft/world/entity/Entity;getViewXRot(F)F"))
	private float coreclient$freelookPitch(Entity entity, float partialTick, Operation<Float> original) {
		return Features.cameraPitch(entity, original.call(entity, partialTick));
	}

	@Inject(method = "alignWithEntity", at = @At("TAIL"))
	private void coreclient$freecam(float partialTick, CallbackInfo ci) {
		if (Features.freecamActive()) {
			setPosition(Features.freecamPos(partialTick));
			setRotation(Features.freecamYaw(), Features.freecamPitch());
			// Detached, so your own player is drawn where you left it.
			detached = true;
		}
	}
}
