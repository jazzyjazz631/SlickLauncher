# Third-party notices

SlickLauncher is an independent application. It retrieves version metadata, installer artifacts and community project files from their respective upstream providers. It does not include copied launcher source code from the projects listed below.

| Project or service | Purpose in SlickLauncher | Upstream |
| --- | --- | --- |
| Mojang launcher metadata | Official Minecraft version manifest, client/library metadata, assets and Java runtime manifests | https://piston-meta.mojang.com/ |
| Fabric Meta | Fabric loader version list and launcher profile JSON | https://github.com/FabricMC/fabric-meta |
| Quilt Meta | Quilt loader version list and launcher profile JSON | https://github.com/QuiltMC/update-quilt-meta |
| MinecraftForge | Forge installer and published Forge metadata | https://github.com/MinecraftForge/MinecraftForge |
| NeoForged | NeoForge installer and Maven metadata | https://github.com/neoforged/NeoForge |
| Modrinth | Search catalogue, version metadata, dependency metadata, mod downloads and the `.mrpack` format | https://docs.modrinth.com/ and https://support.modrinth.com/en/articles/8802351-modrinth-modpack-format-mrpack |
| Tauri | Native desktop shell and JavaScript bridge | https://github.com/tauri-apps/tauri |
| Vite | Frontend development server and production bundler | https://github.com/vitejs/vite |

Downloaded mods, resource packs, shader packs and installer JARs are distributed by their publishers. Their own licensing, terms and redistribution conditions apply. SlickLauncher does not grant rights to third-party content.

The project currently has no top-level `LICENSE` file. No license for SlickLauncher should be inferred from the licenses of its dependencies or upstream metadata providers.

## CustomMC-Launcher

Reference: https://github.com/Kakumi/CustomMC-Launcher

The project was reviewed for historical Minecraft launcher feature ideas such as account setup, memory configuration, update flow and launcher organization. SlickLauncher does not copy or bundle its Java source files, images, fonts, JAR files or launcher libraries. It remains an independent Rust and Tauri implementation. The CustomMC-Launcher README includes an informal redistribution statement, but the repository does not include a separate license file. No rights to its bundled dependencies or assets are assumed by SlickLauncher.
