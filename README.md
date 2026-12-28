# SlickLauncher

A Rust-backed Minecraft launcher workspace with a graphite / silver interface inspired by the supplied SlickLauncher pixel-art mark.

## Stack

- **Desktop shell:** Tauri 2.13
- **Native backend:** Rust
- **Frontend:** Vite 8 + plain JavaScript + CSS
- **3D skin preview:** `skinview3d` (Three.js-powered)
- **Mod catalogue:** Modrinth v2 API
- **Public skin lookup:** Minecraft profile lookup + Mojang session texture service

## Run locally

The dependency ranges target the current Tauri 2.13 and Vite 8 release lines. See the [Tauri 2 documentation](https://v2.tauri.app/) for platform prerequisites.


Requirements:

- Node.js 22.12 or newer and npm
- Rust stable toolchain
- Tauri desktop prerequisites for your operating system

```bash
npm install
npm run tauri dev
```

Create a production build for Windows (NSIS `.exe` installer):

```bash
npm run build:windows
```

The installer is written to `src-tauri/target/release/bundle/nsis/`. The `build-windows.bat` helper runs the same command on Windows.

On Windows, use the Tauri Windows setup instructions to install the supported WebView2 and C++ build prerequisites before running the commands.

## Included in this starter

- Dark graphite / brushed-silver interface, using the supplied pixel logo as the application mark.
- Overview, instance library, Modrinth discovery, content manager, avatar studio, audio lab, local console and settings pages.
- Persistent instance metadata and folders (`mods`, `resourcepacks`, `shaderpacks`, `screenshots`, `saves`, and `logs`).
- Modrinth search filters for project type, loader and Minecraft version.
- Modrinth mod download into a selected instance, with a 100 MB file limit and CDN URL validation.
- Local mod enable / disable by renaming `.jar` to `.jar.disabled` and back.
- Mojang public profile lookup and an actual 3D skin preview from the profile's public skin texture.
- Local offline display profile settings and local preference persistence.
- A stereo-panned test tone with a preview-only gain control.

## Build the Windows installer on GitHub

The workflow at `.github/workflows/build-windows.yml` builds the NSIS installer on a GitHub-hosted Windows runner whenever code is pushed, a pull request is opened or updated, or the workflow is started manually. It uploads `SlickLauncher-Setup.exe` and its SHA-256 checksum as the `SlickLauncher-Windows-Installer` workflow artifact.

To get the installer from a normal build:

1. Push this project to a GitHub repository.
2. Open the repository's **Actions** tab and select **Build SlickLauncher for Windows**.
3. Open the completed workflow run and download **SlickLauncher-Windows-Installer** from its Artifacts section.

To publish a permanent GitHub Release, push a version tag such as `v0.1.0`. The workflow will build the installer and attach the `.exe` and `.sha256` file to that tag's release. The installer is currently unsigned, so Windows SmartScreen may show an unrecognized-app warning.

## Important scope notes

This is a functional launcher foundation, not yet a complete Minecraft installation and launch pipeline.

- **No cracked authentication or session spoofing.** The offline profile is a local display identity for the launcher UI. It does not authenticate to Minecraft or unlock paid/online features. The launch command is intentionally guarded until Microsoft's official sign-in, Xbox/Minecraft ownership validation, version metadata, asset and native-library installation, and Java process setup are implemented.
- **Spotify is not connected yet.** The UI reserves the integration. Track metadata requires a Spotify OAuth application and user authorization. Spotify's public Web API does not expose a general lyrics endpoint; synced lyrics need a separate licensed provider and its own integration.
- **Audio boost is preview-only.** The Audio Lab adjusts only a locally generated test tone. System-wide output amplification or spatial audio requires a platform audio-processing layer and is not included here.
- **Instance creation prepares folders only.** It does not download the Minecraft game or install a mod loader. The Modrinth installer is live for compatible `.jar` mods once an instance exists.
- **Skin studio is read-only.** It previews the public skin for a username; it does not change a Microsoft account's active skin.

## Data and network behavior

Launcher settings and instance folders are stored in the operating system's application-data directory. This starter does not include analytics or telemetry. The native backend makes requests only when the user searches Modrinth or asks to look up a public Minecraft skin; mod downloads are fetched from the Modrinth CDN.

## Project layout

```text
SlickLauncher/
├── public/assets-logo.png
├── src/main.js
├── src/style.css
├── src-tauri/
│   ├── capabilities/default.json
│   ├── icons/
│   ├── src/lib.rs
│   ├── src/main.rs
│   ├── Cargo.toml
│   └── tauri.conf.json
├── index.html
├── package.json
└── vite.config.js
```
