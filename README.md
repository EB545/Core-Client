# CoreClient — a PvP client setup for Minecraft 26.1.2

Two parts that work together:

| Folder | Language | What it does |
|---|---|---|
| `coreclient-launcher/` | Rust | Launcher: Microsoft or offline sign-in, downloads the game, Fabric, assets and Java 25, installs mods, launches with tuned JVM flags. GUI + CLI. |
| `coreclient-mod/` | Java (Fabric mod) | In-game PvP HUD: FPS, CPS, keystrokes, coordinates, ping, clock, armor durability, potion timers, sprint status, toggle sprint, zoom, and a drag-and-drop HUD editor. |

Minecraft itself runs on Java, so in-game features have to be a Java mod. Everything outside the game is Rust.

## 1. Build the HUD mod

Needs **JDK 25**.

```sh
cd coreclient-mod
./gradlew build          # Windows: gradlew.bat build
```

The jar is `coreclient-mod/build/libs/coreclient-1.0.0.jar`.

## 2. Build and run the launcher

Needs Rust (https://rustup.rs).

```sh
cd coreclient-launcher
cargo build --release
./target/release/CoreClient          # opens the window (CoreClient.exe on Windows)
```

In the window:

1. **Account:** add an offline name for singleplayer, or use *Sign in with Microsoft* (see below).
2. **Mods → path to a .jar:** paste the full path to `coreclient-1.0.0.jar` and click *Add jar*.
3. Press **PLAY**. The first launch downloads about 500 MB (game, libraries, assets and Java).

Fabric API is always installed. Sodium and Lithium are added for FPS when Modrinth has a 26.1.2 build. If not, they are skipped. You can add any Modrinth mod by its slug.

### CLI

```
CoreClient login --offline Steve     # offline account
CoreClient login                     # Microsoft device-code sign-in
CoreClient install                   # download everything, don't start
CoreClient launch
CoreClient where                     # show data/config folders
```

Settings are in `config.json` (`CoreClient where` shows where). `CORECLIENT_HOME` changes the data folder.

## Microsoft sign-in

You need your own Azure app id. This is how every third-party launcher works:

1. In the Azure portal, open **App registrations → New registration**. Choose *Personal Microsoft accounts only*.
2. Under **Authentication**, turn on **Allow public client flows**.
3. Copy the **Application (client) ID** into *Settings → Microsoft client id*, or into `msa_client_id` in `config.json`.
4. **New app ids must be approved by Mojang** before they can get Minecraft tokens. Until then, sign-in stops with a "Minecraft services refused this app" error. Submit the app through Mojang's review form (aka.ms/mce-reviewappid).

Offline accounts work right away for singleplayer and offline-mode servers.

Tokens are stored in `accounts.json` in the data folder. On macOS and Linux, only your user can read the file.

## In-game controls (rebind in Options → Controls → CoreClient)

| Key | Action |
|---|---|
| Right Shift | HUD editor: drag modules to move them, right-click to turn them on or off |

HUD modules: FPS, CPS, keystrokes, coordinates, ping, clock, sprint status, armor durability, potion timers, reach, combo counter, speed, item counter (totems, gapples, pearls, arrows), compass, memory use and server address. Some start turned off. Right-click them in the editor to turn them on.
| C (hold) | Zoom |
| V | Toggle sprint |

The HUD layout and style are saved in `config/coreclient.json` inside the game folder.

## Auto-updates (GitHub Releases)

The launcher can update itself and the CoreClient mod from your GitHub repo.

**One-time setup**
1. Make a free GitHub account and create a **public** repository named `CoreClient`.
2. Upload this whole folder to it (GitHub Desktop is the easiest way), including the hidden `.github` folder.
3. In the launcher, go to **Settings → Updates** and enter `yourname/CoreClient`.

**Publishing an update**
1. Change the code and upload the changes to GitHub.
2. On the repo page, go to **Releases → Draft a new release**. Create a tag with a higher version than the last one, e.g. `v1.0.1`, and click **Publish release**.
3. GitHub Actions (the **Actions** tab) builds `CoreClient.exe` and `coreclient-1.0.1.jar` on Windows and attaches them to the release. This takes about 10 minutes.

Everyone who has the launcher then gets the update automatically:
- **Launcher:** checked at startup. A newer `CoreClient.exe` is downloaded, checked against its SHA-256 checksum, swapped in and restarted.
- **Mod:** on every PLAY, the newest `coreclient-*.jar` from the release is used. A jar path you added by hand is ignored while a release jar is available.

Self-update only works for the Windows exe. On macOS and Linux, rebuild from source.

## License

CoreClient is released under the [MIT License](LICENSE): anyone can use, copy, change and share it, as long as the license notice stays with it.

It also includes:
- **Inter** font (SIL Open Font License 1.1), in `coreclient-mod/src/main/resources/assets/coreclient/font/` and the launcher's `assets/fonts/`
- **Lucide** icons (ISC License), in `coreclient-mod/src/main/resources/assets/coreclient/font/`

Their license files sit next to them. Minecraft itself is not included: the launcher downloads it from Mojang, and each player needs their own copy of the game.
