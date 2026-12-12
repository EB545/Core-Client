package dev.gargclient;

import net.minecraft.client.Minecraft;
import net.minecraft.client.player.LocalPlayer;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.Vec3;

/**
 * Tracks reach (distance of your last hit) and combo (hits in a row without being hit back),
 * plus horizontal speed. Fed by Fabric's attack event and the client tick.
 */
public final class CombatTracker {
	private static final long COMBO_WINDOW_MS = 2000;

	private static double lastReach = -1;
	private static long lastHitAt;
	private static int combo;
	private static int lastHurtTime;

	private static double lastX = Double.NaN;
	private static double lastZ = Double.NaN;
	private static double speed;

	private CombatTracker() {
	}

	/** Called when the local player attacks an entity. */
	public static void onAttack(LocalPlayer player, Entity target) {
		long now = System.currentTimeMillis();
		lastReach = distanceToBox(player.getEyePosition(), target.getBoundingBox());
		combo = now - lastHitAt <= COMBO_WINDOW_MS ? combo + 1 : 1;
		lastHitAt = now;
	}

	/** Called every client tick. */
	public static void tick(Minecraft mc) {
		LocalPlayer p = mc.player;
		if (p == null) {
			lastX = Double.NaN;
			combo = 0;
			return;
		}
		// Getting hit ends your combo.
		if (p.hurtTime > lastHurtTime) {
			combo = 0;
		}
		lastHurtTime = p.hurtTime;
		if (System.currentTimeMillis() - lastHitAt > COMBO_WINDOW_MS) {
			combo = 0;
		}

		double x = p.getX();
		double z = p.getZ();
		if (!Double.isNaN(lastX)) {
			double dx = x - lastX;
			double dz = z - lastZ;
			double perSecond = Math.sqrt(dx * dx + dz * dz) * 20.0;
			if (perSecond > 100) {
				perSecond = 0; // teleport, not movement
			}
			speed = speed * 0.7 + perSecond * 0.3;
		}
		lastX = x;
		lastZ = z;
	}

	private static double distanceToBox(Vec3 eye, AABB box) {
		double cx = Math.max(box.minX, Math.min(eye.x, box.maxX));
		double cy = Math.max(box.minY, Math.min(eye.y, box.maxY));
		double cz = Math.max(box.minZ, Math.min(eye.z, box.maxZ));
		double dx = eye.x - cx;
		double dy = eye.y - cy;
		double dz = eye.z - cz;
		return Math.sqrt(dx * dx + dy * dy + dz * dz);
	}

	/** Last reach in blocks, or -1 if nothing hit in the last few seconds. */
	public static double reach() {
		return System.currentTimeMillis() - lastHitAt < 4000 ? lastReach : -1;
	}

	public static int combo() {
		return combo;
	}

	public static double speed() {
		return speed;
	}
}
