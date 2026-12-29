//! Official Minecraft Java Edition installation, runtime setup and authenticated launch.
//! Downloads follow Mojang's version metadata and are SHA-1 verified before activation.

use futures_util::{stream, TryStreamExt};
use reqwest::Client;
use serde::Serialize;
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    sync::{atomic::{AtomicUsize, Ordering}, Arc, Mutex, OnceLock},
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager};
use zip::ZipArchive;

const VERSION_MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const JAVA_RUNTIME_MANIFEST: &str = "https://piston-meta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json";
const APP_UA: &str = "SlickLauncher/0.6.0 (Minecraft Java launcher)";
const MAX_SINGLE_FILE: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MinecraftVersion {
    pub id: String,
    pub version_type: String,
    pub release_time: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProgressEvent {
    phase: String,
    detail: String,
    completed: u64,
    total: u64,
    percent: u8,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallationStatus {
    pub installed: bool,
    pub missing_files: u64,
    pub version: String,
    pub game_directory: String,
    pub java_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallResult {
    pub version: String,
    pub game_directory: String,
    pub files_checked: u64,
    pub runtime_major: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceLoginStart {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub message: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MinecraftAccount {
    pub username: String,
    pub uuid: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthPollResult {
    pub status: String,
    pub account: Option<MinecraftAccount>,
    pub message: String,
    pub poll_after_seconds: u64,
}

#[derive(Debug, Clone)]
struct AuthSession {
    username: String,
    uuid: String,
    xuid: String,
    client_id: String,
    access_token: String,
}

static AUTH_SESSION: OnceLock<Mutex<Option<AuthSession>>> = OnceLock::new();
static TEMP_FILE_COUNTER: AtomicUsize = AtomicUsize::new(0);

fn auth_session() -> &'static Mutex<Option<AuthSession>> {
    AUTH_SESSION.get_or_init(|| Mutex::new(None))
}

fn client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(180))
        .connect_timeout(Duration::from_secs(20))
        .user_agent(APP_UA)
        .build()
        .map_err(|e| format!("Could not initialize the network client: {e}"))
}

fn minecraft_root(app: &AppHandle) -> Result<PathBuf, String> {
    let root = app.path().app_data_dir()
        .map_err(|e| format!("Could not resolve application data directory: {e}"))?
        .join("minecraft");
    fs::create_dir_all(&root).map_err(|e| format!("Could not create Minecraft data directory: {e}"))?;
    Ok(root)
}

fn validate_version_id(version: &str) -> Result<(), String> {
    if version.is_empty()
        || version.len() > 32
        || version.contains("..")
        || !version.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err("The selected instance contains an invalid Minecraft version identifier.".to_string());
    }
    Ok(())
}

fn get_instance(app: &AppHandle, instance_id: &str) -> Result<(crate::Instance, PathBuf), String> {
    crate::validate_instance_id(instance_id)?;
    let state = crate::load_state(app)?;
    let instance = state.instances.into_iter().find(|i| i.id == instance_id)
        .ok_or_else(|| "The selected instance does not exist.".to_string())?;
    validate_version_id(&instance.minecraft_version)?;
    let folder = crate::instance_root(app)?.join(instance_id);
    if !folder.is_dir() {
        return Err("The selected instance folder is missing. Re-create the instance before installing the game.".to_string());
    }
    Ok((instance, folder))
}

fn emit_progress(app: &AppHandle, phase: &str, detail: impl Into<String>, completed: u64, total: u64) {
    let percent = if total == 0 { 0 } else { ((completed.saturating_mul(100) / total).min(100)) as u8 };
    let _ = app.emit("minecraft-progress", ProgressEvent {
        phase: phase.to_string(), detail: detail.into(), completed, total, percent,
    });
}

fn allowed_mojang_url(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else { return false; };
    if parsed.scheme() != "https" { return false; }
    let Some(host) = parsed.host_str() else { return false; };
    [
        "piston-meta.mojang.com", "piston-data.mojang.com", "launchermeta.mojang.com",
        "launcher.mojang.com", "libraries.minecraft.net", "resources.download.minecraft.net",
        "api.minecraftservices.com", "sessionserver.mojang.com", "api.mojang.com",
        "user.auth.xboxlive.com", "xsts.auth.xboxlive.com", "login.microsoftonline.com",
        "repo.maven.apache.org", "repo1.maven.org",
        "meta.fabricmc.net", "maven.fabricmc.net",
        "meta.quiltmc.org", "maven.quiltmc.org",
        "files.minecraftforge.net", "maven.minecraftforge.net",
        "maven.neoforged.net",
    ].iter().any(|allowed| host == *allowed || host.ends_with(&format!(".{allowed}")))
}

fn safe_relative_path(path: &str) -> Result<PathBuf, String> {
    let candidate = Path::new(path);
    if path.is_empty() || candidate.is_absolute() || candidate.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(format!("Unsafe path in official metadata: {path}"));
    }
    Ok(candidate.to_path_buf())
}

async fn get_json(client: &Client, url: &str) -> Result<Value, String> {
    if !allowed_mojang_url(url) {
        return Err(format!("Refusing an untrusted metadata URL: {url}"));
    }
    let response = client.get(url).send().await.map_err(|e| format!("Request failed: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("Metadata request returned HTTP {}.", response.status()));
    }
    response.json::<Value>().await.map_err(|e| format!("Could not parse official metadata: {e}"))
}

async fn get_text(client: &Client, url: &str) -> Result<String, String> {
    if !allowed_mojang_url(url) {
        return Err(format!("Refusing an untrusted metadata URL: {url}"));
    }
    let response = client.get(url).send().await.map_err(|e| format!("Request failed: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("Metadata request returned HTTP {}.", response.status()));
    }
    response.text().await.map_err(|e| format!("Could not read metadata response: {e}"))
}

fn validate_loader_version_id(id: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > 96 || !id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+')) {
        return Err("The mod-loader metadata returned an invalid version identifier.".to_string());
    }
    Ok(())
}

fn merge_version_profile(base: &Value, profile: &Value, game_version: &str) -> Result<Value, String> {
    let parent = profile["inheritsFrom"].as_str().unwrap_or_default();
    if parent != game_version {
        return Err(format!("The loader profile does not inherit from Minecraft {game_version}."));
    }
    let mut merged = base.clone();
    if let Some(id) = profile["id"].as_str() { merged["id"] = Value::String(id.to_string()); }
    if let Some(main_class) = profile["mainClass"].as_str() { merged["mainClass"] = Value::String(main_class.to_string()); }
    if let Some(version_type) = profile["type"].as_str() { merged["type"] = Value::String(version_type.to_string()); }
    if profile.get("logging").is_some() { merged["logging"] = profile["logging"].clone(); }
    if profile.get("javaVersion").is_some() { merged["javaVersion"] = profile["javaVersion"].clone(); }
    if let Some(legacy_args) = profile["minecraftArguments"].as_str() {
        merged["minecraftArguments"] = Value::String(legacy_args.to_string());
    }

    let mut libraries = merged["libraries"].as_array().cloned().unwrap_or_default();
    let mut known = std::collections::HashSet::<String>::new();
    for item in &libraries {
        if let Some(name) = item["name"].as_str() { known.insert(name.to_string()); }
    }
    for item in profile["libraries"].as_array().into_iter().flatten() {
        let key = item["name"].as_str().map(str::to_string)
            .unwrap_or_else(|| item.to_string());
        if known.insert(key) { libraries.push(item.clone()); }
    }
    merged["libraries"] = Value::Array(libraries);

    if profile["arguments"].is_object() {
        let mut arguments = merged["arguments"].as_object().cloned().unwrap_or_default();
        for key in ["jvm", "game"] {
            let mut values = arguments.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
            values.extend(profile["arguments"][key].as_array().into_iter().flatten().cloned());
            if !values.is_empty() { arguments.insert(key.to_string(), Value::Array(values)); }
        }
        merged["arguments"] = Value::Object(arguments);
    }
    Ok(merged)
}

fn resolved_version_data(root: &Path, game_version: &str, selected_id: &str) -> Result<Value, String> {
    validate_version_id(game_version)?;
    validate_loader_version_id(selected_id)?;
    let base_path = root.join("versions").join(game_version).join(format!("{game_version}.json"));
    let base: Value = serde_json::from_slice(&fs::read(&base_path)
        .map_err(|e| format!("Could not read base Minecraft metadata: {e}"))?)
        .map_err(|e| format!("Base Minecraft metadata is invalid: {e}"))?;
    if selected_id == game_version { return Ok(base); }
    let profile_path = root.join("versions").join(selected_id).join(format!("{selected_id}.json"));
    let profile: Value = serde_json::from_slice(&fs::read(&profile_path)
        .map_err(|e| format!("Could not read mod-loader metadata: {e}"))?)
        .map_err(|e| format!("Mod-loader metadata is invalid: {e}"))?;
    merge_version_profile(&base, &profile, game_version)
}

fn save_installed_version_id(app: &AppHandle, instance_id: &str, version_id: &str) -> Result<(), String> {
    validate_loader_version_id(version_id)?;
    let mut state = crate::load_state(app)?;
    let item = state.instances.iter_mut().find(|instance| instance.id == instance_id)
        .ok_or_else(|| "The selected instance no longer exists.".to_string())?;
    item.installed_version_id = Some(version_id.to_string());
    crate::save_state(app, &state)
}

fn numeric_version_key(value: &str) -> Vec<u64> {
    value.split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<u64>().ok())
        .collect()
}

fn latest_maven_version(xml: &str, prefix: &str) -> Option<String> {
    let mut versions = xml.split("<version>").skip(1)
        .filter_map(|part| part.split_once("</version>").map(|(value, _)| value.trim().to_string()))
        .filter(|value| value.starts_with(prefix) && !value.contains("alpha") && !value.contains("beta") && !value.contains("rc"))
        .collect::<Vec<_>>();
    versions.sort_by(|a, b| numeric_version_key(a).cmp(&numeric_version_key(b)));
    versions.pop()
}

async fn fabric_or_quilt_profile(http: &Client, loader: &str, game_version: &str) -> Result<(Value, String), String> {
    let encoded = game_version;
    let (version_list_url, profile_url_prefix, loader_field) = match loader {
        "Fabric" => (
            format!("https://meta.fabricmc.net/v2/versions/loader/{encoded}"),
            "https://meta.fabricmc.net/v2/versions/loader/",
            "fabric",
        ),
        "Quilt" => (
            format!("https://meta.quiltmc.org/v3/versions/loader/{encoded}"),
            "https://meta.quiltmc.org/v3/versions/loader/",
            "quilt",
        ),
        _ => return Err("This metadata endpoint is only for Fabric and Quilt.".to_string()),
    };
    let entries = get_json(http, &version_list_url).await?;
    let list = entries.as_array().ok_or_else(|| format!("The {loader} metadata service returned an invalid version list."))?;
    let selected = if loader_field == "fabric" {
        list.iter().find(|entry| entry["loader"]["stable"].as_bool() == Some(true)).or_else(|| list.first())
    } else {
        list.first()
    }.ok_or_else(|| format!("No compatible {loader} loader was found for Minecraft {game_version}."))?;
    let loader_version = if loader_field == "fabric" {
        selected["loader"]["version"].as_str()
    } else {
        selected["loader"]["version"].as_str().or_else(|| selected["version"].as_str())
    }.ok_or_else(|| format!("The {loader} service did not return a loader version."))?.to_string();
    let profile_url = format!("{profile_url_prefix}{game_version}/{loader_version}/profile/json");
    let profile = get_json(http, &profile_url).await?;
    let id = profile["id"].as_str().ok_or_else(|| format!("The {loader} profile is missing its ID."))?.to_string();
    validate_loader_version_id(&id)?;
    if profile["inheritsFrom"].as_str() != Some(game_version) {
        return Err(format!("The {loader} profile did not match Minecraft {game_version}."));
    }
    Ok((profile, loader_version))
}

async fn installer_jar_profile(
    app: &AppHandle,
    http: &Client,
    root: &Path,
    game_dir: &Path,
    game_version: &str,
    loader: &str,
    java_component: &str,
) -> Result<(String, String), String> {
    let (loader_version, installer_url, args): (String, String, Vec<String>) = match loader {
        "Forge" => {
            let promotions = get_json(http, "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json").await?;
            let promos = promotions["promos"].as_object().ok_or_else(|| "Forge promotions metadata is invalid.".to_string())?;
            let selected = promos.get(&format!("{game_version}-recommended"))
                .or_else(|| promos.get(&format!("{game_version}-latest")))
                .and_then(Value::as_str)
                .ok_or_else(|| format!("Forge does not currently publish an installer for Minecraft {game_version}."))?;
            let installer = format!("{game_version}-{selected}");
            let url = format!("https://maven.minecraftforge.net/net/minecraftforge/forge/{installer}/forge-{installer}-installer.jar");
            (selected.to_string(), url, vec!["--installClient".to_string(), root.to_string_lossy().to_string()])
        }
        "NeoForge" => {
            let (artifact, prefix) = if game_version == "1.20.1" {
                ("forge", "1.20.1-")
            } else {
                let parts = game_version.split('.').collect::<Vec<_>>();
                let version_prefix = if game_version.starts_with("1.") && parts.len() >= 3 {
                    format!("{}.{}", parts[1], parts[2])
                } else if parts.len() >= 2 {
                    format!("{}.{}", parts[0], parts[1])
                } else {
                    return Err("NeoForge does not support this Minecraft version format.".to_string());
                };
                // The build number is the final component of the NeoForge version.
                let xml_url = "https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml";
                let xml = get_text(http, xml_url).await?;
                let selected = latest_maven_version(&xml, &format!("{version_prefix}."))
                    .ok_or_else(|| format!("No stable NeoForge build was published for Minecraft {game_version}."))?;
                let url = format!("https://maven.neoforged.net/releases/net/neoforged/neoforge/{selected}/neoforge-{selected}-installer.jar");
                return run_loader_installer(app, http, root, game_dir, game_version, loader, selected, &url, vec!["--install-client".to_string(), root.to_string_lossy().to_string()], java_component).await;
            };
            let xml_url = format!("https://maven.neoforged.net/releases/net/neoforged/{artifact}/maven-metadata.xml");
            let xml = get_text(http, &xml_url).await?;
            let selected = latest_maven_version(&xml, prefix)
                .ok_or_else(|| format!("No stable NeoForge build was published for Minecraft {game_version}."))?;
            let url = format!("https://maven.neoforged.net/releases/net/neoforged/{artifact}/{selected}/{artifact}-{selected}-installer.jar");
            (selected.clone(), url, vec!["--install-client".to_string(), root.to_string_lossy().to_string()])
        }
        _ => return Err("Unsupported mod-loader installer.".to_string()),
    };
    run_loader_installer(app, http, root, game_dir, game_version, loader, loader_version, &installer_url, args, java_component).await
}

async fn run_loader_installer(
    app: &AppHandle,
    http: &Client,
    root: &Path,
    _game_dir: &Path,
    game_version: &str,
    loader: &str,
    loader_version: String,
    installer_url: &str,
    args: Vec<String>,
    java_component: &str,
) -> Result<(String, String), String> {
    let installer_dir = root.join("installers");
    fs::create_dir_all(&installer_dir).map_err(|e| format!("Could not create installer cache: {e}"))?;
    let installer_path = installer_dir.join(format!("{}-{}-installer.jar", loader.to_ascii_lowercase(), safe_installer_component(&loader_version)));
    if !installer_path.is_file() || fs::metadata(&installer_path).map(|m| m.len() < 1024).unwrap_or(true) {
        emit_progress(app, "loader", format!("Downloading {loader} installer"), 0, 1);
        download_verified(http, installer_url, &installer_path, None, None).await?;
    }

    let runtime_dir = root.join("runtime").join(java_component).join(runtime_os_arch());
    let mut java_path = runtime_dir.join("bin").join(if cfg!(target_os = "windows") { "java.exe" } else { "java" });
    if !java_path.is_file() {
        java_path = PathBuf::from(if cfg!(target_os = "windows") { "java.exe" } else { "java" });
    }
    let before = installed_loader_ids(root, game_version, loader);
    emit_progress(app, "loader", format!("Installing {loader} {loader_version}"), 0, 1);
    let output = Command::new(&java_path)
        .arg("-jar")
        .arg(&installer_path)
        .args(&args)
        .output()
        .map_err(|e| format!("Could not start the {loader} installer with {}: {e}", java_path.display()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let detail = if !stderr.trim().is_empty() { stderr } else { stdout };
        return Err(format!("{loader} installer failed with status {}: {}", output.status, detail.chars().take(1800).collect::<String>()));
    }
    let after = installed_loader_ids(root, game_version, loader);
    let selected_id = after.iter().find(|id| !before.contains(id)).cloned()
        .or_else(|| after.first().cloned())
        .ok_or_else(|| format!("The {loader} installer completed but did not create a launcher profile."))?;
    validate_loader_version_id(&selected_id)?;
    Ok((selected_id, loader_version))
}

fn safe_installer_component(value: &str) -> String {
    value.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' }).take(48).collect()
}

fn installed_loader_ids(root: &Path, game_version: &str, loader: &str) -> Vec<String> {
    let versions_dir = root.join("versions");
    let Ok(entries) = fs::read_dir(versions_dir) else { return Vec::new(); };
    let needle = loader.to_ascii_lowercase();
    let mut candidates: Vec<(std::time::SystemTime, String)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() { continue; }
        let Some(id) = path.file_name().and_then(|v| v.to_str()).map(str::to_string) else { continue; };
        if id == game_version { continue; }
        let is_match = match loader {
            "NeoForge" => id.to_ascii_lowercase().contains("neoforge") || (game_version == "1.20.1" && id.to_ascii_lowercase().contains("forge")),
            "Forge" => id.to_ascii_lowercase().contains("forge") && !id.to_ascii_lowercase().contains("neoforge"),
            _ => false,
        };
        if !is_match { continue; }
        let metadata_path = path.join(format!("{id}.json"));
        let Ok(bytes) = fs::read(&metadata_path) else { continue; };
        let Ok(metadata) = serde_json::from_slice::<Value>(&bytes) else { continue; };
        if metadata["inheritsFrom"].as_str() != Some(game_version) { continue; }
        let modified = fs::metadata(&metadata_path).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
        candidates.push((modified, id));
        let _ = &needle;
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    candidates.into_iter().map(|(_, id)| id).collect()
}

async fn install_loader_profile(
    app: &AppHandle,
    http: &Client,
    root: &Path,
    game_dir: &Path,
    game_version: &str,
    loader: &str,
    java_component: &str,
) -> Result<(String, String), String> {
    let (profile, loader_version) = match loader {
        "Fabric" | "Quilt" => fabric_or_quilt_profile(http, loader, game_version).await?,
        "Forge" | "NeoForge" => {
            let (id, version) = installer_jar_profile(app, http, root, game_dir, game_version, loader, java_component).await?;
            let path = root.join("versions").join(&id).join(format!("{id}.json"));
            let data = serde_json::from_slice::<Value>(&fs::read(path).map_err(|e| format!("Could not read the installed {loader} profile: {e}"))?)
                .map_err(|e| format!("The installed {loader} profile is invalid: {e}"))?;
            (data, version)
        }
        _ => return Err("Select Vanilla, Fabric, Forge, NeoForge or Quilt.".to_string()),
    };
    let id = profile["id"].as_str().ok_or_else(|| format!("The {loader} profile did not include a version ID."))?.to_string();
    validate_loader_version_id(&id)?;
    if profile["inheritsFrom"].as_str() != Some(game_version) {
        return Err(format!("The installed {loader} profile does not inherit from Minecraft {game_version}."));
    }
    if loader == "Fabric" || loader == "Quilt" {
        let profile_dir = root.join("versions").join(&id);
        fs::create_dir_all(&profile_dir).map_err(|e| format!("Could not create {loader} version directory: {e}"))?;
        let profile_path = profile_dir.join(format!("{id}.json"));
        let encoded = serde_json::to_vec_pretty(&profile).map_err(|e| format!("Could not serialize {loader} profile: {e}"))?;
        fs::write(&profile_path, encoded).map_err(|e| format!("Could not save {loader} profile: {e}"))?;
    }
    Ok((id, loader_version))
}

fn sha1_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha1::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 { break; }
        hasher.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

async fn download_verified(
    client: &Client,
    url: &str,
    destination: &Path,
    expected_sha1: Option<&str>,
    expected_size: Option<u64>,
) -> Result<(), String> {
    if !allowed_mojang_url(url) {
        return Err(format!("Refusing an untrusted download URL: {url}"));
    }
    if let Some(hash) = expected_sha1 {
        if hash.len() != 40 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(format!("Official metadata contains an invalid SHA-1 value for {}.", destination.display()));
        }
    }
    if let Some(size) = expected_size {
        if size > MAX_SINGLE_FILE {
            return Err(format!("A file in the version metadata exceeds the 1 GiB safety limit: {destination:?}"));
        }
    }
    if destination.is_file() {
        let size_matches = expected_size.map(|size| fs::metadata(destination).map(|m| m.len() == size).unwrap_or(false)).unwrap_or(true);
        let hash_matches = if let Some(expected) = expected_sha1.filter(|s| s.len() == 40) {
            sha1_file(destination).map(|actual| actual.eq_ignore_ascii_case(expected)).unwrap_or(false)
        } else {
            true
        };
        if size_matches && hash_matches && (expected_sha1.is_some() || expected_size.is_some()) {
            return Ok(());
        }
    }

    let mut response = client.get(url).send().await.map_err(|e| format!("Download failed: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("Download returned HTTP {} for {url}.", response.status()));
    }
    if let Some(length) = response.content_length() {
        if length > MAX_SINGLE_FILE {
            return Err(format!("The server reported a file larger than the 1 GiB safety limit: {url}"));
        }
        if let Some(size) = expected_size {
            if size != length {
                return Err(format!("The server reported an unexpected file size for {} (expected {size}).", destination.display()));
            }
        }
    }
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Could not create download directory: {e}"))?;
    }
    let mut temporary = destination.as_os_str().to_os_string();
    let temp_id = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
    temporary.push(format!(".slick-part-{}-{temp_id}", std::process::id()));
    let temporary = PathBuf::from(temporary);

    let write_result = async {
        let mut file = File::create(&temporary).map_err(|e| format!("Could not create temporary download: {e}"))?;
        let mut hasher = Sha1::new();
        let mut total = 0u64;
        while let Some(chunk) = response.chunk().await.map_err(|e| format!("Download stream failed: {e}"))? {
            total = total.saturating_add(chunk.len() as u64);
            if total > MAX_SINGLE_FILE {
                return Err("A downloaded file exceeded the 1 GiB safety limit.".to_string());
            }
            if expected_size.is_some_and(|size| total > size) {
                return Err(format!("Download exceeded the expected size for {}.", destination.display()));
            }
            hasher.update(&chunk);
            file.write_all(&chunk).map_err(|e| format!("Could not write temporary download: {e}"))?;
        }
        if let Some(size) = expected_size {
            if size != total {
                return Err(format!("Download size mismatch for {} (expected {size}, received {total}).", destination.display()));
            }
        }
        if let Some(expected) = expected_sha1.filter(|s| s.len() == 40) {
            let actual = format!("{:x}", hasher.finalize());
            if !actual.eq_ignore_ascii_case(expected) {
                return Err(format!("SHA-1 verification failed for {}.", destination.display()));
            }
        }
        file.sync_all().map_err(|e| format!("Could not flush downloaded file: {e}"))?;
        Ok::<(), String>(())
    }.await;

    if let Err(error) = write_result {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    if destination.exists() {
        fs::remove_file(destination).map_err(|e| {
            let _ = fs::remove_file(&temporary);
            format!("Could not replace old file: {e}")
        })?;
    }
    if let Err(error) = fs::rename(&temporary, destination) {
        let _ = fs::remove_file(&temporary);
        return Err(format!("Could not activate downloaded file: {error}"));
    }
    Ok(())
}

#[tauri::command]
pub async fn get_minecraft_versions() -> Result<Vec<MinecraftVersion>, String> {
    let http = client()?;
    let manifest = get_json(&http, VERSION_MANIFEST).await?;
    let entries = manifest["versions"].as_array().ok_or_else(|| "Mojang's version manifest is missing its versions list.".to_string())?;
    let mut results = Vec::new();
    for entry in entries.iter() {
        let Some(id) = entry["id"].as_str() else { continue; };
        let Some(url) = entry["url"].as_str() else { continue; };
        let version_type = entry["type"].as_str().unwrap_or("release");
        if !matches!(version_type, "release" | "snapshot") { continue; }
        results.push(MinecraftVersion {
            id: id.to_string(),
            version_type: version_type.to_string(),
            release_time: entry["releaseTime"].as_str().unwrap_or_default().to_string(),
            url: url.to_string(),
        });
    }
    Ok(results)
}

#[tauri::command]
pub fn get_installation_status(app: AppHandle, instance_id: String) -> Result<InstallationStatus, String> {
    let (instance, game_dir) = get_instance(&app, &instance_id)?;
    let root = minecraft_root(&app)?;
    let selected_id = instance.installed_version_id.clone().unwrap_or_else(|| instance.minecraft_version.clone());
    let base_version_dir = root.join("versions").join(&instance.minecraft_version);
    let client_jar = base_version_dir.join(format!("{}.jar", instance.minecraft_version));
    let version_data = resolved_version_data(&root, &instance.minecraft_version, &selected_id).ok();
    let component = version_data.as_ref()
        .map(|data| runtime_requirements(data, &instance.minecraft_version).1)
        .unwrap_or_else(|| "java-runtime-gamma".to_string());
    let runtime_dir = root.join("runtime").join(&component).join(runtime_os_arch());
    let runtime_java = runtime_executable(&runtime_dir);
    let java_path = runtime_java.is_file().then(|| runtime_java.to_string_lossy().to_string());
    let mut missing_files = if let Some(data) = version_data.as_ref() {
        missing_installation_files(&root, &game_dir, &selected_id, &client_jar, data, &runtime_dir, false)?
    } else {
        3
    };
    if instance.loader != "Vanilla" && (instance.installed_version_id.is_none() || selected_id == instance.minecraft_version) {
        missing_files = missing_files.saturating_add(1);
    }
    Ok(InstallationStatus {
        installed: missing_files == 0,
        missing_files,
        version: instance.minecraft_version,
        game_directory: game_dir.to_string_lossy().to_string(),
        java_path,
    })
}

fn current_os() -> &'static str {
    if cfg!(target_os = "windows") { "windows" }
    else if cfg!(target_os = "macos") { "osx" }
    else { "linux" }
}

fn runtime_os_arch() -> &'static str {
    if cfg!(target_os = "windows") && cfg!(target_arch = "x86_64") { "windows-x64" }
    else if cfg!(target_os = "windows") && cfg!(target_arch = "aarch64") { "windows-arm64" }
    else if cfg!(target_os = "windows") && cfg!(target_arch = "x86") { "windows-x86" }
    else if cfg!(target_os = "macos") && cfg!(target_arch = "aarch64") { "mac-os-arm64" }
    else if cfg!(target_os = "macos") && cfg!(target_arch = "x86_64") { "mac-os" }
    else if cfg!(target_os = "linux") && cfg!(target_arch = "x86_64") { "linux" }
    else if cfg!(target_os = "linux") && cfg!(target_arch = "x86") { "linux-i386" }
    else { "" }
}

fn runtime_requirements(version: &Value, version_id: &str) -> (u32, String) {
    let major = version["javaVersion"]["majorVersion"].as_u64().map(|n| n as u32).unwrap_or_else(|| {
        // Older version manifests may omit javaVersion. Use a conservative fallback;
        // newer releases normally publish the exact value and component in metadata.
        let parts = version_id.split('.').collect::<Vec<_>>();
        let minor = parts.get(1).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
        let patch = parts.get(2).and_then(|v| v.split(|c: char| !c.is_ascii_digit()).next())
            .and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
        if minor == 17 { 16 }
        else if (18..=19).contains(&minor) { 17 }
        else if minor == 20 && patch >= 5 { 21 }
        else if minor == 20 { 17 }
        else if minor >= 21 { 21 }
        else { 8 }
    });
    let component = version["javaVersion"]["component"].as_str().map(str::to_string).unwrap_or_else(|| {
        match major {
            0..=8 => "jre-legacy",
            16 => "java-runtime-alpha",
            17 => "java-runtime-gamma",
            21 => "java-runtime-delta",
            25 => "java-runtime-epsilon",
            _ => "java-runtime-gamma",
        }.to_string()
    });
    (major, component)
}

fn runtime_executable(runtime_dir: &Path) -> PathBuf {
    let javaw = runtime_dir.join("bin").join("javaw.exe");
    if javaw.is_file() { javaw } else { runtime_dir.join("bin").join(if cfg!(target_os = "windows") { "java.exe" } else { "java" }) }
}

fn set_executable(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(path).map_err(|e| format!("Could not read runtime permissions: {e}"))?.permissions();
        permissions.set_mode(permissions.mode() | 0o755);
        fs::set_permissions(path, permissions).map_err(|e| format!("Could not set Java runtime permissions: {e}"))?;
    }
    Ok(())
}

async fn install_java_runtime(
    app: &AppHandle,
    http: &Client,
    root: &Path,
    component: &str,
) -> Result<PathBuf, String> {
    if component.is_empty() || component.len() > 40 || !component.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("Minecraft metadata contains an invalid Java runtime component.".to_string());
    }
    let platform = runtime_os_arch();
    if platform.is_empty() { return Err("This operating system or CPU architecture is not supported by Mojang's Java runtime catalog.".to_string()); }
    let manifest_index = get_json(http, JAVA_RUNTIME_MANIFEST).await?;
    let builds = manifest_index[component][platform].as_array()
        .ok_or_else(|| format!("Mojang does not publish the {component} Java runtime for {platform}."))?;
    let selected = builds.iter().find(|entry| entry["manifest"]["url"].as_str().is_some())
        .ok_or_else(|| "No usable Java runtime package was found.".to_string())?;
    let manifest_url = selected["manifest"]["url"].as_str().unwrap();
    let runtime_manifest = get_json(http, manifest_url).await?;
    let files = runtime_manifest["files"].as_object().ok_or_else(|| "Java runtime manifest has no file list.".to_string())?;
    let runtime_dir = root.join("runtime").join(component).join(platform);
    fs::create_dir_all(&runtime_dir).map_err(|e| format!("Could not create Java runtime folder: {e}"))?;

    let mut jobs: Vec<(PathBuf, String, String, u64, bool)> = Vec::new();
    let mut links: Vec<(PathBuf, String)> = Vec::new();
    for (relative, info) in files {
        let rel = safe_relative_path(relative)?;
        let target = runtime_dir.join(rel);
        match info["type"].as_str().unwrap_or("") {
            "directory" => fs::create_dir_all(&target).map_err(|e| format!("Could not prepare Java runtime directory: {e}"))?,
            "file" => {
                let raw = &info["downloads"]["raw"];
                let url = raw["url"].as_str().ok_or_else(|| format!("Runtime file {relative} has no download URL."))?;
                let hash = raw["sha1"].as_str().unwrap_or_default().to_string();
                let size = raw["size"].as_u64().unwrap_or(0);
                let executable = info["executable"].as_bool().unwrap_or(false);
                jobs.push((target, url.to_string(), hash, size, executable));
            }
            "link" => {
                if let Some(link_target) = info["target"].as_str() {
                    safe_relative_path(link_target)?;
                    links.push((target, link_target.to_string()));
                }
            }
            _ => {}
        }
    }
    let total = jobs.len() as u64;
    emit_progress(app, "java", format!("Installing Java {component} ({platform})"), 0, total);
    let completed = Arc::new(AtomicUsize::new(0));
    let app_clone = app.clone();
    let http_clone = http.clone();
    stream::iter(jobs.into_iter().map(|(path, url, hash, size, executable)| {
        let http = http_clone.clone();
        let completed = completed.clone();
        let app = app_clone.clone();
        async move {
            let expected_hash = if hash.is_empty() { None } else { Some(hash.as_str()) };
            download_verified(&http, &url, &path, expected_hash, Some(size)).await?;
            if executable { set_executable(&path)?; }
            let n = completed.fetch_add(1, Ordering::Relaxed) + 1;
            emit_progress(&app, "java", format!("Installing Java files ({n}/{total})"), n as u64, total);
            Ok::<(), String>(())
        }
    }))
    .buffer_unordered(8)
    .try_collect::<Vec<_>>()
    .await?;

    for (link_path, link_target) in links {
        let parent = link_path.parent().ok_or_else(|| "Invalid Java runtime link path.".to_string())?;
        let target_path = parent.join(safe_relative_path(&link_target)?);
        if !target_path.is_file() { continue; }
        if let Some(parent) = link_path.parent() { fs::create_dir_all(parent).map_err(|e| format!("Could not prepare Java runtime link: {e}"))?; }
        if link_path.exists() { let _ = fs::remove_file(&link_path); }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&target_path, &link_path)
                .map_err(|e| format!("Could not create Java runtime symbolic link: {e}"))?;
        }
        #[cfg(windows)]
        {
            fs::copy(&target_path, &link_path).map_err(|e| format!("Could not copy Java runtime link target: {e}"))?;
        }
    }
    let java = runtime_executable(&runtime_dir);
    if !java.is_file() {
        return Err(format!("Java runtime download completed, but the executable is missing: {}", java.display()));
    }
    let saved_manifest = runtime_dir.join(".slick-runtime-manifest.json");
    let manifest_bytes = serde_json::to_vec(&runtime_manifest)
        .map_err(|e| format!("Could not serialize Java runtime manifest: {e}"))?;
    fs::write(&saved_manifest, manifest_bytes)
        .map_err(|e| format!("Could not save Java runtime manifest: {e}"))?;
    Ok(java)
}

fn library_allowed(library: &Value) -> bool {
    let Some(rules) = library["rules"].as_array() else { return true; };
    let mut allowed = false;
    for rule in rules {
        let os = &rule["os"];
        let mut matches = true;
        if let Some(name) = os["name"].as_str() { matches &= name == current_os(); }
        if let Some(arch) = os["arch"].as_str() {
            let actual = if cfg!(target_arch = "x86_64") { "x86_64" } else if cfg!(target_arch = "aarch64") { "aarch64" } else { "x86" };
            matches &= arch == actual;
        }
        if matches {
            allowed = rule["action"].as_str() == Some("allow");
        }
    }
    allowed
}

fn required_library_files(version: &Value, root: &Path) -> Vec<(PathBuf, Option<u64>)> {
    let platform = current_os();
    let arch = if cfg!(target_arch = "x86_64") || cfg!(target_arch = "aarch64") { "64" } else { "32" };
    let mut paths = Vec::new();
    for library in version["libraries"].as_array().into_iter().flatten() {
        if !library_allowed(library) { continue; }
        let downloads = &library["downloads"];
        let artifact_path = downloads["artifact"]["path"].as_str()
            .map(str::to_string)
            .or_else(|| library["name"].as_str().and_then(maven_relative_path));
        if let Some(relative) = artifact_path {
            if let Ok(relative) = safe_relative_path(&relative) {
                paths.push((root.join("libraries").join(relative), downloads["artifact"]["size"].as_u64()));
            }
        }
        if let Some(classifier) = library["natives"][platform].as_str().map(|s| s.replace("${arch}", arch)) {
            let native = downloads["classifiers"].get(classifier.as_str());
            let relative = native.and_then(|entry| entry["path"].as_str().map(str::to_string))
                .or_else(|| library["name"].as_str().and_then(|name| maven_relative_path(&format!("{name}:{classifier}"))));
            if let Some(relative) = relative {
                if let Ok(relative) = safe_relative_path(&relative) {
                    let size = native.and_then(|entry| entry["size"].as_u64());
                    paths.push((root.join("libraries").join(relative), size));
                }
            }
        }
    }
    paths
}

fn path_has_expected_size(path: &Path, expected_size: Option<u64>) -> bool {
    path.is_file() && expected_size
        .map(|size| fs::metadata(path).map(|metadata| metadata.len() == size).unwrap_or(false))
        .unwrap_or(true)
}

fn directory_has_files(directory: &Path) -> bool {
    let Ok(entries) = fs::read_dir(directory) else { return false; };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() || (path.is_dir() && directory_has_files(&path)) {
            return true;
        }
    }
    false
}

fn missing_runtime_files(runtime_dir: &Path) -> u64 {
    let manifest_path = runtime_dir.join(".slick-runtime-manifest.json");
    let Ok(bytes) = fs::read(&manifest_path) else { return 1; };
    let Ok(manifest) = serde_json::from_slice::<Value>(&bytes) else { return 1; };
    let Some(files) = manifest["files"].as_object() else { return 1; };
    let mut missing = 0u64;
    for (relative, info) in files {
        let Ok(relative) = safe_relative_path(relative) else { missing += 1; continue; };
        let path = runtime_dir.join(relative);
        match info["type"].as_str().unwrap_or("") {
            "directory" if !path.is_dir() => missing += 1,
            "file" => {
                let size = info["downloads"]["raw"]["size"].as_u64();
                if !path_has_expected_size(&path, size) { missing += 1; }
            }
            "link" if !path.exists() => missing += 1,
            _ => {}
        }
    }
    if !runtime_executable(runtime_dir).is_file() { missing += 1; }
    missing
}

fn missing_installation_files(
    root: &Path,
    game_dir: &Path,
    version_id: &str,
    client_jar: &Path,
    version: &Value,
    runtime_dir: &Path,
    use_system_java: bool,
) -> Result<u64, String> {
    let mut missing = 0u64;
    let client_size = version["downloads"]["client"]["size"].as_u64();
    let client_matches = path_has_expected_size(client_jar, client_size);
    if !client_matches { missing += 1; }
    if !use_system_java {
        missing += missing_runtime_files(runtime_dir);
    }
    for (path, expected_size) in required_library_files(version, root) {
        if !path_has_expected_size(&path, expected_size) { missing += 1; }
    }
    let needs_natives = version["libraries"].as_array().into_iter().flatten()
        .any(|library| library_allowed(library) && library["natives"][current_os()].as_str().is_some());
    if needs_natives && !directory_has_files(&game_dir.join(".natives").join(version_id)) {
        missing += 1;
    }
    let asset_index_id = version["assetIndex"]["id"].as_str()
        .ok_or_else(|| "This Minecraft version does not provide a supported asset index.".to_string())?;
    let index_path = root.join("assets").join("indexes").join(format!("{asset_index_id}.json"));
    if !index_path.is_file() {
        missing += 1;
        return Ok(missing);
    }
    let index: Value = serde_json::from_slice(&fs::read(&index_path)
        .map_err(|e| format!("Could not read the asset index for {version_id}: {e}"))?)
        .map_err(|e| format!("The asset index for {version_id} is invalid: {e}"))?;
    let objects = index["objects"].as_object()
        .ok_or_else(|| "The Minecraft asset index has no object list.".to_string())?;
    for (name, object) in objects {
        let Some(hash) = object["hash"].as_str() else { missing += 1; continue; };
        if hash.len() != 40 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            missing += 1;
            continue;
        }
        let path = root.join("assets").join("objects").join(&hash[..2]).join(hash);
        let asset_size = object["size"].as_u64();
        if !path_has_expected_size(&path, asset_size) { missing += 1; }

        // Older versions use virtual or game-local copies of shared objects.
        // Confirm those copies exist too, so a partially interrupted repair is
        // not reported as launch-ready simply because the shared object exists.
        if index["virtual"].as_bool() == Some(true) {
            match safe_relative_path(name) {
                Ok(relative) if !path_has_expected_size(&root.join("assets").join("virtual").join("legacy").join(&relative), asset_size) => missing += 1,
                Err(_) => missing += 1,
                _ => {}
            }
        }
        if index["map_to_resources"].as_bool() == Some(true) {
            match safe_relative_path(name) {
                Ok(relative) if !path_has_expected_size(&game_dir.join("resources").join(&relative), asset_size) => missing += 1,
                Err(_) => missing += 1,
                _ => {}
            }
        }
    }
    Ok(missing)
}

fn maven_relative_path(name: &str) -> Option<String> {
    let (coordinate, extension) = name.split_once('@').map(|(a, b)| (a, b)).unwrap_or((name, "jar"));
    let parts: Vec<&str> = coordinate.split(':').collect();
    if parts.len() < 3 { return None; }
    let group = parts[0].replace('.', "/");
    let artifact = parts[1];
    let version = parts[2];
    let classifier = parts.get(3).map(|c| format!("-{c}")).unwrap_or_default();
    Some(format!("{group}/{artifact}/{version}/{artifact}-{version}{classifier}.{extension}"))
}

fn unpack_natives(archive_path: &Path, destination: &Path, exclusions: &[String]) -> Result<(), String> {
    let file = File::open(archive_path).map_err(|e| format!("Could not open native archive: {e}"))?;
    let mut archive = ZipArchive::new(file).map_err(|e| format!("Invalid native library archive: {e}"))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| format!("Could not read native archive entry: {e}"))?;
        let Some(relative) = entry.enclosed_name().map(Path::to_path_buf) else { continue; };
        let rel_string = relative.to_string_lossy().replace('\\', "/");
        if exclusions.iter().any(|exclude| rel_string.starts_with(exclude)) { continue; }
        let target = destination.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&target).map_err(|e| format!("Could not create native directory: {e}"))?;
        } else {
            if let Some(parent) = target.parent() { fs::create_dir_all(parent).map_err(|e| format!("Could not create native directory: {e}"))?; }
            let mut out = File::create(&target).map_err(|e| format!("Could not create native library: {e}"))?;
            io::copy(&mut entry, &mut out).map_err(|e| format!("Could not extract native library: {e}"))?;
        }
    }
    Ok(())
}

async fn install_libraries(
    app: &AppHandle,
    http: &Client,
    root: &Path,
    game_dir: &Path,
    version: &Value,
) -> Result<Vec<PathBuf>, String> {
    let mut classpath = Vec::new();
    let mut jobs = Vec::new();
    let mut queued_paths = std::collections::HashSet::new();
    let native_dir = game_dir.join(".natives").join(version["id"].as_str().unwrap_or("version"));
    fs::create_dir_all(&native_dir).map_err(|e| format!("Could not prepare native libraries: {e}"))?;
    let platform = current_os();
    let arch = if cfg!(target_arch = "x86_64") || cfg!(target_arch = "aarch64") { "64" } else { "32" };

    for library in version["libraries"].as_array().into_iter().flatten() {
        if !library_allowed(library) { continue; }
        let downloads = &library["downloads"];
        if let Some(artifact) = downloads["artifact"].as_object() {
            let relative = artifact.get("path").and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| library["name"].as_str().and_then(maven_relative_path))
                .ok_or_else(|| "A Minecraft library is missing its artifact path.".to_string())?;
            let rel = safe_relative_path(&relative)?;
            let url = artifact.get("url").and_then(Value::as_str).map(str::to_string)
                .or_else(|| {
                    let base = library["url"].as_str().unwrap_or("https://libraries.minecraft.net/");
                    Some(format!("{}/{relative}", base.trim_end_matches('/')))
                })
                .ok_or_else(|| format!("Library {relative} is missing its download URL."))?;
            let target = root.join("libraries").join(&rel);
            let hash = artifact.get("sha1").and_then(Value::as_str).unwrap_or_default().to_string();
            let size = artifact.get("size").and_then(Value::as_u64);
            if queued_paths.insert(target.clone()) {
                jobs.push((target.clone(), url, hash, size));
            }
            classpath.push(target);
        } else if let Some(name) = library["name"].as_str() {
            if let Some(relative) = maven_relative_path(name) {
                let rel = safe_relative_path(&relative)?;
                let base = library["url"].as_str().unwrap_or("https://libraries.minecraft.net/");
                let target = root.join("libraries").join(&rel);
                if queued_paths.insert(target.clone()) {
                    jobs.push((target.clone(), format!("{}{relative}", base.trim_end_matches('/').to_string() + "/"), String::new(), None));
                }
                classpath.push(target);
            }
        }

        let natives_key = library["natives"][platform].as_str().map(|s| s.replace("${arch}", arch));
        if let Some(classifier) = natives_key {
            if let Some(native) = downloads["classifiers"].get(classifier.as_str()).and_then(Value::as_object) {
                let relative = native.get("path").and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| library["name"].as_str().and_then(|n| maven_relative_path(&format!("{n}:{classifier}"))))
                    .ok_or_else(|| format!("Native library {classifier} has no file path."))?;
                let rel = safe_relative_path(&relative)?;
                let url = native.get("url").and_then(Value::as_str).ok_or_else(|| "Native library is missing its download URL.".to_string())?.to_string();
                let target = root.join("libraries").join(rel);
                let hash = native.get("sha1").and_then(Value::as_str).unwrap_or_default().to_string();
                let size = native.get("size").and_then(Value::as_u64);
                if queued_paths.insert(target.clone()) {
                    jobs.push((target.clone(), url, hash, size));
                }
                // Native extraction is performed after the archive download below.
            }
        }
    }

    let total = jobs.len() as u64;
    emit_progress(app, "libraries", "Downloading Minecraft libraries", 0, total);
    let completed = Arc::new(AtomicUsize::new(0));
    let app_clone = app.clone();
    let http_clone = http.clone();
    stream::iter(jobs.into_iter().map(|(path, url, hash, size)| {
        let http = http_clone.clone();
        let app = app_clone.clone();
        let completed = completed.clone();
        async move {
            download_verified(&http, &url, &path, if hash.is_empty() { None } else { Some(&hash) }, size).await?;
            let n = completed.fetch_add(1, Ordering::Relaxed) + 1;
            emit_progress(&app, "libraries", format!("Downloading libraries ({n}/{total})"), n as u64, total);
            Ok::<(), String>(())
        }
    }))
    .buffer_unordered(10)
    .try_collect::<Vec<_>>()
    .await?;

    // Extract the platform-native classifiers from their downloaded ZIP archives.
    for library in version["libraries"].as_array().into_iter().flatten().filter(|l| library_allowed(l)) {
        let Some(classifier) = library["natives"][platform].as_str().map(|s| s.replace("${arch}", arch)) else { continue; };
        let Some(native) = library["downloads"]["classifiers"].get(classifier.as_str()).and_then(Value::as_object) else { continue; };
        let relative = native.get("path").and_then(Value::as_str).map(str::to_string)
            .or_else(|| library["name"].as_str().and_then(|name| maven_relative_path(&format!("{name}:{classifier}"))));
        let Some(relative) = relative else { continue; };
        let archive = root.join("libraries").join(safe_relative_path(&relative)?);
        let excludes = library["extract"]["exclude"].as_array()
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>())
            .unwrap_or_else(|| vec!["META-INF/".to_string()]);
        unpack_natives(&archive, &native_dir, &excludes)?;
    }
    Ok(classpath)
}

async fn install_assets(app: &AppHandle, http: &Client, root: &Path, game_dir: &Path, version: &Value) -> Result<(), String> {
    let asset_index = &version["assetIndex"];
    let index_id = asset_index["id"].as_str().ok_or_else(|| "Minecraft version metadata has no asset index ID.".to_string())?;
    let index_url = asset_index["url"].as_str().ok_or_else(|| "Minecraft version metadata has no asset index URL.".to_string())?;
    let index_file = root.join("assets").join("indexes").join(format!("{index_id}.json"));
    download_verified(http, index_url, &index_file, asset_index["sha1"].as_str(), asset_index["size"].as_u64()).await?;
    let index: Value = serde_json::from_slice(&fs::read(&index_file).map_err(|e| format!("Could not read asset index: {e}"))?)
        .map_err(|e| format!("Invalid asset index: {e}"))?;
    let objects = index["objects"].as_object().ok_or_else(|| "Asset index contains no objects.".to_string())?;
    let completed = Arc::new(AtomicUsize::new(0));
    let app_clone = app.clone();
    let http_clone = http.clone();
    let mut unique_objects = std::collections::HashMap::<String, u64>::new();
    for object in objects.values() {
        let hash = object["hash"].as_str().unwrap_or_default().to_string();
        if let Some(size) = object["size"].as_u64() {
            unique_objects.entry(hash).or_insert(size);
        }
    }
    let tasks = unique_objects.into_iter().collect::<Vec<_>>();
    let total = tasks.len() as u64;
    emit_progress(app, "assets", format!("Downloading {total} unique game assets"), 0, total);
    stream::iter(tasks.into_iter().map(|(hash, size)| {
        let http = http_clone.clone();
        let app = app_clone.clone();
        let completed = completed.clone();
        let assets = root.join("assets");
        async move {
            if hash.len() != 40 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(format!("Invalid asset hash in the version asset index: {hash}."));
            }
            let object_path = assets.join("objects").join(&hash[..2]).join(&hash);
            let url = format!("https://resources.download.minecraft.net/{}/{}", &hash[..2], hash);
            download_verified(&http, &url, &object_path, Some(&hash), size).await?;
            let n = completed.fetch_add(1, Ordering::Relaxed) + 1;
            if n % 20 == 0 || n as u64 == total {
                emit_progress(&app, "assets", format!("Downloading game assets ({n}/{total})"), n as u64, total);
            }
            Ok::<(), String>(())
        }
    }))
    .buffer_unordered(16)
    .try_collect::<Vec<_>>()
    .await?;

    if index["virtual"].as_bool() == Some(true) {
        let virtual_root = root.join("assets").join("virtual").join("legacy");
        for (name, object) in objects {
            let relative = safe_relative_path(name)?;
            let hash = object["hash"].as_str().ok_or_else(|| format!("Asset {name} has no hash."))?;
            let source = root.join("assets").join("objects").join(&hash[..2]).join(hash);
            let target = virtual_root.join(relative);
            if let Some(parent) = target.parent() { fs::create_dir_all(parent).map_err(|e| format!("Could not create virtual asset folder: {e}"))?; }
            let expected_size = object["size"].as_u64();
            let target_matches = target.is_file() && expected_size
                .map(|size| fs::metadata(&target).map(|metadata| metadata.len() == size).unwrap_or(false))
                .unwrap_or(true);
            if !target_matches { fs::copy(source, target).map_err(|e| format!("Could not map legacy asset: {e}"))?; }
        }
    }
    if index["map_to_resources"].as_bool() == Some(true) {
        let resource_root = game_dir.join("resources");
        for (name, object) in objects {
            let relative = safe_relative_path(name)?;
            let hash = object["hash"].as_str().ok_or_else(|| format!("Asset {name} has no hash."))?;
            let source = root.join("assets").join("objects").join(&hash[..2]).join(hash);
            let target = resource_root.join(relative);
            if let Some(parent) = target.parent() { fs::create_dir_all(parent).map_err(|e| format!("Could not create resource folder: {e}"))?; }
            let expected_size = object["size"].as_u64();
            let target_matches = target.is_file() && expected_size
                .map(|size| fs::metadata(&target).map(|metadata| metadata.len() == size).unwrap_or(false))
                .unwrap_or(true);
            if !target_matches { fs::copy(source, target).map_err(|e| format!("Could not map resource asset: {e}"))?; }
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn download_minecraft_instance(app: AppHandle, instance_id: String) -> Result<InstallResult, String> {
    let (instance, game_dir) = get_instance(&app, &instance_id)?;
    let http = client()?;
    let root = minecraft_root(&app)?;
    emit_progress(&app, "manifest", "Checking Mojang version manifest", 0, 1);
    let manifest = get_json(&http, VERSION_MANIFEST).await?;
    let versions = manifest["versions"].as_array().ok_or_else(|| "Mojang version manifest is invalid.".to_string())?;
    let entry = versions.iter().find(|v| v["id"].as_str() == Some(instance.minecraft_version.as_str()))
        .ok_or_else(|| format!("Minecraft version {} is not present in the official version manifest.", instance.minecraft_version))?;
    let version_url = entry["url"].as_str().ok_or_else(|| "Selected version has no metadata URL.".to_string())?;
    let version_dir = root.join("versions").join(&instance.minecraft_version);
    fs::create_dir_all(&version_dir).map_err(|e| format!("Could not create version directory: {e}"))?;
    let version_json_path = version_dir.join(format!("{}.json", instance.minecraft_version));
    download_verified(
        &http,
        version_url,
        &version_json_path,
        entry["sha1"].as_str(),
        entry["size"].as_u64(),
    ).await?;
    let version_data: Value = serde_json::from_slice(
        &fs::read(&version_json_path).map_err(|e| format!("Could not read downloaded version metadata: {e}"))?
    ).map_err(|e| format!("Downloaded Minecraft version metadata is invalid: {e}"))?;
    if version_data["id"].as_str() != Some(instance.minecraft_version.as_str()) {
        return Err("Downloaded Minecraft metadata did not match the selected version.".to_string());
    }
    emit_progress(&app, "metadata", "Version metadata downloaded and verified", 1, 1);

    let client_download = &version_data["downloads"]["client"];
    let client_url = client_download["url"].as_str().ok_or_else(|| "Selected Minecraft version has no client JAR download.".to_string())?;
    let client_jar = version_dir.join(format!("{}.jar", instance.minecraft_version));
    emit_progress(&app, "client", "Downloading Minecraft client", 0, 1);
    download_verified(&http, client_url, &client_jar, client_download["sha1"].as_str(), client_download["size"].as_u64()).await?;
    emit_progress(&app, "client", "Minecraft client verified", 1, 1);

    let classpath = install_libraries(&app, &http, &root, &game_dir, &version_data).await?;
    install_assets(&app, &http, &root, &game_dir, &version_data).await?;

    if let Some(logging) = version_data["logging"]["client"].as_object() {
        if let Some(file_info) = logging.get("file") {
            if let (Some(url), Some(id)) = (file_info["url"].as_str(), file_info["id"].as_str()) {
                let target = version_dir.join(format!("{id}.xml"));
                download_verified(&http, url, &target, file_info["sha1"].as_str(), file_info["size"].as_u64()).await?;
            }
        }
    }

    let (major, component) = runtime_requirements(&version_data, &instance.minecraft_version);
    let _java_path = install_java_runtime(&app, &http, &root, &component).await?;
    let mut files_checked = 1 + classpath.len() as u64;

    if instance.loader != "Vanilla" {
        let (loader_id, loader_version) = install_loader_profile(
            &app, &http, &root, &game_dir, &instance.minecraft_version, &instance.loader, &component
        ).await?;
        save_installed_version_id(&app, &instance_id, &loader_id)?;
        let merged = resolved_version_data(&root, &instance.minecraft_version, &loader_id)?;
        let loader_classpath = install_libraries(&app, &http, &root, &game_dir, &merged).await?;
        files_checked = files_checked.saturating_add(loader_classpath.len() as u64);
        emit_progress(&app, "complete", format!("Minecraft {} with {} {} is installed", instance.minecraft_version, instance.loader, loader_version), 1, 1);
    } else {
        emit_progress(&app, "complete", format!("Minecraft {} is installed and verified", instance.minecraft_version), 1, 1);
    }
    let asset_count = version_data["assetIndex"]["id"].as_str()
        .and_then(|id| fs::read(root.join("assets").join("indexes").join(format!("{id}.json"))).ok())
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|index| index["objects"].as_object().map(|objects| objects.len() as u64))
        .unwrap_or(0);
    files_checked = files_checked.saturating_add(asset_count);
    Ok(InstallResult {
        version: instance.minecraft_version,
        game_directory: game_dir.to_string_lossy().to_string(),
        files_checked,
        runtime_major: major,
    })
}

fn rules_allow(value: &Value) -> bool {
    let Some(rules) = value["rules"].as_array() else { return true; };
    let mut allowed = false;
    for rule in rules {
        let os = &rule["os"];
        let mut matches = true;
        if let Some(name) = os["name"].as_str() { matches &= name == current_os(); }
        if let Some(arch) = os["arch"].as_str() {
            let actual = if cfg!(target_arch = "x86_64") { "x86_64" } else if cfg!(target_arch = "aarch64") { "aarch64" } else { "x86" };
            matches &= arch == actual;
        }
        if let Some(features) = rule["features"].as_object() {
            for (key, required) in features {
                let current = match key.as_str() {
                    "has_custom_resolution" | "is_demo_user" | "has_quick_plays_support" | "is_quick_play_singleplayer" | "is_quick_play_multiplayer" | "is_quick_play_realms" => false,
                    _ => false,
                };
                matches &= required.as_bool().unwrap_or(false) == current;
            }
        }
        if matches { allowed = rule["action"].as_str() == Some("allow"); }
    }
    allowed
}

fn expand_argument(value: &str, vars: &HashMap<String, String>) -> String {
    let mut result = value.to_string();
    for (key, value) in vars { result = result.replace(&format!("${{{key}}}"), value); }
    result
}

fn collect_arguments(array: Option<&Vec<Value>>, vars: &HashMap<String, String>) -> Vec<String> {
    let mut result = Vec::new();
    for item in array.into_iter().flatten() {
        if let Some(argument) = item.as_str() {
            result.push(expand_argument(argument, vars));
        } else if item.is_object() && rules_allow(&item) {
            let value = &item["value"];
            if let Some(argument) = value.as_str() { result.push(expand_argument(argument, vars)); }
            else if let Some(arguments) = value.as_array() {
                result.extend(arguments.iter().filter_map(Value::as_str).map(|s| expand_argument(s, vars)));
            }
        }
    }
    result
}

fn dashed_uuid(raw: &str) -> String {
    let clean = raw.replace('-', "");
    if clean.len() != 32 { return raw.to_string(); }
    format!("{}-{}-{}-{}-{}", &clean[0..8], &clean[8..12], &clean[12..16], &clean[16..20], &clean[20..32])
}

fn auth_snapshot() -> Result<Option<AuthSession>, String> {
    auth_session().lock().map(|guard| guard.clone()).map_err(|_| "Authentication state is unavailable.".to_string())
}

#[tauri::command]
pub fn get_minecraft_account() -> Result<Option<MinecraftAccount>, String> {
    Ok(auth_snapshot()?.map(|s| MinecraftAccount { username: s.username, uuid: s.uuid }))
}

#[tauri::command]
pub fn microsoft_sign_out() -> Result<(), String> {
    *auth_session().lock().map_err(|_| "Authentication state is unavailable.".to_string())? = None;
    Ok(())
}

#[tauri::command]
pub async fn begin_microsoft_sign_in(client_id: String) -> Result<DeviceLoginStart, String> {
    let client_id = client_id.trim();
    if client_id.len() < 8 || client_id.len() > 128 || !client_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("Enter the Microsoft Entra application (client) ID for SlickLauncher.".to_string());
    }
    let http = client()?;
    let response = http.post("https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode")
        .form(&[("client_id", client_id), ("scope", "XboxLive.signin offline_access")])
        .send().await.map_err(|e| format!("Could not start Microsoft sign-in: {e}"))?;
    if !response.status().is_success() { return Err(format!("Microsoft sign-in setup returned HTTP {}. Check the client ID and app registration.", response.status())); }
    let body: Value = response.json().await.map_err(|e| format!("Invalid Microsoft device-code response: {e}"))?;
    Ok(DeviceLoginStart {
        device_code: body["device_code"].as_str().ok_or_else(|| "Microsoft did not return a device code.".to_string())?.to_string(),
        user_code: body["user_code"].as_str().unwrap_or_default().to_string(),
        verification_uri: body["verification_uri"].as_str().unwrap_or("https://microsoft.com/devicelogin").to_string(),
        message: body["message"].as_str().unwrap_or("Open the verification page and enter the displayed code.").to_string(),
        expires_in: body["expires_in"].as_u64().unwrap_or(900),
        interval: body["interval"].as_u64().unwrap_or(5).max(5),
    })
}

#[tauri::command]
pub fn open_microsoft_verification_page() -> Result<(), String> {
    let url = "https://microsoft.com/devicelogin";
    #[cfg(target_os = "windows")]
    let result = Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    #[cfg(target_os = "macos")]
    let result = Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = Command::new("xdg-open").arg(url).spawn();
    result.map(|_| ()).map_err(|e| format!("Could not open browser: {e}"))
}

async fn xbox_exchange(http: &Client, microsoft_access_token: &str) -> Result<(String, String, String), String> {
    let xbl_response = http.post("https://user.auth.xboxlive.com/user/authenticate")
        .json(&json!({
            "Properties": { "AuthMethod": "RPS", "SiteName": "user.auth.xboxlive.com", "RpsTicket": format!("d={microsoft_access_token}") },
            "RelyingParty": "http://auth.xboxlive.com", "TokenType": "JWT"
        })).send().await.map_err(|e| format!("Xbox Live authentication failed: {e}"))?;
    if !xbl_response.status().is_success() { return Err(format!("Xbox Live authentication returned HTTP {}. Confirm the account can use Xbox services.", xbl_response.status())); }
    let xbl: Value = xbl_response.json().await.map_err(|e| format!("Invalid Xbox Live response: {e}"))?;
    let xbl_token = xbl["Token"].as_str().ok_or_else(|| "Xbox Live did not return a token.".to_string())?;
    let xui = xbl["DisplayClaims"]["xui"].as_array().and_then(|a| a.first())
        .ok_or_else(|| "Xbox Live response did not contain user claims.".to_string())?;
    let uhs = xui["uhs"].as_str().ok_or_else(|| "Xbox Live response did not contain a user hash.".to_string())?;
    let xuid = xui["xid"].as_str().or_else(|| xui["xuid"].as_str()).unwrap_or_default().to_string();

    let xsts_response = http.post("https://xsts.auth.xboxlive.com/xsts/authorize")
        .json(&json!({
            "Properties": { "SandboxId": "RETAIL", "UserTokens": [xbl_token] },
            "RelyingParty": "rp://api.minecraftservices.com/", "TokenType": "JWT"
        })).send().await.map_err(|e| format!("Xbox security-token authentication failed: {e}"))?;
    if !xsts_response.status().is_success() {
        let status = xsts_response.status();
        let body = xsts_response.text().await.unwrap_or_default();
        return Err(format!("Xbox security-token validation failed (HTTP {status}). {body}"));
    }
    let xsts: Value = xsts_response.json().await.map_err(|e| format!("Invalid Xbox security-token response: {e}"))?;
    let xsts_token = xsts["Token"].as_str().ok_or_else(|| "Xbox security-token response did not include a token.".to_string())?;
    Ok((uhs.to_string(), xsts_token.to_string(), xuid))
}

#[tauri::command]
pub async fn poll_microsoft_sign_in(client_id: String, device_code: String) -> Result<AuthPollResult, String> {
    let client_id = client_id.trim();
    if client_id.len() < 8 || client_id.len() > 128 || device_code.is_empty() || device_code.len() > 2048 {
        return Err("Invalid Microsoft sign-in session. Start sign-in again.".to_string());
    }
    let http = client()?;
    let response = http.post("https://login.microsoftonline.com/consumers/oauth2/v2.0/token")
        .form(&[
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("client_id", client_id),
            ("device_code", device_code.as_str()),
        ]).send().await.map_err(|e| format!("Microsoft token request failed: {e}"))?;
    let status = response.status();
    let token_body: Value = response.json().await.map_err(|e| format!("Invalid Microsoft token response: {e}"))?;
    if !status.is_success() {
        match token_body["error"].as_str().unwrap_or("") {
            "authorization_pending" => return Ok(AuthPollResult { status: "pending".to_string(), account: None, message: "Waiting for Microsoft account approval…".to_string(), poll_after_seconds: 5 }),
            "slow_down" => return Ok(AuthPollResult { status: "pending".to_string(), account: None, message: "Microsoft requested a slower sign-in check. Waiting…".to_string(), poll_after_seconds: 10 }),
            "authorization_declined" => return Err("Microsoft sign-in was declined.".to_string()),
            "expired_token" => return Err("The Microsoft device code expired. Start sign-in again.".to_string()),
            other => return Err(format!("Microsoft sign-in failed: {}", token_body["error_description"].as_str().unwrap_or(other))),
        }
    }
    let microsoft_token = token_body["access_token"].as_str().ok_or_else(|| "Microsoft did not return an access token.".to_string())?;
    let (uhs, xsts_token, xuid) = xbox_exchange(&http, microsoft_token).await?;
    let minecraft_response = http.post("https://api.minecraftservices.com/authentication/login_with_xbox")
        .json(&json!({ "identityToken": format!("XBL3.0 x={uhs};{xsts_token}") }))
        .send().await.map_err(|e| format!("Minecraft authentication failed: {e}"))?;
    if !minecraft_response.status().is_success() { return Err(format!("Minecraft authentication returned HTTP {}. The account may not have Java Edition access.", minecraft_response.status())); }
    let minecraft: Value = minecraft_response.json().await.map_err(|e| format!("Invalid Minecraft authentication response: {e}"))?;
    let access_token = minecraft["access_token"].as_str().ok_or_else(|| "Minecraft did not return a game access token.".to_string())?.to_string();

    let entitlements_response = http.get("https://api.minecraftservices.com/entitlements/mcstore")
        .bearer_auth(&access_token).send().await.map_err(|e| format!("Could not verify Minecraft ownership: {e}"))?;
    if !entitlements_response.status().is_success() { return Err(format!("Minecraft ownership check returned HTTP {}.", entitlements_response.status())); }
    let entitlements: Value = entitlements_response.json().await.map_err(|e| format!("Invalid Minecraft ownership response: {e}"))?;
    let owns_java = entitlements["items"].as_array().map(|items| items.iter().any(|item| {
        matches!(item["name"].as_str(), Some("product_minecraft" | "game_minecraft"))
    })).unwrap_or(false);
    if !owns_java { return Err("This Microsoft account does not have a Java Edition entitlement. Sign in with an account that owns Minecraft: Java Edition.".to_string()); }

    let profile_response = http.get("https://api.minecraftservices.com/minecraft/profile")
        .bearer_auth(&access_token).send().await.map_err(|e| format!("Could not load Minecraft profile: {e}"))?;
    if !profile_response.status().is_success() { return Err(format!("Minecraft profile lookup returned HTTP {}. The account may not have created a Java profile yet.", profile_response.status())); }
    let profile: Value = profile_response.json().await.map_err(|e| format!("Invalid Minecraft profile response: {e}"))?;
    let username = profile["name"].as_str().ok_or_else(|| "Minecraft profile has no player name.".to_string())?.to_string();
    let uuid = dashed_uuid(profile["id"].as_str().ok_or_else(|| "Minecraft profile has no UUID.".to_string())?);
    let account = MinecraftAccount { username: username.clone(), uuid: uuid.clone() };
    *auth_session().lock().map_err(|_| "Authentication state is unavailable.".to_string())? = Some(AuthSession { username, uuid, xuid, client_id: client_id.to_string(), access_token });
    Ok(AuthPollResult { status: "authenticated".to_string(), account: Some(account), message: "Minecraft account verified successfully.".to_string(), poll_after_seconds: 0 })
}

#[tauri::command]
pub fn launch_minecraft_instance(app: AppHandle, instance_id: String, ram_gb: u8) -> Result<String, String> {
    let (instance, game_dir) = get_instance(&app, &instance_id)?;
    if !(2..=16).contains(&ram_gb) { return Err("RAM allocation must be between 2 and 16 GB.".to_string()); }
    let auth = auth_snapshot()?.ok_or_else(|| "Sign in with a Microsoft account that owns Minecraft: Java Edition in Settings before launching.".to_string())?;
    let root = minecraft_root(&app)?;
    let game_version = instance.minecraft_version.clone();
    let selected_id = instance.installed_version_id.clone().unwrap_or_else(|| game_version.clone());
    let base_version_dir = root.join("versions").join(&game_version);
    let version_dir = root.join("versions").join(&selected_id);
    let client_jar = base_version_dir.join(format!("{game_version}.jar"));
    if !base_version_dir.join(format!("{game_version}.json")).is_file() || !client_jar.is_file() {
        return Err("Minecraft is not installed for this instance. Use Install / Repair first.".to_string());
    }
    if instance.loader != "Vanilla" && selected_id == game_version {
        return Err(format!("{} is not installed for this instance. Use Install / Repair first.", instance.loader));
    }
    let data = resolved_version_data(&root, &game_version, &selected_id)?;
    let main_class = data["mainClass"].as_str().ok_or_else(|| "Minecraft version has no main class.".to_string())?;
    let (_runtime_major, runtime_component) = runtime_requirements(&data, &game_version);
    let runtime_dir = root.join("runtime").join(&runtime_component).join(runtime_os_arch());
    let runtime_java = runtime_executable(&runtime_dir);
    let system_java = if cfg!(target_os = "windows") { "javaw.exe" } else { "java" };
    let system_java_path = PathBuf::from(system_java);
    let system_java_available = Command::new(&system_java_path).arg("-version")
        .stdout(Stdio::null()).stderr(Stdio::null()).status()
        .map(|status| status.success()).unwrap_or(false);
    let runtime_incomplete = missing_runtime_files(&runtime_dir) > 0;
    let use_system_java = (!runtime_java.is_file() || runtime_incomplete) && system_java_available;
    let java_path = if use_system_java { system_java_path } else { runtime_java };
    let missing = missing_installation_files(&root, &game_dir, &selected_id, &client_jar, &data, &runtime_dir, use_system_java)?;
    if missing > 0 {
        return Err(format!("Minecraft {game_version} is incomplete ({missing} required files are missing). Select Install / Repair before launching."));
    }
    let native_dir = game_dir.join(".natives").join(&selected_id);
    let libraries = data["libraries"].as_array().into_iter().flatten()
        .filter(|lib| library_allowed(lib))
        .filter_map(|lib| {
            let artifact = &lib["downloads"]["artifact"];
            artifact["path"].as_str().map(|relative| root.join("libraries").join(relative))
                .or_else(|| lib["name"].as_str().and_then(maven_relative_path).map(|relative| root.join("libraries").join(relative)))
        })
        .filter(|path| path.is_file())
        .collect::<Vec<_>>();
    let mut classpath_parts = libraries;
    classpath_parts.push(client_jar.clone());
    let separator = if cfg!(target_os = "windows") { ";" } else { ":" };
    let classpath = classpath_parts.iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>().join(separator);
    let asset_index = data["assetIndex"]["id"].as_str().unwrap_or(&game_version);
    let assets_dir = root.join("assets");
    let mut vars = HashMap::new();
    vars.insert("auth_player_name".to_string(), auth.username.clone());
    vars.insert("version_name".to_string(), selected_id.clone());
    vars.insert("game_directory".to_string(), game_dir.to_string_lossy().to_string());
    vars.insert("assets_root".to_string(), assets_dir.to_string_lossy().to_string());
    vars.insert("assets_index_name".to_string(), asset_index.to_string());
    vars.insert("game_assets".to_string(), assets_dir.join("virtual").join("legacy").to_string_lossy().to_string());
    vars.insert("auth_uuid".to_string(), auth.uuid.replace('-', ""));
    vars.insert("auth_access_token".to_string(), auth.access_token.clone());
    vars.insert("user_type".to_string(), "msa".to_string());
    vars.insert("version_type".to_string(), data["type"].as_str().unwrap_or("release").to_string());
    vars.insert("clientid".to_string(), auth.client_id.clone());
    vars.insert("auth_xuid".to_string(), auth.xuid.clone());
    vars.insert("user_properties".to_string(), "{}".to_string());
    vars.insert("natives_directory".to_string(), native_dir.to_string_lossy().to_string());
    vars.insert("library_directory".to_string(), root.join("libraries").to_string_lossy().to_string());
    vars.insert("classpath".to_string(), classpath.clone());
    vars.insert("classpath_separator".to_string(), separator.to_string());
    vars.insert("launcher_name".to_string(), "SlickLauncher".to_string());
    vars.insert("launcher_version".to_string(), "0.6.0".to_string());

    let mut jvm_args = collect_arguments(data["arguments"]["jvm"].as_array(), &vars);
    if jvm_args.is_empty() {
        jvm_args.extend(["-Djava.library.path=${natives_directory}".to_string(), "-cp".to_string(), "${classpath}".to_string()].into_iter().map(|s| expand_argument(&s, &vars)));
    }
    if !jvm_args.iter().any(|arg| arg.starts_with("-Xmx")) { jvm_args.push(format!("-Xmx{ram_gb}G")); }
    if !jvm_args.iter().any(|arg| arg.starts_with("-Xms")) { jvm_args.push("-Xms512M".to_string()); }
    let mut game_args = if let Some(arguments) = data["minecraftArguments"].as_str() {
        shell_words::split(arguments).map_err(|e| format!("Could not parse legacy Minecraft arguments: {e}"))?
            .iter().map(|s| expand_argument(s, &vars)).collect::<Vec<_>>()
    } else {
        collect_arguments(data["arguments"]["game"].as_array(), &vars)
    };
    if game_args.is_empty() {
        game_args.extend([
            "--username".to_string(), "${auth_player_name}".to_string(),
            "--version".to_string(), "${version_name}".to_string(),
            "--gameDir".to_string(), "${game_directory}".to_string(),
            "--assetsDir".to_string(), "${assets_root}".to_string(),
            "--assetIndex".to_string(), "${assets_index_name}".to_string(),
            "--uuid".to_string(), "${auth_uuid}".to_string(),
            "--accessToken".to_string(), "${auth_access_token}".to_string(),
            "--userType".to_string(), "msa".to_string(),
        ].iter().map(|s| expand_argument(s, &vars)));
    }
    let logging_dir = if version_dir.join("log4j2.xml").exists() { &version_dir } else { &base_version_dir };
    if let Some(logging) = data["logging"]["client"].as_object() {
        if let Some(argument) = logging.get("argument").and_then(Value::as_str) {
            let id = logging.get("file").and_then(|f| f["id"].as_str()).unwrap_or("log4j2.xml");
            let path = logging_dir.join(format!("{id}.xml"));
            if path.is_file() { jvm_args.push(argument.replace("${path}", &path.to_string_lossy())); }
        }
    }
    fs::create_dir_all(game_dir.join("logs")).map_err(|e| format!("Could not create game logs folder: {e}"))?;
    let process_log_path = game_dir.join("logs").join("slicklauncher-process.log");
    let log_file = File::create(&process_log_path).map_err(|e| format!("Could not open game process log: {e}"))?;
    let stderr_file = log_file.try_clone().map_err(|e| format!("Could not clone game process log: {e}"))?;
    let mut command = Command::new(&java_path);
    command.args(&jvm_args).arg(main_class).args(&game_args).current_dir(&game_dir)
        .stdout(Stdio::from(log_file)).stderr(Stdio::from(stderr_file));
    command.spawn().map_err(|e| format!("Could not start Minecraft with {}: {e}", java_path.display()))?;
    Ok(format!("Started Minecraft {game_version} ({}) for {}. Process output: {}", instance.loader, auth.username, process_log_path.display()))
}

