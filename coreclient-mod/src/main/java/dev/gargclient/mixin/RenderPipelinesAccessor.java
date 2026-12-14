package dev.gargclient.mixin;

import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.gen.Accessor;

import com.mojang.blaze3d.pipeline.RenderPipeline;

import net.minecraft.client.renderer.RenderPipelines;

/** Gives ESP the snippet Minecraft builds its line pipelines from. */
@Mixin(RenderPipelines.class)
public interface RenderPipelinesAccessor {
	@Accessor("LINES_SNIPPET")
	static RenderPipeline.Snippet coreclient$linesSnippet() {
		throw new AssertionError();
	}
}
