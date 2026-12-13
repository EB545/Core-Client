package dev.gargclient;

import java.util.ArrayDeque;
import java.util.Deque;

import net.minecraft.client.Minecraft;

/**
 * Counts clicks per second by watching the attack/use keys every frame.
 * Polling per frame (not per tick) catches clicks faster than 20/s.
 */
public final class CpsTracker {
	private static final Deque<Long> LEFT = new ArrayDeque<>();
	private static final Deque<Long> RIGHT = new ArrayDeque<>();
	private static boolean wasLeft;
	private static boolean wasRight;
	private static long lastSample;

	private CpsTracker() {
	}

	public static void sample(Minecraft mc) {
		long now = System.currentTimeMillis();
		if (now == lastSample) {
			return;
		}
		lastSample = now;
		boolean left = mc.options.keyAttack.isDown();
		boolean right = mc.options.keyUse.isDown();
		if (left && !wasLeft) {
			LEFT.addLast(now);
		}
		if (right && !wasRight) {
			RIGHT.addLast(now);
		}
		wasLeft = left;
		wasRight = right;
		prune(LEFT, now);
		prune(RIGHT, now);
	}

	private static void prune(Deque<Long> q, long now) {
		while (!q.isEmpty() && now - q.peekFirst() > 1000) {
			q.removeFirst();
		}
	}

	public static int left() {
		prune(LEFT, System.currentTimeMillis());
		return LEFT.size();
	}

	public static int right() {
		prune(RIGHT, System.currentTimeMillis());
		return RIGHT.size();
	}
}
