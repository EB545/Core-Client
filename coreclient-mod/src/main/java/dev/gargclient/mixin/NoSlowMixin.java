package dev.gargclient.mixin;

import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

import net.minecraft.client.player.LocalPlayer;

import dev.gargclient.GargConfig;
import dev.gargclient.anarchy.AnarchyLock;

/** No slow: full speed (and sprinting) while eating, drinking, blocking or drawing a bow. */
@Mixin(LocalPlayer.class)
public abstract class NoSlowMixin {
	@Inject(method = "itemUseSpeedMultiplier", at = @At("HEAD"), cancellable = true)
	private void coreclient$noSlowSpeed(CallbackInfoReturnable<Float> cir) {
		if (coreclient$active()) {
			cir.setReturnValue(1.0f);
		}
	}

	@Inject(method = "isSlowDueToUsingItem", at = @At("HEAD"), cancellable = true)
	private void coreclient$noSlowSprint(CallbackInfoReturnable<Boolean> cir) {
		if (coreclient$active()) {
			cir.setReturnValue(false);
		}
	}

	private static boolean coreclient$active() {
		return GargConfig.get().noSlow && AnarchyLock.unlocked();
	}
}
