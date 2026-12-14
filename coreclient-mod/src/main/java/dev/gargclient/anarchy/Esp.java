package dev.gargclient.anarchy;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.function.Predicate;

import com.mojang.blaze3d.pipeline.DepthStencilState;
import com.mojang.blaze3d.pipeline.RenderPipeline;
import com.mojang.blaze3d.platform.CompareOp;
import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;

import it.unimi.dsi.fastutil.longs.Long2ObjectOpenHashMap;

import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.client.renderer.ShapeRenderer;
import net.minecraft.client.renderer.rendertype.LayeringTransform;
import net.minecraft.client.renderer.rendertype.OutputTarget;
import net.minecraft.client.renderer.rendertype.RenderSetup;
import net.minecraft.client.renderer.rendertype.RenderType;
import net.minecraft.core.BlockPos;
import net.minecraft.resources.Identifier;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.entity.BarrelBlockEntity;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.ChestBlockEntity;
import net.minecraft.world.level.block.entity.DispenserBlockEntity;
import net.minecraft.world.level.block.entity.EnderChestBlockEntity;
import net.minecraft.world.level.block.entity.HopperBlockEntity;
import net.minecraft.world.level.block.entity.ShulkerBoxBlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.LevelChunk;
import net.minecraft.world.level.chunk.LevelChunkSection;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.phys.Vec3;
import net.minecraft.world.phys.shapes.Shapes;

import net.fabricmc.fabric.api.client.rendering.v1.level.LevelRenderContext;

import dev.gargclient.GargConfig;
import dev.gargclient.mixin.RenderPipelinesAccessor;
import dev.gargclient.mixin.RenderTypeInvoker;

/**
 * ESP: players glow through walls (see MinecraftGlowMixin), storage and ores get boxes drawn through walls.
 * Ores only show if the server actually sends them: servers with anti-xray hide buried ones.
 */
public final class Esp {
	private Esp() {
	}

	private static final int ORE_RADIUS = 6; // chunks
	private static final int STORAGE_RADIUS = 12; // chunks
	private static final int MAX_BOXES = 3000;

	private record Box(BlockPos pos, int color) {
	}

	private static final Map<Block, Integer> ORES = Map.of(
			Blocks.DIAMOND_ORE, 0xFF4FE3F0, Blocks.DEEPSLATE_DIAMOND_ORE, 0xFF4FE3F0,
			Blocks.ANCIENT_DEBRIS, 0xFFB0703C,
			Blocks.EMERALD_ORE, 0xFF3FE07A, Blocks.DEEPSLATE_EMERALD_ORE, 0xFF3FE07A,
			Blocks.GOLD_ORE, 0xFFF5D142, Blocks.DEEPSLATE_GOLD_ORE, 0xFFF5D142);
	private static final Predicate<BlockState> IS_ORE = s -> ORES.containsKey(s.getBlock());

	private static List<Box> storage = List.of();
	private static final Long2ObjectOpenHashMap<List<Box>> oresByChunk = new Long2ObjectOpenHashMap<>();
	private static ClientLevel scannedLevel;
	private static int storageTimer;
	private static int oreCursor;

	private static RenderType throughWalls;

	public static boolean active() {
		GargConfig cfg = GargConfig.get();
		return (cfg.espPlayers || cfg.espStorage || cfg.espOres) && AnarchyLock.unlocked();
	}

	/** MinecraftGlowMixin asks this for every entity. */
	public static boolean glow(Entity entity) {
		Minecraft mc = Minecraft.getInstance();
		return entity instanceof Player && entity != mc.player && GargConfig.get().espPlayers && AnarchyLock.unlocked();
	}

	// ---- scanning (client tick) ----

	public static void tick(Minecraft mc) {
		GargConfig cfg = GargConfig.get();
		ClientLevel level = mc.level;
		if (level != scannedLevel || level == null || mc.player == null || !AnarchyLock.unlocked()) {
			scannedLevel = level;
			storage = List.of();
			oresByChunk.clear();
			return;
		}
		ChunkPos center = mc.player.chunkPosition();

		if (cfg.espStorage) {
			if (--storageTimer <= 0) {
				storageTimer = 20;
				storage = scanStorage(level, center);
			}
		} else {
			storage = List.of();
		}

		if (cfg.espOres) {
			// One chunk per tick, walking the square around you, so scanning never stutters.
			int side = ORE_RADIUS * 2 + 1;
			oreCursor = (oreCursor + 1) % (side * side);
			int cx = center.x() - ORE_RADIUS + oreCursor % side;
			int cz = center.z() - ORE_RADIUS + oreCursor / side;
			oresByChunk.put(ChunkPos.pack(cx, cz), scanOres(level, cx, cz));
			if (oreCursor == 0) {
				oresByChunk.long2ObjectEntrySet().removeIf(e -> {
					long k = e.getLongKey();
					return Math.abs(ChunkPos.getX(k) - center.x()) > ORE_RADIUS || Math.abs(ChunkPos.getZ(k) - center.z()) > ORE_RADIUS;
				});
			}
		} else {
			oresByChunk.clear();
		}
	}

	private static List<Box> scanStorage(ClientLevel level, ChunkPos center) {
		List<Box> out = new ArrayList<>();
		for (int dx = -STORAGE_RADIUS; dx <= STORAGE_RADIUS; dx++) {
			for (int dz = -STORAGE_RADIUS; dz <= STORAGE_RADIUS; dz++) {
				LevelChunk chunk = level.getChunkSource().getChunk(center.x() + dx, center.z() + dz, ChunkStatus.FULL, false);
				if (chunk == null) {
					continue;
				}
				for (BlockEntity be : chunk.getBlockEntities().values()) {
					int color = storageColor(be);
					if (color != 0) {
						out.add(new Box(be.getBlockPos(), color));
					}
				}
			}
		}
		return out;
	}

	private static int storageColor(BlockEntity be) {
		if (be instanceof ShulkerBoxBlockEntity) {
			return 0xFFFF6FB5;
		}
		if (be instanceof EnderChestBlockEntity) {
			return 0xFFA678FF;
		}
		if (be instanceof ChestBlockEntity || be instanceof BarrelBlockEntity) {
			return 0xFFF28C38;
		}
		if (be instanceof HopperBlockEntity || be instanceof DispenserBlockEntity) {
			return 0xFF9AA3B2;
		}
		return 0;
	}

	private static List<Box> scanOres(ClientLevel level, int cx, int cz) {
		LevelChunk chunk = level.getChunkSource().getChunk(cx, cz, ChunkStatus.FULL, false);
		if (chunk == null) {
			return List.of();
		}
		List<Box> out = null;
		LevelChunkSection[] sections = chunk.getSections();
		int minX = cx << 4;
		int minZ = cz << 4;
		for (int i = 0; i < sections.length; i++) {
			LevelChunkSection section = sections[i];
			if (section == null || section.hasOnlyAir() || !section.getStates().maybeHas(IS_ORE)) {
				continue;
			}
			int minY = level.getSectionYFromSectionIndex(i) << 4;
			for (int y = 0; y < 16; y++) {
				for (int z = 0; z < 16; z++) {
					for (int x = 0; x < 16; x++) {
						Integer color = ORES.get(section.getBlockState(x, y, z).getBlock());
						if (color != null) {
							if (out == null) {
								out = new ArrayList<>();
							}
							out.add(new Box(new BlockPos(minX + x, minY + y, minZ + z), color));
						}
					}
				}
			}
		}
		return out == null ? List.of() : out;
	}

	// ---- drawing ----

	public static void render(LevelRenderContext ctx) {
		if (!active() || (storage.isEmpty() && oresByChunk.isEmpty())) {
			return;
		}
		RenderType type = renderType();
		Vec3 cam = ctx.levelState().cameraRenderState.pos;
		PoseStack pose = ctx.poseStack();
		VertexConsumer lines = ctx.bufferSource().getBuffer(type);
		int drawn = 0;
		for (Box b : storage) {
			if (drawn++ >= MAX_BOXES) {
				break;
			}
			box(pose, lines, b, cam);
		}
		for (List<Box> list : oresByChunk.values()) {
			for (Box b : list) {
				if (drawn++ >= MAX_BOXES) {
					break;
				}
				box(pose, lines, b, cam);
			}
		}
		ctx.bufferSource().endBatch(type);
	}

	private static void box(PoseStack pose, VertexConsumer lines, Box b, Vec3 cam) {
		BlockPos p = b.pos();
		ShapeRenderer.renderShape(pose, lines, Shapes.block(), p.getX() - cam.x, p.getY() - cam.y, p.getZ() - cam.z, b.color(), 2f);
	}

	/** Minecraft's line pipeline, with the depth test turned off so the lines show through walls. */
	private static RenderType renderType() {
		if (throughWalls == null) {
			RenderPipeline pipeline = RenderPipeline.builder(RenderPipelinesAccessor.coreclient$linesSnippet())
					.withLocation(Identifier.fromNamespaceAndPath("coreclient", "pipeline/esp_lines"))
					.withDepthStencilState(new DepthStencilState(CompareOp.ALWAYS_PASS, false))
					.build();
			throughWalls = RenderTypeInvoker.coreclient$create("coreclient_esp_lines", RenderSetup.builder(pipeline)
					.setLayeringTransform(LayeringTransform.VIEW_OFFSET_Z_LAYERING)
					.setOutputTarget(OutputTarget.MAIN_TARGET)
					.createRenderSetup());
		}
		return throughWalls;
	}
}
