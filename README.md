<div align="center">
  <img src="public/assets-logo.png" alt="SlickLauncher logo" width="132" />
  <h1>SlickLauncher</h1>
  <p><strong>A Rust-powered Minecraft Java launcher with a graphite and silver interface.</strong></p>
  <p>
    <a href="https://github.com/jazzyjazz631/SlickLauncher/actions/workflows/build-windows.yml"><img src="https://github.com/jazzyjazz631/SlickLauncher/actions/workflows/build-windows.yml/badge.svg" alt="Windows build" /></a>
    <img src="https://img.shields.io/badge/platform-Windows-555555" alt="Windows" />
    <img src="https://img.shields.io/badge/backend-Rust-555555" alt="Rust" />
    <img src="https://img.shields.io/badge/desktop-Tauri%202-555555" alt="Tauri 2" />
    <img src="https://img.shields.io/badge/version-0.6.0-777777" alt="Version 0.6.0" />
  </p>
</div>

SlickLauncher is an independent desktop launcher project built around a restrained interface inspired by its monochrome pixel-art logo. Rust handles game installation, downloads, file validation, mod-loader installation and process launching. Tauri 2 connects the native backend to a lightweight Vite frontend. The visual system uses graphite surfaces, soft silver borders, translucent frosted-glass panels, restrained blur and subtle motion. It intentionally avoids neon styling.

> **Development status:** SlickLauncher installs official Minecraft Java versions and has installer integrations for Vanilla, Fabric, Forge, NeoForge and Quilt. It can search Modrinth, install compatible mods and required dependencies, manage shader and resource packs, and import supported Modrinth `.mrpack` client packs. This is still an early-development launcher. Read [Feature support](#feature-support) and [Known limitations](#known-limitations) before using it as your primary launcher.

## Feature support

| Feature | Status | Notes |
| --- | --- | --- |
| Native desktop application | Available | Rust + Tauri 2. Windows NSIS installer is built by GitHub Actions. |
| Minecraft version catalogue | Available | Reads Mojang's official Java version manifest. Release and snapshot versions are listed. |
| Vanilla installer | Available | Downloads client JAR, libraries, native libraries, asset index, asset objects, logging configuration and matching Mojang Java runtime. |
| Fabric installer | Implemented, awaiting CI build verification | Retrieves the profile JSON from Fabric Meta and downloads the required libraries. |
| Quilt installer | Implemented, awaiting CI build verification | Retrieves the profile JSON from Quilt Meta and downloads the required libraries. |
| Forge installer | Implemented, awaiting CI build verification | Retrieves the recommended or latest installer from Forge metadata and runs the official installer JAR. |
| NeoForge installer | Implemented, awaiting CI build verification | Retrieves the installer from NeoForged Maven metadata and runs the official installer JAR. |
| Download verification | Available | Checks Mojang hashes and file sizes before activating downloads. Cached files are rechecked. |
| Install and repair | Available | Reuses verified cache files and replaces missing or invalid files. |
| Microsoft sign-in | Available, requires a client ID | Device-code flow, Xbox/XSTS exchange, Minecraft profile lookup and Java Edition entitlement check. |
| Game launch | Available after sign-in | Builds JVM and game arguments from Minecraft and loader metadata. Uses an isolated directory for each instance. |
| Modrinth discovery | Available | Searches mods, shaders and resource packs by Minecraft version and loader. |
| Mod installation | Available | Installs compatible JAR files into the selected modded instance. Required Modrinth dependencies are resolved and installed automatically. |
| Mod management | Available | Lists, enables and disables `.jar` files without deleting them. |
| Shader and resource-pack management | Available | Installs, lists, enables and disables ZIP files in their dedicated instance folders. |
| Avatar Studio | Available | Looks up a public Minecraft skin by username and displays a crisp 2D pixel portrait. |
| Offline display profile | Available | Local display identity and fallback portrait only. It is not a Minecraft authentication mode. |
| Offline single-player launch | Limited | An already verified Microsoft account can launch installed local profiles while its authenticated session remains active in the app. A new sign-in still requires a connection. This is not cracked authentication. |
| Interface and glass styling | Available | Frosted graphite surfaces, restrained blur, subtle card movement and page transitions. Reduced-motion preferences are respected. |
| Audio Lab | Preview only | Local stereo-panning test tone. It does not change system-wide output. |
| Spotify and lyrics | Not implemented | Requires Spotify OAuth and a separate lyrics provider. |
| Modrinth modpack import | Implemented, awaiting CI build verification | Imports supported `.mrpack` client packs, required files and overrides with path and checksum validation. |
| CurseForge catalogue | Not implemented | Requires a supported API integration and appropriate API credentials. |
| World and screenshot gallery | Not implemented | Instance folders exist. In-app gallery and backup controls are planned. |

## Minecraft installation and launch

1. SlickLauncher reads Mojang's official `version_manifest_v2.json` and loads metadata for the selected game version.
2. It downloads the client JAR, required library artifacts and native archives, the asset index and its referenced asset objects, plus the version's logging configuration when present.
3. It reads the required Java runtime component and installs the matching Mojang runtime for the current operating system and CPU architecture.
4. Fabric and Quilt profile metadata is retrieved from their published metadata services. Forge and NeoForge are installed using their upstream installer JARs.
5. Loader libraries are downloaded into the shared cache. Native archives are extracted into the selected instance's native directory.
6. Downloads are checked against hashes and file sizes where upstream metadata provides them.
7. The readiness check confirms that required files exist before the Launch action is enabled.
8. Launch arguments are built from the selected version and loader metadata. The game runs in that instance's own directory, so saves, logs, mods, shader packs and resource packs remain separated.

The shared version, library, asset and runtime cache is stored in the operating-system application data directory under `minecraft/`. Instance-specific game data is stored in SlickLauncher's `instances/` directory.

## Mod and content management

Modrinth search supports Minecraft version and loader filters. Mod installs are restricted to the loader and game version selected by the target instance. When a Modrinth version declares required project dependencies, SlickLauncher resolves those dependencies, selects compatible versions, validates downloaded JAR sizes and SHA-1 hashes, and installs them into the same `mods/` folder. Optional and incompatible dependencies are not installed automatically.

The content manager supports three instance folders:

- `mods/` for `.jar` mod files.
- `shaderpacks/` for `.zip` shader packs.
- `resourcepacks/` for `.zip` resource packs.

Toggling content appends or removes the `.disabled` suffix. The original file is retained. Modrinth modpack import accepts format version 1 only. It validates archive paths to prevent extraction outside the instance, enforces per-file and total size limits, verifies both manifest hashes, and applies common overrides before client-specific overrides. Optional files are not currently offered in a selection dialog. The launcher does not claim that a mod is compatible simply because it has been downloaded. Compatibility depends on the selected game version, loader and that mod's own dependencies.

## Microsoft account setup

SlickLauncher uses Microsoft's device-code sign-in flow. The user enters their Microsoft password only on Microsoft's own sign-in website. SlickLauncher does not ask for the password directly.

For this public development build, provide a Microsoft Entra **Application (client) ID** in Settings:

1. Create an app registration for personal Microsoft accounts.
2. Enable the public-client/device-code flow in its authentication settings.
3. Copy the Application (client) ID into SlickLauncher Settings.
4. Select **Sign in with Microsoft**, then enter the one-time code on Microsoft's verification page.

Do not create or paste a client secret. A public desktop application must not contain a client secret.

After sign-in, SlickLauncher exchanges the Microsoft token through Xbox Live and XSTS, obtains a Minecraft access token, checks Java Edition entitlement and loads the account's Java profile. Launching is refused when these checks fail.

**Token handling:** the Minecraft access token is kept in application memory only and is not written to the launcher settings file. You will need to sign in again after closing and reopening SlickLauncher. Refresh-token persistence and secure operating-system credential storage are not implemented yet.

An offline display profile is a local launcher name and avatar only. It does not create an authenticated Minecraft session, bypass account ownership or enable online multiplayer. After a successful Microsoft sign-in, installed single-player profiles can still be started while that verified session remains active in the current app session. SlickLauncher does not provide cracked authentication or session spoofing. If a username has no public Mojang profile, Avatar Studio uses a local fallback portrait instead of inventing a real skin.

## Upstream projects and APIs

SlickLauncher uses published metadata services and installer distributions from upstream projects. It does not copy their launcher source code into this repository. The older [CustomMC-Launcher](https://github.com/Kakumi/CustomMC-Launcher) project was reviewed as a historical feature and architecture reference. SlickLauncher remains a Rust and Tauri application and does not bundle CustomMC-Launcher source, assets or JAR dependencies. See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

- [Mojang Java version manifest and launcher metadata](https://piston-meta.mojang.com/mc/game/version_manifest_v2.json)
- [Fabric Meta API and source repository](https://github.com/FabricMC/fabric-meta)
- [Quilt Meta API and current source repository](https://github.com/QuiltMC/update-quilt-meta)
- [MinecraftForge source repository](https://github.com/MinecraftForge/MinecraftForge)
- [NeoForged source organization and documentation](https://github.com/neoforged/NeoForge)
- [Modrinth API documentation](https://docs.modrinth.com/)

Installer JARs and downloaded mod files remain the work of their respective publishers. SlickLauncher downloads those files on demand and validates file paths and available checksums. See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for project attribution notes.

## Technology

- **Desktop runtime:** [Tauri 2](https://v2.tauri.app/)
- **Native backend:** Rust
- **Frontend:** Vite 8, vanilla JavaScript and CSS with frosted-glass surfaces
- **Networking:** `reqwest` with Rustls TLS
- **Archive handling:** `zip` crate for native library extraction
- **Community catalogue:** [Modrinth API](https://docs.modrinth.com/)
- **Windows installer:** NSIS through Tauri Bundler and GitHub Actions

The avatar display uses a lightweight 2D renderer with no real-time 3D scene dependency. Vite 8 uses its native Oxc minifier rather than the removed esbuild minifier integration.

## Requirements

For local Windows development:

- Windows 10 or 11, 64-bit
- Node.js 22.12 or newer and npm
- Rust stable with the MSVC toolchain
- Microsoft C++ Build Tools
- WebView2 Runtime
- NSIS for a local Windows installer build

See the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for current system setup requirements.

## Run in development

```powershell
git clone https://github.com/jazzyjazz631/SlickLauncher.git
cd SlickLauncher
npm install
npm run check
npm run tauri dev
```

`npm run dev` starts a browser preview, but native Rust commands such as installation, Microsoft sign-in and game launching only work inside the Tauri desktop application.

## Build the Windows installer locally

With the requirements installed:

```powershell
npm install
npm run check
npm run build:windows
```

The NSIS installer is written to:

```text
src-tauri/target/release/bundle/nsis/
```

The installer is currently unsigned. Windows SmartScreen may show an unrecognized-app warning.

## Build with GitHub Actions

The workflow at `.github/workflows/build-windows.yml` runs on pushes, pull requests and manual dispatch. It validates the frontend, checks the Rust project, builds the Windows NSIS installer and uploads:

- `SlickLauncher-Setup.exe`
- `SlickLauncher-Setup.exe.sha256`

To download a build, open the repository's **Actions** tab, select **Build SlickLauncher for Windows**, open a successful run and download the `SlickLauncher-Windows-Installer` artifact.

To publish a versioned GitHub Release, push a tag:

```bash
git tag v0.6.0
git push origin v0.6.0
```

## Known limitations

- Cracked authentication, session spoofing and ownership-check bypasses are not supported. Offline profile names are for local display only. Limited offline single-player launch is available only after Microsoft account and Java Edition entitlement verification in the current app session.
- Modrinth `.mrpack` import is supported for packs whose required client files have direct downloads from allow-listed hosts. Common overrides are applied first, followed by client overrides. Optional files are skipped rather than silently selected. CurseForge-only references without direct URLs still require manual installation. A pack that pins a loader version must match the installed loader profile. Pack entries that depend on an external host outside the allow-list or do not provide a direct download URL must be installed manually.
- CurseForge is not connected. The current marketplace provider is Modrinth.
- Loader installer versions are selected from upstream stable or recommended metadata. Modpacks that require a specific loader build may require a compatible loader profile to be installed first.
- Refresh-token persistence and secure token storage are not implemented. Microsoft sign-in is required again after restarting the app.
- Spotify, synced lyrics, system-wide audio boosting, in-app worlds and screenshot galleries are not implemented.
- Rust compilation and Windows installer creation must be confirmed by the GitHub Actions Windows runner. A local build has not been verified by this project update environment.

## Privacy and project scope

- No analytics or telemetry are included.
- Launcher preferences, local profile display name and instance metadata remain on the device.
- Network requests occur when the user requests Mojang version data, installs or repairs a game version, signs in to Microsoft, looks up a public skin, or searches and downloads Modrinth content.
- Microsoft/Minecraft access tokens are held in memory only for the current application session.
- SlickLauncher is an independent community project and is not affiliated with or endorsed by Mojang Studios or Microsoft.

## Contributing

Bug reports and focused pull requests are welcome. Include the operating system, SlickLauncher version, selected Minecraft version and relevant launcher or game log excerpt. Never include Microsoft passwords, access tokens, device codes or other account secrets in an issue.

There is currently no `LICENSE` file in this repository. Until a license is added, do not assume public visibility grants permission to redistribute or relicense SlickLauncher.
