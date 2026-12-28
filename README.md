<div align="center">
  <img src="public/assets-logo.png" alt="SlickLauncher logo" width="132" />
  <h1>SlickLauncher</h1>
  <p><strong>A graphite-and-silver Minecraft launcher workspace, powered by Rust and Tauri.</strong></p>
  <p>
    <a href="https://github.com/jazzyjazz631/SlickLauncher/actions/workflows/build-windows.yml"><img src="https://github.com/jazzyjazz631/SlickLauncher/actions/workflows/build-windows.yml/badge.svg" alt="Windows build" /></a>
    <img src="https://img.shields.io/badge/platform-Windows-555555" alt="Windows" />
    <img src="https://img.shields.io/badge/backend-Rust-555555" alt="Rust" />
    <img src="https://img.shields.io/badge/desktop-Tauri%202-555555" alt="Tauri 2" />
    <img src="https://img.shields.io/badge/status-early%20development-777777" alt="Early development" />
  </p>
</div>

SlickLauncher is an early-stage desktop launcher project focused on a clean, low-distraction interface, local profile organisation and community content discovery. It uses a native Rust backend with a lightweight web UI. The visual identity follows the supplied monochrome, pixel-art SlickLauncher mark: graphite surfaces, restrained silver details and no neon styling.

> **Development status:** SlickLauncher is not yet a complete Minecraft game launcher. It can organise instance folders and install selected Modrinth content, but game installation, official account sign-in and launching are not implemented. Read [Current capabilities](#current-capabilities) before using it.

## Preview

The interface includes Overview, Instances, Discover, Content Manager, Avatar Studio, Audio Lab, Console and Settings. The Avatar Studio uses a 2D pixel portrait; it does not use Three.js or a WebGL skin renderer.

## Current capabilities

| Area | Available now |
| --- | --- |
| Desktop shell | Tauri 2 application with a Rust command layer |
| Interface | Graphite / silver theme, responsive navigation, local console and preferences |
| Instance organisation | Create local profiles and prepare `mods`, `resourcepacks`, `shaderpacks`, `screenshots`, `saves` and `logs` folders |
| Modrinth discovery | Search mods, shaders, resource packs and modpacks by game version; mod loader filtering applies to mods |
| Content installation | Install compatible `.jar` mods, `.zip` shader packs and `.zip` resource packs into their respective folders |
| Mod controls | List installed `.jar` files and enable or disable them without deleting them |
| Avatar Studio | Resolve a public Mojang profile and display its skin as a crisp 2D pixel portrait |
| Offline profiles | Save a local display name; attempt a public skin lookup for that username, otherwise create a deterministic local fallback portrait (including when the service is unreachable) |
| Audio Lab | Local stereo-panning test tone and preview-only gain control |
| Windows packaging | GitHub Actions workflow for a Windows NSIS setup executable and SHA-256 checksum |

### Not implemented yet

- Downloading and installing Minecraft game versions, assets, libraries or Java runtimes.
- Microsoft / Xbox / Minecraft sign-in, ownership validation and authenticated game launching.
- Mod-loader installation and dependency resolution.
- Modpack import. Modpack results are discoverable but the install action is intentionally disabled.
- Spotify account connection, currently playing metadata and synced lyrics.
- System-wide audio amplification or operating-system spatial audio. The Audio Lab only changes its own test tone.
- World and screenshot gallery management, update-all workflows and in-app crash-log upload.

Offline profile mode is a local launcher identity, not a way to authenticate to multiplayer servers or unlock paid Minecraft features. An offline-only name that has no public Mojang profile cannot have a real Mojang skin fetched by username; SlickLauncher displays a local generated fallback portrait in that case. No account credentials or session tokens are requested for skin lookup.

## Technology

- **Desktop runtime:** [Tauri 2](https://v2.tauri.app/)
- **Native backend:** Rust
- **Frontend:** Vite 8, vanilla JavaScript and CSS
- **Content catalogue:** [Modrinth API](https://docs.modrinth.com/)
- **Public skin lookup:** Mojang / Minecraft public profile and session texture services
- **Windows installer:** NSIS through Tauri Bundler and GitHub Actions

The frontend does not depend on Three.js or `skinview3d`. Vite 8's native Oxc minifier is used instead of the deprecated esbuild minifier option.

## Requirements

For local Windows development:

- Windows 10 or 11
- Node.js 22.12 or newer and npm
- Rust stable with the MSVC toolchain
- Microsoft C++ Build Tools and the WebView2 Runtime

See the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for the current system setup requirements.

## Run in development

Clone the repository and install dependencies:

```powershell
git clone https://github.com/jazzyjazz631/SlickLauncher.git
cd SlickLauncher
npm install
npm run tauri dev
```

To run the frontend in a browser-only preview (native Rust commands are unavailable there):

```powershell
npm run dev
```

## Build the Windows installer locally

On Windows, with the prerequisites installed:

```powershell
npm install
npm run check
npm run build:windows
```

The NSIS installer is written to:

```text
src-tauri/target/release/bundle/nsis/
```

The installer is currently unsigned. Windows SmartScreen may therefore display an unrecognized-app warning.

## Build with GitHub Actions

The workflow at `.github/workflows/build-windows.yml` runs on pushes, pull requests and manual dispatch. It builds the Windows NSIS installer on a GitHub-hosted Windows runner and uploads:

- `SlickLauncher-Setup.exe`
- `SlickLauncher-Setup.exe.sha256`

To download a build, open the repository's **Actions** tab, select **Build SlickLauncher for Windows**, open a successful run and download the `SlickLauncher-Windows-Installer` artifact.

To publish a versioned GitHub Release, push a tag:

```bash
git tag v0.1.0
git push origin v0.1.0
```

The release workflow attaches the installer and checksum to the release. Change the version in `package.json`, `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml` together before creating a new release tag.

## Data and privacy

- Launcher preferences and instance metadata are stored in the operating system's application-data directory.
- Instance files remain in the local SlickLauncher instances directory unless the user downloads or adds content.
- There is no analytics or telemetry implementation in this project.
- Network requests are made for user-requested Modrinth searches/downloads and public skin lookups. Downloads are restricted to the Modrinth CDN; skin textures are fetched from Mojang's texture host.
- No Microsoft, Xbox, Minecraft or Spotify credentials are collected by the current code.

## Contributing

Issues and pull requests are welcome. Before opening a pull request:

1. Run `npm install`.
2. Run `npm run check`.
3. Run `npm run build` or, on Windows with the Tauri prerequisites installed, `npm run build:windows`.
4. Include the relevant build output when reporting a packaging failure.

Please keep the interface restrained and accessible, avoid neon effects, and do not describe unfinished integrations as implemented features.

## License

This repository currently has no `LICENSE` file. Public visibility on GitHub does not by itself grant permission to reuse, modify or redistribute the code. A license must be selected and added before the project can be advertised as open source or accept contributions under defined reuse terms.

## Trademarks

Minecraft is a trademark of Microsoft / Mojang. SlickLauncher is an independent community project and is not affiliated with, endorsed by or sponsored by Microsoft or Mojang. Modrinth, Spotify and other third-party names and marks belong to their respective owners.
