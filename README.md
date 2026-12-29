<div align="center">
  <img src="public/assets-logo.png" alt="SlickLauncher logo" width="132" />
  <h1>SlickLauncher</h1>
  <p><strong>A native Rust-powered Minecraft Java launcher with a graphite-and-silver interface.</strong></p>
  <p>
    <a href="https://github.com/jazzyjazz631/SlickLauncher/actions/workflows/build-windows.yml"><img src="https://github.com/jazzyjazz631/SlickLauncher/actions/workflows/build-windows.yml/badge.svg" alt="Windows build" /></a>
    <img src="https://img.shields.io/badge/platform-Windows-555555" alt="Windows" />
    <img src="https://img.shields.io/badge/backend-Rust-555555" alt="Rust" />
    <img src="https://img.shields.io/badge/desktop-Tauri%202-555555" alt="Tauri 2" />
    <img src="https://img.shields.io/badge/version-0.4.0-777777" alt="Version 0.4.0" />
  </p>
</div>

SlickLauncher is a desktop launcher project built around a restrained, low-distraction interface inspired by its monochrome pixel-art logo. It uses Rust for native file, download and process operations, with Tauri 2 and a lightweight Vite frontend. The visual system uses graphite surfaces, soft silver borders and subtle motion; it intentionally avoids neon styling.

> **Development status:** SlickLauncher can install and launch official **Vanilla Minecraft: Java Edition** versions after Microsoft sign-in and an account entitlement check. Mod-loader installation (Fabric, Forge, NeoForge and Quilt) is not implemented yet, so those profiles are unavailable in the current UI. See [Feature support](#feature-support) for the exact scope.

## Feature support

| Feature | Status | Notes |
| --- | --- | --- |
| Native desktop app | Available | Rust + Tauri 2; Windows NSIS installer is built by GitHub Actions |
| Minecraft version catalogue | Available | Reads Mojang's official Java version manifest; release and snapshot versions are listed |
| Vanilla game installer | Available | Downloads version metadata, client JAR, libraries, native libraries, asset index, asset objects, logging config and the matching Mojang Java runtime |
| Download verification | Available | Checks official SHA-1 hashes and file sizes before activating downloads; cached files are rechecked when necessary |
| Install / Repair | Available | Reuses verified cached files and replaces missing or invalid downloads |
| Microsoft sign-in | Available, requires app registration | Device-code flow, Xbox/XSTS exchange, Minecraft profile lookup and Java Edition entitlement check |
| Game launch | Available for Vanilla | Builds launch arguments from Mojang version metadata and starts the matching Java runtime |
| Instance folders | Available | Separate game directory, logs, saves, screenshots, mods, resource packs and shader packs per instance |
| Modrinth discovery | Available | Searches mods, shaders and resource packs; mod-loader filtering is shown for discovery |
| Shader / resource-pack download | Available | Installs compatible files into `shaderpacks` and `resourcepacks` |
| Mod management | Partial | Lists and toggles `.jar` files placed in an instance's `mods` folder; a compatible loader is required to use them |
| Avatar Studio | Available | Retrieves a public Minecraft skin by username and displays a crisp 2D pixel portrait; no Three.js/WebGL viewer |
| Offline display profile | Available | Local display identity and fallback portrait only; it is not an offline game authentication mode |
| Audio Lab | Preview only | Local stereo-panning test tone; no system-wide sound booster |
| Spotify / lyrics | Not implemented | Requires Spotify OAuth and a separate lyrics provider |
| Fabric / Forge / NeoForge / Quilt | Not implemented | Loader installers and loader-specific launching are future work |
| Modpack import | Not implemented | Modpack cards are discoverable but their install action is disabled |
| World / screenshot gallery | Not implemented | Instance folders are created; in-app gallery and backup controls are future work |

## How the Minecraft installer works

1. SlickLauncher reads Mojang's official `version_manifest_v2.json` and loads the selected version's metadata.
2. It downloads the client JAR, required library artifacts and native archives, the asset index and its referenced asset objects, plus the version's logging configuration when present.
3. It reads the version's required Java runtime component and installs the matching Mojang runtime for the current operating system and architecture.
4. Downloads are checked against the hashes and file sizes supplied by Mojang before they are stored in the shared launcher cache.
5. The readiness check confirms that the client, Java runtime, required libraries and asset objects exist before the Launch action is enabled.
6. Launch arguments are built from the selected version's official metadata. The game runs in that instance's own directory, so saves and logs remain separated by profile.

The shared version, library, asset and runtime cache is stored in SlickLauncher's operating-system application-data directory under `minecraft/`. Instance-specific game data is stored alongside the launcher's `instances/` directory.

## Microsoft account setup

SlickLauncher uses Microsoft's device-code sign-in flow. The user enters their Microsoft password only on Microsoft's own sign-in website; SlickLauncher never asks for the password directly.

For this public early-development build, you must supply a Microsoft Entra **Application (client) ID**:

1. Create an app registration in Microsoft Entra for personal Microsoft accounts.
2. Enable the public-client/device-code flow in the app's authentication settings.
3. Copy the Application (client) ID into SlickLauncher Settings.
4. Select **Sign in with Microsoft**, then enter the one-time code on Microsoft's verification page.

Do not create or paste a client secret. A public desktop application must not contain a client secret.

After Microsoft sign-in, SlickLauncher exchanges the Microsoft token through Xbox Live and XSTS, obtains a Minecraft access token, checks the Minecraft Java Edition entitlement and loads the account's Java profile. Game launching is refused when the account cannot pass these checks.

**Token handling:** the Minecraft access token is kept in application memory only and is not written to the launcher settings file. You will need to sign in again after closing and reopening SlickLauncher. Refresh-token persistence and secure operating-system credential storage are not implemented yet.

An offline profile is only a local launcher display name. It does not create an authenticated Minecraft session, bypass account ownership or enable online multiplayer. If a username has no public Mojang profile, Avatar Studio uses a local fallback portrait instead of inventing a real skin.

## Technology

- **Desktop runtime:** [Tauri 2](https://v2.tauri.app/)
- **Native backend:** Rust
- **Frontend:** Vite 8, vanilla JavaScript and CSS
- **Networking:** `reqwest` with Rustls TLS
- **Minecraft metadata and assets:** Mojang's official Java version manifest, metadata, library, asset and runtime endpoints
- **Community catalogue:** [Modrinth API](https://docs.modrinth.com/)
- **Windows installer:** NSIS through Tauri Bundler and GitHub Actions

The frontend does not depend on Three.js or `skinview3d`. Vite 8 uses its native Oxc minifier rather than the removed esbuild minifier integration.

## Requirements

For local Windows development:

- Windows 10 or 11 (64-bit)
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
git tag v0.4.0
git push origin v0.4.0
```

## Project structure

```text
SlickLauncher/
├── .github/workflows/build-windows.yml
├── public/                 # App branding and static assets
├── src/
│   ├── main.js             # UI, navigation and native-command bridge
│   └── style.css           # Graphite / silver design system
├── src-tauri/
│   ├── capabilities/       # Tauri desktop permissions
│   ├── icons/              # Windows and app icons
│   ├── src/lib.rs          # Instance, Modrinth and profile commands
│   ├── src/minecraft.rs    # Version download, Java runtime, auth and launch
│   ├── Cargo.toml
│   └── tauri.conf.json
├── index.html
├── package.json
└── vite.config.js
```

## Privacy and project scope

- No analytics or telemetry are included.
- Launcher preferences, local profile display name and instance metadata remain on the device.
- Network requests occur when the user requests Mojang version data, installs or repairs a game version, signs in to Microsoft, looks up a public skin or searches/downloads Modrinth content.
- Microsoft/Minecraft access tokens are held in memory only for the current application session.
- SlickLauncher is an independent community project and is not affiliated with or endorsed by Mojang Studios or Microsoft.

## Contributing

Bug reports and focused pull requests are welcome. Include the operating system, SlickLauncher version, selected Minecraft version and the relevant launcher or game log excerpt. Never include Microsoft passwords, access tokens, device codes or other account secrets in an issue.

There is currently no `LICENSE` file in this repository. Until a license is added, do not assume that public visibility grants permission to redistribute or relicense the project.
