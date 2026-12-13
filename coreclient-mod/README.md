# CoreClient mod (Fabric, Minecraft 26.1.2)

Client-only Fabric mod. Needs Fabric API. Build it with JDK 25: `./gradlew build`.

Code map:
- `GargClient.java` — key mappings, tick logic (toggle sprint, zoom), HUD registration
- `module/` — every HUD module (`Modules.java` and `MoreModules.java`); add your own by extending `LinesModule` or `HudModule`, giving it a `category()` and `description()`, and listing it in `Modules.init()`
- `screen/ModMenuScreen.java` — the Right Shift menu: module cards with categories and search, plus settings
- `screen/HudEditorScreen.java` — drag-and-drop layout editor with snapping, opened from the menu
- `GargConfig.java` — `config/coreclient.json`

Notes:
- 26.1.2 uses Mojang's names with no remapping. Drawing goes through `GuiGraphicsExtractor`, and the HUD uses Fabric's `HudElementRegistry`.
- Zoom lowers the FOV setting to vanilla's minimum (30) and turns on smooth camera, with no mixins. A stronger zoom needs a mixin into `GameRenderer`'s FOV calculation.
- `fabric.mod.json` allows `>=26.1 <26.2`. 26.2 moved `setScreen` to `minecraft.gui`, so a 26.2 port needs small changes.
