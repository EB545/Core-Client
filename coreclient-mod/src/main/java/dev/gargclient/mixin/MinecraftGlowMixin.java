package dev.gargclient.mixin;

import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

import net.minecraft.client.Minecraft;
import net.minecraft.world.entity.Entity;

import dev.gargclient.anarchy.Esp;

/** Player ESP: other players get the glowing outline, which shows through walls. */
@Mixin(Minecraft.class)
public abstract class MinecraftGlowMixin {
	@Inject(method = "shouldEntityAppearGlowing", at = @At("HEAD"), cancellable = true)
	private void coreclient$espGlow(Entity entity, CallbackInfoReturnable<Boolean> cir) {
		if (Esp.glow(entity)) {
			cir.setReturnValue(true);
		}
	}
}
