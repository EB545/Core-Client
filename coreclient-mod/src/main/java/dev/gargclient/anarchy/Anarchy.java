package dev.gargclient.anarchy;

import java.util.Set;

import net.minecraft.client.Minecraft;
import net.minecraft.client.player.LocalPlayer;
import net.minecraft.core.component.DataComponents;
import net.minecraft.network.chat.Component;
import net.minecraft.network.protocol.game.ServerboundMovePlayerPacket;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.entity.ai.attributes.Attributes;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.inventory.ContainerInput;
import net.minecraft.world.inventory.InventoryMenu;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.component.ItemAttributeModifiers;
import net.minecraft.world.item.enchantment.EnchantmentEffectComponents;
import net.minecraft.world.item.enchantment.EnchantmentHelper;
import net.minecraft.world.item.equipment.Equippable;

import dev.gargclient.GargConfig;

/**
 * The ANARCHY modules that act on your player: auto totem, auto armor, auto eat and no fall.
 * No slow lives in a mixin, ESP in {@link Esp}. Nothing here runs unless {@link AnarchyLock#unlocked()}.
 */
public final class Anarchy {
	private Anarchy() {
	}

	/** Foods auto eat never picks: harmful ones and ones worth saving. */
	private static final Set<Item> SKIP_FOOD = Set.of(Items.ROTTEN_FLESH, Items.SPIDER_EYE, Items.POISONOUS_POTATO,
			Items.PUFFERFISH, Items.CHORUS_FRUIT, Items.SUSPICIOUS_STEW, Items.GOLDEN_APPLE, Items.ENCHANTED_GOLDEN_APPLE);
	private static final int EAT_BELOW = 16;

	private static final EquipmentSlot[] ARMOR = {EquipmentSlot.HEAD, EquipmentSlot.CHEST, EquipmentSlot.LEGS, EquipmentSlot.FEET};

	/** Ticks to wait before the next inventory click, so we never spam the server. */
	private static int clickCooldown;
	private static boolean eating;
	private static int slotBeforeEating = -1;

	/** Last lock state we saw while in a world, to tell you the moment it changes. */
	private static Boolean wasUnlocked;

	public static void tick(Minecraft mc) {
		LocalPlayer player = mc.player;
		if (player == null || mc.gameMode == null) {
			stopEating(mc);
			wasUnlocked = null;
			return;
		}
		boolean unlocked = AnarchyLock.unlocked();
		if (wasUnlocked != null && unlocked != wasUnlocked) {
			player.sendOverlayMessage(Component.literal(unlocked
					? "Anarchy modules on: " + AnarchyLock.reason()
					: "Anarchy modules off: not allowed on this server"));
		}
		wasUnlocked = unlocked;
		if (!unlocked || player.isSpectator()) {
			stopEating(mc);
			return;
		}
		GargConfig cfg = GargConfig.get();
		if (clickCooldown > 0) {
			clickCooldown--;
		}
		// Inventory clicks only while no other container is open and nothing is on the cursor.
		boolean canClick = clickCooldown == 0 && player.containerMenu == player.inventoryMenu
				&& player.inventoryMenu.getCarried().isEmpty();

		if (cfg.autoTotem && canClick && autoTotem(mc, player)) {
			canClick = false;
		}
		if (cfg.autoArmor && canClick && !player.isCreative()) {
			autoArmor(mc, player);
		}
		if (cfg.autoEat && !player.isCreative()) {
			autoEat(mc, player);
		} else {
			stopEating(mc);
		}
		if (cfg.noFall) {
			noFall(mc, player);
		}
	}

	// ---- auto totem ----

	private static boolean autoTotem(Minecraft mc, LocalPlayer player) {
		if (player.getOffhandItem().is(Items.TOTEM_OF_UNDYING)) {
			return false;
		}
		Inventory inv = player.getInventory();
		for (int i = 0; i < 36; i++) {
			if (inv.getItem(i).is(Items.TOTEM_OF_UNDYING)) {
				// Swap with the offhand (button 40), like pressing F over the slot.
				click(mc, player, menuSlot(i), 40, ContainerInput.SWAP);
				return true;
			}
		}
		return false;
	}

	// ---- auto armor ----

	private static void autoArmor(Minecraft mc, LocalPlayer player) {
		Inventory inv = player.getInventory();
		for (int a = 0; a < ARMOR.length; a++) {
			EquipmentSlot slot = ARMOR[a];
			ItemStack worn = player.getItemBySlot(slot);
			if (EnchantmentHelper.has(worn, EnchantmentEffectComponents.PREVENT_ARMOR_CHANGE)) {
				continue; // curse of binding: it can't come off anyway
			}
			double wornScore = score(worn, slot);
			if (!worn.isEmpty() && wornScore <= 0) {
				continue; // an elytra, pumpkin or head: never swap those out
			}
			int best = -1;
			double bestScore = wornScore;
			for (int i = 0; i < 36; i++) {
				ItemStack s = inv.getItem(i);
				Equippable eq = s.get(DataComponents.EQUIPPABLE);
				if (eq == null || eq.slot() != slot || EnchantmentHelper.has(s, EnchantmentEffectComponents.PREVENT_ARMOR_CHANGE)) {
					continue;
				}
				double sc = score(s, slot);
				if (sc > bestScore) {
					best = i;
					bestScore = sc;
				}
			}
			if (best < 0) {
				continue;
			}
			int armorMenuSlot = InventoryMenu.ARMOR_SLOT_START + a;
			if (worn.isEmpty()) {
				click(mc, player, menuSlot(best), 0, ContainerInput.QUICK_MOVE);
			} else {
				// Pick up the new piece, drop it on the armor slot (swaps), put the old one where the new was.
				int from = menuSlot(best);
				click(mc, player, from, 0, ContainerInput.PICKUP);
				click(mc, player, armorMenuSlot, 0, ContainerInput.PICKUP);
				click(mc, player, from, 0, ContainerInput.PICKUP);
			}
			clickCooldown = 4;
			return; // one piece per go
		}
	}

	private static double score(ItemStack stack, EquipmentSlot slot) {
		if (stack.isEmpty()) {
			return 0;
		}
		ItemAttributeModifiers mods = stack.getOrDefault(DataComponents.ATTRIBUTE_MODIFIERS, ItemAttributeModifiers.EMPTY);
		double armor = mods.compute(Attributes.ARMOR, 0, slot);
		double toughness = mods.compute(Attributes.ARMOR_TOUGHNESS, 0, slot);
		if (armor <= 0 && toughness <= 0) {
			return 0;
		}
		return armor * 10 + toughness * 4 + (EnchantmentHelper.hasAnyEnchantments(stack) ? 1 : 0);
	}

	// ---- auto eat ----

	private static void autoEat(Minecraft mc, LocalPlayer player) {
		Inventory inv = player.getInventory();
		int food = player.getFoodData().getFoodLevel();
		if (eating) {
			boolean stillFood = isGoodFood(inv.getSelectedItem());
			if (food >= 20 || !stillFood || mc.screen != null) {
				stopEating(mc);
			} else {
				mc.options.keyUse.setDown(true);
			}
			return;
		}
		if (food > EAT_BELOW || mc.screen != null || player.isUsingItem() || mc.options.keyAttack.isDown()) {
			return;
		}
		int slot = isGoodFood(inv.getSelectedItem()) ? inv.getSelectedSlot() : -1;
		for (int i = 0; i < 9 && slot < 0; i++) {
			if (isGoodFood(inv.getItem(i))) {
				slot = i;
			}
		}
		if (slot < 0) {
			return;
		}
		slotBeforeEating = inv.getSelectedSlot();
		inv.setSelectedSlot(slot);
		eating = true;
		mc.options.keyUse.setDown(true);
	}

	private static boolean isGoodFood(ItemStack stack) {
		return !stack.isEmpty() && stack.has(DataComponents.FOOD) && !SKIP_FOOD.contains(stack.getItem());
	}

	private static void stopEating(Minecraft mc) {
		if (!eating) {
			return;
		}
		eating = false;
		mc.options.keyUse.setDown(false);
		if (mc.player != null && slotBeforeEating >= 0) {
			mc.player.getInventory().setSelectedSlot(slotBeforeEating);
		}
		slotBeforeEating = -1;
	}

	// ---- no fall ----

	private static void noFall(Minecraft mc, LocalPlayer player) {
		if (player.isCreative() || player.isFallFlying() || player.getAbilities().flying || mc.getConnection() == null) {
			return;
		}
		// Tell the server we touched the ground every couple of blocks, so the fall never adds up.
		if (player.fallDistance > 2.5) {
			mc.getConnection().send(new ServerboundMovePlayerPacket.StatusOnly(true, player.horizontalCollision));
			player.resetFallDistance();
		}
	}

	// ---- helpers ----

	/** Inventory index (0-8 hotbar, 9-35 main) to the player menu's slot number. */
	private static int menuSlot(int inventoryIndex) {
		return inventoryIndex < 9 ? InventoryMenu.USE_ROW_SLOT_START + inventoryIndex : inventoryIndex;
	}

	private static void click(Minecraft mc, Player player, int slot, int button, ContainerInput input) {
		mc.gameMode.handleContainerInput(player.inventoryMenu.containerId, slot, button, input, player);
		clickCooldown = Math.max(clickCooldown, 2);
	}
}
