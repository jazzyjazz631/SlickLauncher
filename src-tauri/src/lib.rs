use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use reqwest::header::USER_AGENT;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha1::{Digest, Sha1};
use sha2::Sha512;
use std::{
    fs,
    io::{Cursor, Read},
    path::{Component, Path, PathBuf},
    process::Command,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager};
use zip::ZipArchive;

mod minecraft;

const APP_USER_AGENT: &str = "SlickLauncher/0.6.0 (desktop launcher)";
const MAX_DOWNLOAD_BYTES: usize = 100 * 1024 * 1024;
const MAX_MODPACK_BYTES: usize = 512 * 1024 * 1024;
const MAX_MODPACK_FILE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_MODPACK_TOTAL_FILES_BYTES: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    pub id: String,
    pub name: String,
    pub minecraft_version: String,
    pub loader: String,
    pub created_at: u64,
    pub path: String,
    #[serde(default)]
    pub installed_version_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct LocalProfile {
    pub username: String,
    pub skin_lookup: String,
    pub profile_mode: String,
}

impl Default for LocalProfile {
    fn default() -> Self {
        Self {
            username: "Player".to_string(),
            skin_lookup: String::new(),
            profile_mode: "offline".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    pub ram_gb: u8,
    pub compact_mode: bool,
    pub reduce_motion: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherState {
    pub instances: Vec<Instance>,
    pub local_profile: LocalProfile,
    pub preferences: Preferences,
}

impl Default for LauncherState {
    fn default() -> Self {
        Self {
            instances: Vec::new(),
            local_profile: LocalProfile::default(),
            preferences: Preferences {
                ram_gb: 4,
                compact_mode: false,
                reduce_motion: false,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModrinthProject {
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub downloads: u64,
    pub icon_url: Option<String>,
    pub project_type: String,
    pub categories: Vec<String>,
    pub versions: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModFile {
    pub file_name: String,
    pub display_name: String,
    pub enabled: bool,
    pub size_bytes: u64,
    #[serde(default)]
    pub dependencies_installed: u32,
    #[serde(default)]
    pub category: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkinLookup {
    pub username: String,
    pub uuid: String,
    pub model: String,
    pub skin_data_url: String,
    pub profile_mode: String,
    pub source: String,
}

fn data_file(app: &AppHandle) -> Result<PathBuf, String> {
    let root = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("Could not resolve application data directory: {error}"))?;
    fs::create_dir_all(&root).map_err(|error| format!("Could not create application data directory: {error}"))?;
    Ok(root.join("slicklauncher.json"))
}

pub(crate) fn instance_root(app: &AppHandle) -> Result<PathBuf, String> {
    let root = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("Could not resolve application data directory: {error}"))?
        .join("instances");
    fs::create_dir_all(&root).map_err(|error| format!("Could not create instances directory: {error}"))?;
    Ok(root)
}

pub(crate) fn load_state(app: &AppHandle) -> Result<LauncherState, String> {
    let path = data_file(app)?;
    if !path.exists() {
        let state = LauncherState::default();
        save_state(app, &state)?;
        return Ok(state);
    }
    let contents = fs::read_to_string(path).map_err(|error| format!("Could not read launcher settings: {error}"))?;
    serde_json::from_str(&contents).map_err(|error| format!("Launcher settings are invalid: {error}"))
}

fn save_state(app: &AppHandle, state: &LauncherState) -> Result<(), String> {
    let path = data_file(app)?;
    let contents = serde_json::to_string_pretty(state)
        .map_err(|error| format!("Could not serialize launcher settings: {error}"))?;
    fs::write(path, contents).map_err(|error| format!("Could not save launcher settings: {error}"))
}

fn safe_component(input: &str) -> String {
    let cleaned: String = input
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else if character.is_whitespace() {
                '-'
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(|character| character == '-' || character == '_');
    if trimmed.is_empty() {
        "instance".to_string()
    } else {
        trimmed.chars().take(40).collect()
    }
}

pub(crate) fn validate_instance_id(id: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > 80 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("Invalid instance identifier.".to_string());
    }
    Ok(())
}

#[tauri::command]
fn get_app_state(app: AppHandle) -> Result<LauncherState, String> {
    load_state(&app)
}

#[tauri::command]
fn create_instance(
    app: AppHandle,
    name: String,
    minecraft_version: String,
    loader: String,
) -> Result<LauncherState, String> {
    let trimmed_name = name.trim();
    if trimmed_name.is_empty() || trimmed_name.len() > 48 {
        return Err("Give the instance a name between 1 and 48 characters.".to_string());
    }
    if minecraft_version.trim().is_empty()
        || minecraft_version.len() > 32
        || !minecraft_version.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        || minecraft_version.contains("..")
    {
        return Err("Enter a valid Minecraft version identifier.".to_string());
    }
    let allowed_loaders = ["Vanilla", "Fabric", "Forge", "NeoForge", "Quilt"];
    if !allowed_loaders.contains(&loader.as_str()) {
        return Err("Unsupported mod loader.".to_string());
    }

    let now_duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("System clock error: {error}"))?;
    let now = now_duration.as_secs();
    let id = format!("instance-{}-{}", now_duration.as_nanos(), safe_component(trimmed_name).to_lowercase());
    let folder = instance_root(&app)?.join(&id);
    for child in ["mods", "resourcepacks", "shaderpacks", "screenshots", "saves", "logs"] {
        fs::create_dir_all(folder.join(child))
            .map_err(|error| format!("Could not prepare {child} folder: {error}"))?;
    }

    let instance = Instance {
        id,
        name: trimmed_name.to_string(),
        minecraft_version: minecraft_version.trim().to_string(),
        loader,
        created_at: now,
        path: folder.to_string_lossy().to_string(),
        installed_version_id: None,
    };
    let metadata = serde_json::to_string_pretty(&instance)
        .map_err(|error| format!("Could not serialize instance metadata: {error}"))?;
    fs::write(folder.join("instance.json"), metadata)
        .map_err(|error| format!("Could not save instance metadata: {error}"))?;

    let mut state = load_state(&app)?;
    state.instances.insert(0, instance);
    save_state(&app, &state)?;
    Ok(state)
}

#[tauri::command]
fn set_local_profile(
    app: AppHandle,
    username: String,
    skin_lookup: String,
    profile_mode: String,
) -> Result<LauncherState, String> {
    let username = username.trim();
    if username.is_empty()
        || username.len() > 16
        || !username.chars().all(|character| character.is_ascii_alphanumeric() || character == '_')
    {
        return Err("Minecraft profile names must be 1 to 16 letters, numbers or underscores.".to_string());
    }
    if profile_mode != "offline" && profile_mode != "online" {
        return Err("Profile mode must be offline or online.".to_string());
    }
    let skin_lookup = skin_lookup.trim();
    if !skin_lookup.is_empty()
        && (skin_lookup.len() > 16
            || !skin_lookup.chars().all(|character| character.is_ascii_alphanumeric() || character == '_'))
    {
        return Err("Skin lookup names must be 1 to 16 letters, numbers or underscores.".to_string());
    }
    let mut state = load_state(&app)?;
    state.local_profile.username = username.to_string();
    state.local_profile.skin_lookup = skin_lookup.to_string();
    state.local_profile.profile_mode = profile_mode;
    save_state(&app, &state)?;
    Ok(state)
}

#[tauri::command]
fn save_preferences(app: AppHandle, preferences: Preferences) -> Result<LauncherState, String> {
    if !(2..=16).contains(&preferences.ram_gb) {
        return Err("Memory allocation must be between 2 and 16 GB.".to_string());
    }
    let mut state = load_state(&app)?;
    state.preferences = preferences;
    save_state(&app, &state)?;
    Ok(state)
}

#[tauri::command]
fn open_instance_folder(app: AppHandle, instance_id: String) -> Result<(), String> {
    validate_instance_id(&instance_id)?;
    let root = instance_root(&app)?;
    let target = root.join(&instance_id);
    if !target.is_dir() {
        return Err("That instance folder does not exist.".to_string());
    }
    #[cfg(target_os = "windows")]
    let result = Command::new("explorer").arg(&target).spawn();
    #[cfg(target_os = "macos")]
    let result = Command::new("open").arg(&target).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = Command::new("xdg-open").arg(&target).spawn();
    result.map(|_| ()).map_err(|error| format!("Could not open instance folder: {error}"))
}

#[tauri::command]
async fn modrinth_search(
    query: String,
    project_type: String,
    loader: String,
    minecraft_version: String,
) -> Result<Vec<ModrinthProject>, String> {
    let allowed_types = ["mod", "shader", "resourcepack", "modpack"];
    if !allowed_types.contains(&project_type.as_str()) {
        return Err("Unsupported Modrinth project type.".to_string());
    }
    let mut facets: Vec<Vec<String>> = vec![vec![format!("project_type:{project_type}")]];
    if project_type == "mod" && !loader.is_empty() && loader != "all" {
        facets.push(vec![format!("categories:{loader}")]);
    }
    if !minecraft_version.is_empty() && minecraft_version != "all" {
        facets.push(vec![format!("versions:{minecraft_version}")]);
    }

    let facets_json = serde_json::to_string(&facets).map_err(|error| error.to_string())?;
    let client = reqwest::Client::new();
    let response = client
        .get("https://api.modrinth.com/v2/search")
        .header(USER_AGENT, APP_USER_AGENT)
        .query(&[
            ("query", query.trim()),
            ("limit", "24"),
            ("facets", facets_json.as_str()),
        ])
        .send()
        .await
        .map_err(|error| format!("Modrinth request failed: {error}"))?;
    if !response.status().is_success() {
        return Err(format!("Modrinth returned HTTP {}.", response.status()));
    }
    let payload: Value = response.json().await.map_err(|error| format!("Could not read Modrinth response: {error}"))?;
    let hits = payload["hits"].as_array().ok_or_else(|| "Modrinth returned an unexpected response.".to_string())?;
    let projects = hits
        .iter()
        .map(|hit| ModrinthProject {
            project_id: hit["project_id"].as_str().unwrap_or_default().to_string(),
            slug: hit["slug"].as_str().unwrap_or_default().to_string(),
            title: hit["title"].as_str().unwrap_or("Untitled project").to_string(),
            description: hit["description"].as_str().unwrap_or_default().to_string(),
            author: hit["author"].as_str().unwrap_or("Unknown author").to_string(),
            downloads: hit["downloads"].as_u64().unwrap_or_default(),
            icon_url: hit["icon_url"].as_str().map(str::to_string),
            project_type: hit["project_type"].as_str().unwrap_or("mod").to_string(),
            categories: hit["categories"].as_array().map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default(),
            versions: hit["versions"].as_array().map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default(),
        })
        .filter(|project| !project.project_id.is_empty())
        .collect();
    Ok(projects)
}

async fn fetch_compatible_modrinth_version(
    client: &reqwest::Client,
    project_id: &str,
    version_id: Option<&str>,
    minecraft_version: &str,
    loader: &str,
) -> Result<Value, String> {
    let url = if let Some(version_id) = version_id {
        if version_id.is_empty() || version_id.len() > 64 || !version_id.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err("Modrinth returned an invalid dependency version ID.".to_string());
        }
        format!("https://api.modrinth.com/v2/version/{version_id}")
    } else {
        let game_versions = serde_json::to_string(&vec![minecraft_version.to_string()]).map_err(|e| e.to_string())?;
        let loaders = serde_json::to_string(&vec![loader.to_string()]).map_err(|e| e.to_string())?;
        let mut request = client.get(format!("https://api.modrinth.com/v2/project/{project_id}/version"));
        request = request.query(&[("game_versions", game_versions.as_str()), ("loaders", loaders.as_str())]);
        let response = request.send().await.map_err(|e| format!("Could not retrieve a compatible dependency version: {e}"))?;
        if !response.status().is_success() {
            return Err(format!("Modrinth returned HTTP {} while resolving a dependency.", response.status()));
        }
        let versions: Vec<Value> = response.json().await.map_err(|e| format!("Invalid dependency response: {e}"))?;
        let version = versions.into_iter().next().ok_or_else(|| format!("No compatible version was found for required dependency {project_id}."))?;
        return Ok(version);
    };

    let response = client.get(&url).send().await.map_err(|e| format!("Could not retrieve pinned dependency version: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("Modrinth returned HTTP {} for a pinned dependency.", response.status()));
    }
    let version: Value = response.json().await.map_err(|e| format!("Invalid pinned dependency response: {e}"))?;
    let games = version["game_versions"].as_array().into_iter().flatten().filter_map(Value::as_str);
    if !games.into_iter().any(|v| v == minecraft_version) {
        return Err(format!("A required dependency is not compatible with Minecraft {minecraft_version}."));
    }
    let loaders = version["loaders"].as_array().into_iter().flatten().filter_map(Value::as_str);
    if !loaders.into_iter().any(|v| v == loader) {
        return Err(format!("A required dependency is not compatible with the {loader} loader."));
    }
    Ok(version)
}

async fn read_response_limited(
    mut response: reqwest::Response,
    maximum_size: u64,
    expected_size: Option<u64>,
) -> Result<Vec<u8>, String> {
    if let Some(length) = response.content_length() {
        if length > maximum_size || expected_size.map(|size| size != length).unwrap_or(false) {
            return Err("The download size did not match the allowed size or published metadata.".to_string());
        }
    }
    let capacity = expected_size.unwrap_or(0).min(maximum_size).min(16 * 1024 * 1024) as usize;
    let mut bytes = Vec::with_capacity(capacity);
    while let Some(chunk) = response.chunk().await.map_err(|e| format!("Could not read download stream: {e}"))? {
        let next_size = bytes.len() as u64 + chunk.len() as u64;
        if next_size > maximum_size || expected_size.map(|size| next_size > size).unwrap_or(false) {
            return Err("The download exceeded its allowed or published size.".to_string());
        }
        bytes.extend_from_slice(&chunk);
    }
    if expected_size.map(|size| bytes.len() as u64 != size).unwrap_or(false) {
        return Err("The downloaded file size did not match its published metadata.".to_string());
    }
    Ok(bytes)
}

async fn download_modrinth_version_file(
    client: &reqwest::Client,
    version: &Value,
    target_dir: &Path,
    allow_existing: bool,
) -> Result<(String, u64), String> {
    let files = version["files"].as_array().ok_or_else(|| "A Modrinth version has no file list.".to_string())?;
    let selected = files.iter().find(|f| f["primary"].as_bool() == Some(true)).or_else(|| files.first())
        .ok_or_else(|| "A Modrinth version has no downloadable files.".to_string())?;
    let url = selected["url"].as_str().ok_or_else(|| "A Modrinth file has no URL.".to_string())?;
    let parsed = reqwest::Url::parse(url).map_err(|_| "Modrinth returned an invalid download URL.".to_string())?;
    let host = parsed.host_str().unwrap_or_default();
    if !is_secure_https_url(&parsed) || !(host == "cdn.modrinth.com" || host.ends_with(".cdn.modrinth.com")) {
        return Err("The download URL did not match the trusted Modrinth CDN.".to_string());
    }
    let file_name = selected["filename"].as_str().ok_or_else(|| "A Modrinth file has no filename.".to_string())?;
    let path_name = Path::new(file_name).file_name().and_then(|n| n.to_str()).ok_or_else(|| "Invalid Modrinth filename.".to_string())?;
    if path_name != file_name || file_name.contains('/') || file_name.contains('\\') || !file_name.to_ascii_lowercase().ends_with(".jar") {
        return Err("A mod file must use a safe .jar filename.".to_string());
    }
    let target = target_dir.join(file_name);
    if target.exists() {
        if allow_existing {
            let expected_size = selected["size"].as_u64();
            let size_matches = expected_size.map(|size| fs::metadata(&target).map(|m| m.len() == size).unwrap_or(false)).unwrap_or(false);
            let hash_matches = if let Some(expected_hash) = selected["hashes"]["sha1"].as_str() {
                fs::read(&target).map(|bytes| format!("{:x}", Sha1::digest(&bytes)).eq_ignore_ascii_case(expected_hash)).unwrap_or(false)
            } else {
                false
            };
            if size_matches && hash_matches {
                return Ok((file_name.to_string(), fs::metadata(&target).map(|m| m.len()).unwrap_or(0)));
            }
        }
        return Err(format!("The mod file {file_name} already exists with different or unverified contents."));
    }
    let expected_size = selected["size"].as_u64().unwrap_or(0);
    if expected_size > MAX_DOWNLOAD_BYTES as u64 {
        return Err(format!("The mod file {file_name} exceeds the 100 MB safety limit."));
    }
    let response = client.get(url).send().await.map_err(|e| format!("Mod download failed: {e}"))?;
    if !response.status().is_success() { return Err(format!("Mod download returned HTTP {}.", response.status())); }
    let final_url = response.url();
    let final_host = final_url.host_str().unwrap_or_default();
    if !is_secure_https_url(final_url) || (final_host != "cdn.modrinth.com" && final_host != "cdn-raw.modrinth.com") {
        return Err("The final mod download host was not an approved HTTPS Modrinth CDN host.".to_string());
    }
    let bytes = read_response_limited(response, MAX_DOWNLOAD_BYTES as u64, if expected_size == 0 { None } else { Some(expected_size) }).await?;
    if let Some(expected_hash) = selected["hashes"]["sha1"].as_str() {
        let actual = format!("{:x}", Sha1::digest(&bytes));
        if !actual.eq_ignore_ascii_case(expected_hash) { return Err(format!("The downloaded mod {file_name} failed SHA-1 verification.")); }
    }
    let temporary = target_dir.join(format!("{file_name}.{}.{}.slick-part", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()));
    fs::write(&temporary, &bytes).map_err(|e| format!("Could not write temporary mod file: {e}"))?;
    if let Err(error) = fs::rename(&temporary, &target) {
        let _ = fs::remove_file(&temporary);
        return Err(format!("Could not activate mod file {file_name}: {error}"));
    }
    Ok((file_name.to_string(), bytes.len() as u64))
}

fn is_secure_https_url(url: &reqwest::Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port_or_known_default() == Some(443)
}

fn is_allowed_pack_host(host: &str) -> bool {
    host == "cdn.modrinth.com"
        || host == "cdn-raw.modrinth.com"
        || host.ends_with(".cdn.modrinth.com")
        || host == "github.com"
        || host == "raw.githubusercontent.com"
        || host.ends_with(".githubusercontent.com")
        || host == "gitlab.com"
        || host.ends_with(".gitlabusercontent.com")

}

struct TemporaryPackDirectory(PathBuf);

impl Drop for TemporaryPackDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn collect_pack_files(root: &Path, current: &Path, output: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(current).map_err(|e| format!("Could not inspect staged modpack files: {e}"))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("Could not inspect staged modpack entry: {e}"))?;
        let kind = entry.file_type().map_err(|e| format!("Could not inspect staged modpack entry type: {e}"))?;
        let path = entry.path();
        if kind.is_symlink() {
            return Err("The modpack staging folder contains an unexpected symbolic link.".to_string());
        }
        if kind.is_dir() {
            collect_pack_files(root, &path, output)?;
        } else if kind.is_file() {
            let relative = path.strip_prefix(root).map_err(|_| "A staged modpack path escaped its staging directory.".to_string())?;
            output.push(relative.to_path_buf());
        }
    }
    Ok(())
}

fn ensure_safe_pack_parent(root: &Path, parent: &Path) -> Result<(), String> {
    let relative = parent.strip_prefix(root).map_err(|_| "A modpack destination escaped the instance directory.".to_string())?;
    let mut current = root.to_path_buf();
    for component in relative.components() {
        match component {
            Component::Normal(value) => current.push(value),
            _ => return Err("The modpack destination contains an invalid path component.".to_string()),
        }
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => return Err("The modpack destination passes through a symbolic link. Remove the link and retry.".to_string()),
            Ok(metadata) if !metadata.is_dir() => return Err("A modpack destination parent is not a directory.".to_string()),
            Ok(_) => {},
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&current).map_err(|e| format!("Could not create a modpack destination folder: {e}"))?;
            }
            Err(error) => return Err(format!("Could not inspect a modpack destination folder: {error}")),
        }
    }
    Ok(())
}

fn commit_pack_files(game_dir: &Path, stage_dir: &Path, files: &[PathBuf]) -> Result<(), String> {
    let backup_root = stage_dir.join(".slick-backup");
    let mut committed: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    for relative in files {
        let source = stage_dir.join(relative);
        let target = game_dir.join(relative);
        if target.is_dir() {
            for (prior_target, prior_backup) in committed.iter().rev() {
                let _ = fs::remove_file(prior_target);
                if let Some(backup) = prior_backup {
                    if backup.exists() {
                        if let Some(parent) = prior_target.parent() { let _ = fs::create_dir_all(parent); }
                        let _ = fs::rename(backup, prior_target);
                    }
                }
            }
            return Err(format!("A directory already exists where the modpack needs to place {}.", relative.display()));
        }
        let parent = target.parent().ok_or_else(|| "Invalid modpack destination path.".to_string())?;
        if let Err(error) = ensure_safe_pack_parent(game_dir, parent) {
            for (prior_target, prior_backup) in committed.iter().rev() {
                let _ = fs::remove_file(prior_target);
                if let Some(backup) = prior_backup {
                    if backup.exists() {
                        if let Some(parent) = prior_target.parent() { let _ = fs::create_dir_all(parent); }
                        let _ = fs::rename(backup, prior_target);
                    }
                }
            }
            return Err(format!("Could not create a modpack destination folder: {error}"));
        }
        let backup = if fs::symlink_metadata(&target).is_ok() {
            let backup = backup_root.join(relative);
            if let Some(parent) = backup.parent() {
                if let Err(error) = fs::create_dir_all(parent) {
                    for (prior_target, prior_backup) in committed.iter().rev() {
                        let _ = fs::remove_file(prior_target);
                        if let Some(previous_backup) = prior_backup {
                            if previous_backup.exists() {
                                if let Some(parent) = prior_target.parent() { let _ = fs::create_dir_all(parent); }
                                let _ = fs::rename(previous_backup, prior_target);
                            }
                        }
                    }
                    return Err(format!("Could not prepare modpack rollback folder: {error}"));
                }
            }
            if let Err(error) = fs::rename(&target, &backup) {
                for (prior_target, prior_backup) in committed.iter().rev() {
                    let _ = fs::remove_file(prior_target);
                    if let Some(previous_backup) = prior_backup {
                        if previous_backup.exists() {
                            if let Some(parent) = prior_target.parent() { let _ = fs::create_dir_all(parent); }
                            let _ = fs::rename(previous_backup, prior_target);
                        }
                    }
                }
                return Err(format!("Could not preserve an existing file before importing the modpack: {error}"));
            }
            Some(backup)
        } else { None };
        if let Err(error) = fs::rename(&source, &target) {
            if let Some(backup_path) = backup.as_ref() {
                let _ = fs::rename(backup_path, &target);
            }
            for (prior_target, prior_backup) in committed.iter().rev() {
                let _ = fs::remove_file(prior_target);
                if let Some(previous_backup) = prior_backup {
                    if previous_backup.exists() {
                        if let Some(parent) = prior_target.parent() { let _ = fs::create_dir_all(parent); }
                        let _ = fs::rename(previous_backup, prior_target);
                    }
                }
            }
            return Err(format!("Could not activate imported modpack file: {error}"));
        }
        committed.push((target, backup));
    }
    Ok(())
}

fn safe_pack_relative_path(raw: &str) -> Result<PathBuf, String> {
    if raw.is_empty() || raw.len() > 512 || raw.contains('\0') {
        return Err("The modpack contains an invalid destination path.".to_string());
    }
    let normalized = raw.replace('\\', "/");
    let path = Path::new(&normalized);
    if path.is_absolute() || normalized.starts_with('/') || normalized.contains(':') {
        return Err("The modpack contains an absolute or drive-qualified path.".to_string());
    }
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(value) => clean.push(value),
            _ => return Err("The modpack contains a path traversal entry.".to_string()),
        }
    }
    if clean.as_os_str().is_empty() {
        return Err("The modpack contains an empty destination path.".to_string());
    }
    if clean.components().next().and_then(|part| part.as_os_str().to_str()) == Some(".slick-backup") {
        return Err("The modpack uses a reserved internal launcher path.".to_string());
    }
    Ok(clean)
}

fn write_pack_file(root: &Path, relative: &Path, bytes: &[u8]) -> Result<(), String> {
    let target = root.join(relative);
    let parent = target.parent().ok_or_else(|| "Invalid modpack destination path.".to_string())?;
    fs::create_dir_all(parent).map_err(|e| format!("Could not prepare modpack directory: {e}"))?;
    let temp = parent.join(format!(".slick-{}-{}.part", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()));
    fs::write(&temp, bytes).map_err(|e| format!("Could not write modpack file: {e}"))?;
    if target.exists() {
        fs::remove_file(&target).map_err(|e| format!("Could not replace an existing modpack file: {e}"))?;
    }
    if let Err(error) = fs::rename(&temp, &target) {
        let _ = fs::remove_file(&temp);
        return Err(format!("Could not activate modpack file: {error}"));
    }
    Ok(())
}

async fn download_pack_file(client: &reqwest::Client, url: &str, expected_size: u64, maximum_size: u64, expected_sha1: &str, expected_sha512: &str) -> Result<Vec<u8>, String> {
    let parsed = reqwest::Url::parse(url).map_err(|_| "A modpack file has an invalid URL.".to_string())?;
    let host = parsed.host_str().unwrap_or_default();
    if !is_secure_https_url(&parsed) || !is_allowed_pack_host(host) {
        return Err(format!("A modpack file uses a host that is not allow-listed: {host}"));
    }
    if expected_size == 0 || expected_size > maximum_size {
        return Err("A modpack file has an invalid or excessive declared size.".to_string());
    }
    if expected_sha1.len() != 40 || !expected_sha1.chars().all(|c| c.is_ascii_hexdigit())
        || expected_sha512.len() != 128 || !expected_sha512.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("A modpack file is missing a valid SHA-1 or SHA-512 checksum.".to_string());
    }
    let response = client.get(url).send().await.map_err(|e| format!("Modpack file download failed: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("Modpack file download returned HTTP {}.", response.status()));
    }
    let final_url = response.url();
    let final_host = final_url.host_str().unwrap_or_default();
    if !is_secure_https_url(final_url) || !is_allowed_pack_host(final_host) {
        return Err(format!("A modpack download redirected to a host that is not allow-listed: {final_host}"));
    }
    let bytes = read_response_limited(response, maximum_size, Some(expected_size)).await?;
    let actual = format!("{:x}", Sha1::digest(&bytes));
    if !actual.eq_ignore_ascii_case(expected_sha1) {
        return Err("A modpack file failed SHA-1 verification.".to_string());
    }
    let actual_sha512 = format!("{:x}", Sha512::digest(&bytes));
    if !actual_sha512.eq_ignore_ascii_case(expected_sha512) {
        return Err("A modpack file failed SHA-512 verification.".to_string());
    }
    Ok(bytes.to_vec())
}

async fn install_modrinth_pack_archive(
    client: &reqwest::Client,
    archive_bytes: Vec<u8>,
    instance: &Instance,
    game_dir: &Path,
) -> Result<(String, usize), String> {
    if archive_bytes.len() > MAX_MODPACK_BYTES {
        return Err("The modpack archive exceeds the 512 MB safety limit.".to_string());
    }
    let cursor = Cursor::new(archive_bytes);
    let mut archive = ZipArchive::new(cursor).map_err(|e| format!("The downloaded modpack is not a valid ZIP archive: {e}"))?;
    if archive.len() > 10_000 {
        return Err("The modpack contains too many archive entries.".to_string());
    }
    let index_bytes = {
        let mut index = archive.by_name("modrinth.index.json")
            .map_err(|_| "The modpack is missing modrinth.index.json.".to_string())?;
        if index.size() > 4 * 1024 * 1024 {
            return Err("The modpack index is larger than 4 MB.".to_string());
        }
        let mut bytes = Vec::new();
        index.read_to_end(&mut bytes).map_err(|e| format!("Could not read modpack index: {e}"))?;
        bytes
    };
    let index: Value = serde_json::from_slice(&index_bytes).map_err(|e| format!("The modpack index is invalid: {e}"))?;
    if index["formatVersion"].as_u64() != Some(1) || index["game"].as_str() != Some("minecraft") {
        return Err("Only version 1 Modrinth Minecraft modpacks are supported.".to_string());
    }
    let pack_mc = index["dependencies"]["minecraft"].as_str().unwrap_or_default();
    if pack_mc != instance.minecraft_version {
        return Err(format!("This modpack requires Minecraft {pack_mc}, but the selected instance uses {}.", instance.minecraft_version));
    }
    let pack_loaders = [
        ("fabric-loader", "Fabric"),
        ("forge", "Forge"),
        ("neoforge", "NeoForge"),
        ("quilt-loader", "Quilt"),
    ].iter().filter_map(|(key, name)| index["dependencies"][*key].as_str().map(|version| (*name, version))).collect::<Vec<_>>();
    if pack_loaders.len() > 1 {
        return Err("The modpack manifest declares more than one mod loader.".to_string());
    }
    if let Some((required_loader, required_version)) = pack_loaders.first().copied() {
        if instance.loader != required_loader {
            return Err(format!("This modpack requires {required_loader} {required_version}, but the selected instance uses {}. Create an instance with the matching loader first.", instance.loader));
        }
        let installed_id = instance.installed_version_id.as_deref()
            .ok_or_else(|| format!("Install or repair the {required_loader} profile before importing this pack. The pack requires {required_loader} {required_version}."))?;
        if !installed_id.contains(required_version) {
            return Err(format!("This modpack requires {required_loader} {required_version}, while the installed launcher profile is {installed_id}. Reinstall a compatible loader before importing the pack."));
        }
    } else if instance.loader != "Vanilla" {
        return Err("This modpack does not declare a mod loader, but the selected instance is modded.".to_string());
    }

    let files = index["files"].as_array().ok_or_else(|| "The modpack index has no files list.".to_string())?;
    if files.len() > 5_000 {
        return Err("The modpack lists more than 5,000 external files.".to_string());
    }
    fs::create_dir_all(game_dir).map_err(|e| format!("Could not prepare the target instance folder: {e}"))?;
    let stage_path = game_dir.join(format!(".slick-modpack-stage-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()));
    fs::create_dir_all(&stage_path).map_err(|e| format!("Could not prepare a temporary modpack staging folder: {e}"))?;
    let _stage_cleanup = TemporaryPackDirectory(stage_path.clone());
    let mut total_bytes = 0u64;
    let mut installed = 0usize;
    for item in files {
        let client_env = item["env"]["client"].as_str().unwrap_or("required");
        if client_env != "required" {
            continue;
        }
        let relative = safe_pack_relative_path(item["path"].as_str().unwrap_or_default())?;
        let downloads = item["downloads"].as_array().ok_or_else(|| "A required modpack file has no download list. CurseForge-only files need to be added manually in this build.".to_string())?;
        if downloads.is_empty() {
            return Err("A required modpack file has no direct download URL. It may need a manual download.".to_string());
        }
        let size = item["fileSize"].as_u64().unwrap_or(0);
        total_bytes = total_bytes.saturating_add(size);
        if total_bytes > MAX_MODPACK_TOTAL_FILES_BYTES {
            return Err("The total modpack download size exceeds the 2 GB safety limit.".to_string());
        }
        let hash = item["hashes"]["sha1"].as_str().unwrap_or_default();
        let hash512 = item["hashes"]["sha512"].as_str().unwrap_or_default();
        let mut downloaded = None;
        let mut last_error = String::new();
        for url in downloads.iter().filter_map(Value::as_str) {
            match download_pack_file(client, url, size, MAX_MODPACK_FILE_BYTES, hash, hash512).await {
                Ok(bytes) => { downloaded = Some(bytes); break; },
                Err(error) => last_error = error,
            }
        }
        let bytes = downloaded.ok_or_else(|| if last_error.is_empty() { "No usable HTTPS download URL was supplied for a required modpack file.".to_string() } else { last_error })?;
        write_pack_file(&stage_path, &relative, &bytes)?;
        installed += 1;
    }

    // Apply common overrides first and client-specific overrides second.
    let mut extracted_bytes = 0u64;
    let mut extracted_files = 0usize;
    for prefix in ["overrides/", "client-overrides/"] {
        for entry_index in 0..archive.len() {
            let mut entry = archive.by_index(entry_index).map_err(|e| format!("Could not read modpack archive entry: {e}"))?;
            let archive_name = entry.name().replace('\\', "/");
            let Some(relative_name) = archive_name.strip_prefix(prefix) else { continue; };
            if entry.is_dir() || relative_name.is_empty() { continue; }
            let relative = safe_pack_relative_path(relative_name)?;
            let size = entry.size();
            if size > MAX_MODPACK_FILE_BYTES {
                return Err("A modpack override file exceeds the 256 MB safety limit.".to_string());
            }
            extracted_bytes = extracted_bytes.saturating_add(size);
            if extracted_bytes > MAX_MODPACK_TOTAL_FILES_BYTES {
                return Err("The modpack overrides exceed the 2 GB extraction limit.".to_string());
            }
            let mut bytes = Vec::with_capacity(size as usize);
            entry.read_to_end(&mut bytes).map_err(|e| format!("Could not extract modpack override: {e}"))?;
            if bytes.len() as u64 != size {
                return Err("A modpack override was truncated during extraction.".to_string());
            }
            write_pack_file(&stage_path, &relative, &bytes)?;
            extracted_files += 1;
        }
    }
    let name = index["name"].as_str().filter(|s| !s.trim().is_empty()).unwrap_or("Modrinth modpack").to_string();
    let mut staged_files = Vec::new();
    collect_pack_files(&stage_path, &stage_path, &mut staged_files)?;
    commit_pack_files(game_dir, &stage_path, &staged_files)?;
    Ok((name, installed + extracted_files))
}

#[tauri::command]
async fn modrinth_install_modpack(
    app: AppHandle,
    project_id: String,
    instance_id: String,
    minecraft_version: String,
) -> Result<ModFile, String> {
    validate_instance_id(&instance_id)?;
    if project_id.is_empty() || project_id.len() > 32 || !project_id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("Invalid Modrinth project identifier.".to_string());
    }
    let state = load_state(&app)?;
    let instance = state.instances.iter().find(|item| item.id == instance_id)
        .ok_or_else(|| "Select an instance that exists in this launcher.".to_string())?;
    if instance.minecraft_version != minecraft_version {
        return Err("The selected game version does not match the target instance.".to_string());
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(180))
        .user_agent(APP_USER_AGENT)
        .build().map_err(|e| format!("Could not initialize the Modrinth client: {e}"))?;
    let versions_filter = serde_json::to_string(&vec![minecraft_version.clone()]).map_err(|e| e.to_string())?;
    let response = client.get(format!("https://api.modrinth.com/v2/project/{project_id}/version"))
        .query(&[("game_versions", versions_filter.as_str())])
        .send().await.map_err(|e| format!("Could not retrieve modpack versions: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("Modrinth returned HTTP {} while retrieving modpack versions.", response.status()));
    }
    let versions: Vec<Value> = response.json().await.map_err(|e| format!("Invalid Modrinth modpack response: {e}"))?;
    let version = versions.into_iter().next().ok_or_else(|| "No modpack version supports this Minecraft version.".to_string())?;
    let files = version["files"].as_array().ok_or_else(|| "This modpack version has no file list.".to_string())?;
    let is_mrpack = |file: &&Value| file["filename"].as_str().map(|name| name.to_ascii_lowercase().ends_with(".mrpack")).unwrap_or(false);
    let selected = files.iter().filter(is_mrpack).find(|f| f["primary"].as_bool() == Some(true))
        .or_else(|| files.iter().filter(is_mrpack).next())
        .ok_or_else(|| "This modpack version has no downloadable .mrpack archive.".to_string())?;
    let filename = selected["filename"].as_str().unwrap_or_default();
    if Path::new(filename).file_name().and_then(|n| n.to_str()) != Some(filename) || filename.contains('/') || filename.contains('\\') {
        return Err("The selected modpack file is not a safe .mrpack filename.".to_string());
    }
    let url = selected["url"].as_str().ok_or_else(|| "The modpack archive has no URL.".to_string())?;
    let parsed = reqwest::Url::parse(url).map_err(|_| "Modrinth returned an invalid modpack URL.".to_string())?;
    if !is_secure_https_url(&parsed) || !is_allowed_pack_host(parsed.host_str().unwrap_or_default()) {
        return Err("The modpack URL did not match an approved HTTPS host.".to_string());
    }
    let size = selected["size"].as_u64().unwrap_or(0);
    if size == 0 || size > MAX_MODPACK_BYTES as u64 {
        return Err("The modpack archive has an invalid or excessive size.".to_string());
    }
    let sha1 = selected["hashes"]["sha1"].as_str().unwrap_or_default();
    let sha512 = selected["hashes"]["sha512"].as_str().unwrap_or_default();
    let archive_bytes = download_pack_file(&client, url, size, MAX_MODPACK_BYTES as u64, sha1, sha512).await?;
    let game_dir = instance_root(&app)?.join(&instance_id);
    let (display_name, files_installed) = install_modrinth_pack_archive(&client, archive_bytes, &instance, &game_dir).await?;
    Ok(ModFile {
        file_name: filename.to_string(),
        display_name: format!("{display_name} ({files_installed} files)"),
        enabled: true,
        size_bytes: size,
        dependencies_installed: 0,
        category: "modpack".to_string(),
    })
}

#[tauri::command]
async fn modrinth_install(
    app: AppHandle,
    project_id: String,
    project_type: String,
    instance_id: String,
    minecraft_version: String,
    loader: String,
) -> Result<ModFile, String> {
    validate_instance_id(&instance_id)?;
    if project_id.is_empty() || project_id.len() > 32 || !project_id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("Invalid Modrinth project identifier.".to_string());
    }
    let target_folder = match project_type.as_str() {
        "mod" => "mods",
        "shader" => "shaderpacks",
        "resourcepack" => "resourcepacks",
        "modpack" => return Err("Use the Modrinth modpack importer command for .mrpack archives.".to_string()),
        _ => return Err("Unsupported Modrinth project type.".to_string()),
    };
    let allowed_loaders = ["fabric", "forge", "neoforge", "quilt"];
    if project_type == "mod" && !allowed_loaders.contains(&loader.as_str()) {
        return Err("Choose Fabric, Forge, NeoForge or Quilt to install a mod.".to_string());
    }
    if minecraft_version.is_empty()
        || minecraft_version.len() > 32
        || !minecraft_version.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        || minecraft_version.contains("..")
    { return Err("Invalid Minecraft version identifier.".to_string()); }

    let state = load_state(&app)?;
    let instance = state.instances.iter().find(|instance| instance.id == instance_id)
        .ok_or_else(|| "Select an instance that exists in this launcher.".to_string())?;
    if project_type == "mod" {
        if instance.minecraft_version != minecraft_version { return Err("The selected search version does not match the target instance version.".to_string()); }
        if instance.loader.to_ascii_lowercase() != loader { return Err("The selected loader filter does not match the target instance loader.".to_string()); }
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .user_agent(APP_USER_AGENT)
        .build().map_err(|e| format!("Could not initialize the Modrinth client: {e}"))?;
    let game_versions = serde_json::to_string(&vec![minecraft_version.clone()]).map_err(|e| e.to_string())?;
    let url = format!("https://api.modrinth.com/v2/project/{project_id}/version");
    let mut request = client.get(&url).query(&[("game_versions", game_versions.as_str())]);
    if project_type == "mod" {
        let loaders = serde_json::to_string(&vec![loader.clone()]).map_err(|e| e.to_string())?;
        request = request.query(&[("loaders", loaders.as_str())]);
    }
    let response = request.send().await.map_err(|e| format!("Could not retrieve compatible versions: {e}"))?;
    if !response.status().is_success() { return Err(format!("Modrinth returned HTTP {} while checking versions.", response.status())); }
    let versions: Vec<Value> = response.json().await.map_err(|e| format!("Invalid Modrinth version response: {e}"))?;
    let root_version = versions.into_iter().next().ok_or_else(|| "No compatible file was found for this game version and loader.".to_string())?;
    let target_dir = instance_root(&app)?.join(&instance_id).join(target_folder);
    fs::create_dir_all(&target_dir).map_err(|e| format!("Could not create {target_folder} folder: {e}"))?;

    if project_type != "mod" {
        let files = root_version["files"].as_array().ok_or_else(|| "This Modrinth version has no downloadable files.".to_string())?;
        let selected = files.iter().find(|file| file["primary"].as_bool() == Some(true)).or_else(|| files.first())
            .ok_or_else(|| "This Modrinth version has no downloadable files.".to_string())?;
        let download_url = selected["url"].as_str().ok_or_else(|| "The selected file has no download URL.".to_string())?;
        let parsed_download_url = reqwest::Url::parse(download_url).map_err(|_| "Modrinth returned an invalid content URL.".to_string())?;
        if !is_secure_https_url(&parsed_download_url) || parsed_download_url.host_str() != Some("cdn.modrinth.com") {
            return Err("The download URL did not match the trusted Modrinth HTTPS CDN.".to_string());
        }
        let file_name = selected["filename"].as_str().ok_or_else(|| "The selected file has no filename.".to_string())?;
        let extension = ".zip";
        if Path::new(file_name).file_name().and_then(|n| n.to_str()) != Some(file_name) || file_name.contains('/') || file_name.contains('\\') || !file_name.to_ascii_lowercase().ends_with(extension) {
            return Err("The selected file has an invalid filename or extension.".to_string());
        }
        let expected_size = selected["size"].as_u64().unwrap_or(0);
        if expected_size > MAX_DOWNLOAD_BYTES as u64 { return Err("This file is larger than the 100 MB install limit.".to_string()); }
        let download = client.get(download_url).send().await.map_err(|e| format!("Content download failed: {e}"))?;
        if !download.status().is_success() { return Err(format!("Content download returned HTTP {}.", download.status())); }
        let final_url = download.url();
        let final_host = final_url.host_str().unwrap_or_default();
        if !is_secure_https_url(final_url) || !(final_host == "cdn.modrinth.com" || final_host == "cdn-raw.modrinth.com") {
            return Err("The final content download host was not an approved HTTPS Modrinth CDN host.".to_string());
        }
        let bytes = read_response_limited(download, MAX_DOWNLOAD_BYTES as u64, if expected_size == 0 { None } else { Some(expected_size) }).await?;
        if let Some(hash) = selected["hashes"]["sha1"].as_str() {
            if !format!("{:x}", Sha1::digest(&bytes)).eq_ignore_ascii_case(hash) { return Err("The downloaded content failed SHA-1 verification.".to_string()); }
        }
        let target = target_dir.join(file_name);
        if target.exists() { return Err("This file is already installed in the selected instance.".to_string()); }
        let temporary = target_dir.join(format!("{file_name}.{}.slick-part", std::process::id()));
        fs::write(&temporary, &bytes).map_err(|e| format!("Could not write temporary content file: {e}"))?;
        if let Err(e) = fs::rename(&temporary, &target) { let _ = fs::remove_file(&temporary); return Err(format!("Could not activate content file: {e}")); }
        return Ok(ModFile {
            file_name: file_name.to_string(),
            display_name: file_name.trim_end_matches(extension).replace('_', " ").replace('-', " "),
            enabled: true,
            size_bytes: bytes.len() as u64,
            dependencies_installed: 0,
            category: target_folder.to_string(),
        });
    }

    // Resolve required dependencies recursively. Optional and incompatible dependencies are not installed automatically.
    let mut queue = std::collections::VecDeque::<Value>::new();
    let mut visited = std::collections::HashSet::<String>::new();
    let mut resolved = Vec::<Value>::new();
    queue.push_back(root_version);
    while let Some(version) = queue.pop_front() {
        let version_id = version["id"].as_str().unwrap_or_default().to_string();
        if version_id.is_empty() || !visited.insert(version_id) { continue; }
        if resolved.len() >= 32 { return Err("This mod has more than 32 required dependencies. Install the dependency chain manually.".to_string()); }
        if let Some(dependencies) = version["dependencies"].as_array() {
            for dependency in dependencies {
                if dependency["dependency_type"].as_str() != Some("required") { continue; }
                let dep_project = dependency["project_id"].as_str().unwrap_or_default();
                let dep_version = dependency["version_id"].as_str();
                if dep_project.is_empty() && dep_version.is_none() { continue; }
                if !dep_project.is_empty() && (dep_project.len() > 32 || !dep_project.chars().all(|c| c.is_ascii_alphanumeric())) {
                    return Err("Modrinth returned an invalid required dependency project ID.".to_string());
                }
                let resolved_dependency = fetch_compatible_modrinth_version(
                    &client,
                    if dep_project.is_empty() { project_id.as_str() } else { dep_project },
                    dep_version,
                    &minecraft_version,
                    &loader,
                ).await?;
                queue.push_back(resolved_dependency);
            }
        }
        resolved.push(version);
    }

    let mut main_file: Option<(String, u64)> = None;
    let mut dependencies_installed = 0u32;
    for (index, version) in resolved.iter().enumerate() {
        let (file_name, size) = download_modrinth_version_file(&client, version, &target_dir, index != 0).await?;
        if index == 0 { main_file = Some((file_name, size)); } else { dependencies_installed += 1; }
    }
    let (file_name, size_bytes) = main_file.ok_or_else(|| "Modrinth did not return a main mod file.".to_string())?;
    let display = file_name.trim_end_matches(".jar").replace('_', " ").replace('-', " ");
    let display_name = if dependencies_installed > 0 { format!("{display} (+{dependencies_installed} dependencies)") } else { display };
    Ok(ModFile { file_name, display_name, enabled: true, size_bytes, dependencies_installed, category: "mods".to_string() })
}

#[tauri::command]
fn list_instance_mods(app: AppHandle, instance_id: String) -> Result<Vec<ModFile>, String> {
    validate_instance_id(&instance_id)?;
    let folder = instance_root(&app)?.join(&instance_id).join("mods");
    if !folder.exists() {
        return Ok(Vec::new());
    }
    let entries = fs::read_dir(folder).map_err(|error| format!("Could not read mods folder: {error}"))?;
    let mut mods = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("Could not read mod entry: {error}"))?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let file_name = match path.file_name().and_then(|name| name.to_str()) {
            Some(name) => name.to_string(),
            None => continue,
        };
        let enabled = file_name.to_ascii_lowercase().ends_with(".jar");
        if !enabled && !file_name.to_ascii_lowercase().ends_with(".jar.disabled") {
            continue;
        }
        let metadata = fs::metadata(&path).map_err(|error| format!("Could not read mod metadata: {error}"))?;
        let display_name = file_name
            .trim_end_matches(".disabled")
            .trim_end_matches(".jar")
            .replace('_', " ").replace('-', " ");
        mods.push(ModFile { file_name, display_name, enabled, size_bytes: metadata.len(), dependencies_installed: 0, category: "mods".to_string() });
    }
    mods.sort_by(|left, right| left.display_name.to_lowercase().cmp(&right.display_name.to_lowercase()));
    Ok(mods)
}

#[tauri::command]
fn list_instance_content(app: AppHandle, instance_id: String) -> Result<Vec<ModFile>, String> {
    validate_instance_id(&instance_id)?;
    let root = instance_root(&app)?.join(&instance_id);
    let categories = [
        ("mods", ".jar", "Mod"),
        ("shaderpacks", ".zip", "Shader pack"),
        ("resourcepacks", ".zip", "Resource pack"),
    ];
    let mut content = Vec::new();
    for (folder_name, extension, _label) in categories {
        let folder = root.join(folder_name);
        if !folder.exists() { continue; }
        let entries = fs::read_dir(&folder).map_err(|e| format!("Could not read {folder_name}: {e}"))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("Could not read content entry: {e}"))?;
            let path = entry.path();
            if !path.is_file() { continue; }
            let Some(file_name) = path.file_name().and_then(|n| n.to_str()).map(str::to_string) else { continue; };
            let enabled = file_name.to_ascii_lowercase().ends_with(extension);
            let disabled_suffix = format!("{extension}.disabled");
            if !enabled && !file_name.to_ascii_lowercase().ends_with(disabled_suffix.as_str()) { continue; }
            let metadata = fs::metadata(&path).map_err(|e| format!("Could not read content metadata: {e}"))?;
            let display_name = file_name.trim_end_matches(".disabled").trim_end_matches(extension)
                .replace('_', " ").replace('-', " ");
            content.push(ModFile {
                file_name,
                display_name,
                enabled,
                size_bytes: metadata.len(),
                dependencies_installed: 0,
                category: folder_name.to_string(),
            });
        }
    }
    content.sort_by(|a, b| a.category.cmp(&b.category).then_with(|| a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase())));
    Ok(content)
}

#[tauri::command]
fn toggle_instance_content(
    app: AppHandle,
    instance_id: String,
    category: String,
    file_name: String,
    enabled: bool,
) -> Result<Vec<ModFile>, String> {
    validate_instance_id(&instance_id)?;
    let (folder_name, extension) = match category.as_str() {
        "mods" => ("mods", ".jar"),
        "shaderpacks" => ("shaderpacks", ".zip"),
        "resourcepacks" => ("resourcepacks", ".zip"),
        _ => return Err("Unsupported content category.".to_string()),
    };
    let safe_name = Path::new(&file_name).file_name().and_then(|n| n.to_str())
        .ok_or_else(|| "Invalid content filename.".to_string())?;
    let disabled_suffix = format!("{extension}.disabled");
    if safe_name != file_name || !(safe_name.to_ascii_lowercase().ends_with(extension) || safe_name.to_ascii_lowercase().ends_with(disabled_suffix.as_str())) {
        return Err(format!("Only {extension} content can be toggled in this category."));
    }
    let folder = instance_root(&app)?.join(&instance_id).join(folder_name);
    let source = folder.join(&file_name);
    if !source.is_file() { return Err("The selected content file could not be found.".to_string()); }
    let target_name = if enabled {
        file_name.strip_suffix(".disabled").unwrap_or(&file_name).to_string()
    } else if file_name.to_ascii_lowercase().ends_with(extension) {
        format!("{file_name}.disabled")
    } else {
        file_name.clone()
    };
    let target = folder.join(target_name);
    if source != target {
        if target.exists() { return Err("A file with the target name already exists.".to_string()); }
        fs::rename(source, target).map_err(|e| format!("Could not update content state: {e}"))?;
    }
    list_instance_content(app, instance_id)
}

#[tauri::command]
fn toggle_mod(app: AppHandle, instance_id: String, file_name: String, enabled: bool) -> Result<Vec<ModFile>, String> {
    validate_instance_id(&instance_id)?;
    let safe_name = Path::new(&file_name).file_name().and_then(|name| name.to_str())
        .ok_or_else(|| "Invalid mod filename.".to_string())?;
    if safe_name != file_name || !(safe_name.ends_with(".jar") || safe_name.ends_with(".jar.disabled")) {
        return Err("Only .jar mod files can be toggled.".to_string());
    }
    let folder = instance_root(&app)?.join(&instance_id).join("mods");
    let source = folder.join(&file_name);
    if !source.is_file() {
        return Err("The selected mod file could not be found.".to_string());
    }
    let target_name = if enabled {
        file_name.strip_suffix(".disabled").unwrap_or(&file_name).to_string()
    } else if file_name.ends_with(".jar") {
        format!("{file_name}.disabled")
    } else {
        file_name
    };
    let target = folder.join(target_name);
    if source != target {
        fs::rename(source, target).map_err(|error| format!("Could not update mod state: {error}"))?;
    }
    list_instance_mods(app, instance_id)
}

fn offline_avatar(username: &str) -> SkinLookup {
    SkinLookup {
        username: username.to_string(),
        uuid: String::new(),
        model: "default".to_string(),
        skin_data_url: String::new(),
        profile_mode: "offline".to_string(),
        source: "offline-default".to_string(),
    }
}

async fn resolve_public_profile(client: &reqwest::Client, username: &str) -> Result<Option<Value>, String> {
    let urls = [
        format!("https://api.minecraftservices.com/minecraft/profile/lookup/name/{username}"),
        format!("https://api.mojang.com/users/profiles/minecraft/{username}"),
    ];
    let mut transient_error: Option<String> = None;

    for url in urls {
        let response = match client.get(&url).send().await {
            Ok(response) => response,
            Err(error) => {
                transient_error = Some(format!("Mojang profile lookup failed: {error}"));
                continue;
            }
        };
        if response.status().is_success() {
            let profile = response
                .json::<Value>()
                .await
                .map_err(|error| format!("Invalid public profile response: {error}"))?;
            return Ok(Some(profile));
        }
        if response.status().as_u16() == 429 {
            return Err("Mojang's public profile service is rate-limiting requests. Try again shortly.".to_string());
        }
        if response.status().is_server_error() {
            transient_error = Some(format!("Mojang's profile service is temporarily unavailable (HTTP {}).", response.status()));
        }
    }

    if let Some(error) = transient_error {
        return Err(error);
    }
    Ok(None)
}

async fn fetch_public_skin(client: &reqwest::Client, username: &str) -> Result<SkinLookup, String> {
    let profile = resolve_public_profile(client, username)
        .await?
        .ok_or_else(|| "That username was not found in Mojang's public profile service.".to_string())?;
    let uuid = profile["id"]
        .as_str()
        .ok_or_else(|| "The public profile response did not contain a UUID.".to_string())?
        .to_string();
    let official_name = profile["name"].as_str().unwrap_or(username).to_string();

    let session_response = client
        .get(format!("https://sessionserver.mojang.com/session/minecraft/profile/{uuid}"))
        .send()
        .await
        .map_err(|error| format!("Skin lookup failed: {error}"))?;
    if !session_response.status().is_success() {
        return Err(format!("Mojang's skin service returned HTTP {}.", session_response.status()));
    }

    let session: Value = session_response
        .json()
        .await
        .map_err(|error| format!("Invalid skin response: {error}"))?;
    let encoded = session["properties"]
        .as_array()
        .and_then(|properties| {
            properties
                .iter()
                .find(|property| property["name"].as_str() == Some("textures"))
        })
        .and_then(|property| property["value"].as_str())
        .ok_or_else(|| "No public skin texture was found for this profile.".to_string())?;

    let decoded = BASE64
        .decode(encoded)
        .map_err(|error| format!("Could not decode Mojang texture metadata: {error}"))?;
    let texture_data: Value = serde_json::from_slice(&decoded)
        .map_err(|error| format!("Invalid Mojang texture metadata: {error}"))?;
    let skin = &texture_data["textures"]["SKIN"];
    let skin_url = skin["url"]
        .as_str()
        .ok_or_else(|| "This profile has no public custom skin texture.".to_string())?;
    if !skin_url.starts_with("https://textures.minecraft.net/") {
        return Err("The skin texture did not match Mojang's texture host.".to_string());
    }

    let model = if skin["metadata"]["model"].as_str() == Some("slim") {
        "slim"
    } else {
        "default"
    };
    let image_response = client
        .get(skin_url)
        .send()
        .await
        .map_err(|error| format!("Could not download skin texture: {error}"))?;
    if !image_response.status().is_success() {
        return Err(format!("Skin texture download returned HTTP {}.", image_response.status()));
    }
    let image_bytes = image_response
        .bytes()
        .await
        .map_err(|error| format!("Could not read skin texture: {error}"))?;
    if image_bytes.len() > 2 * 1024 * 1024 {
        return Err("The skin texture is unexpectedly large.".to_string());
    }

    Ok(SkinLookup {
        username: official_name,
        uuid,
        model: model.to_string(),
        skin_data_url: format!("data:image/png;base64,{}", BASE64.encode(image_bytes)),
        profile_mode: "online".to_string(),
        source: "mojang".to_string(),
    })
}

#[tauri::command]
async fn lookup_skin(username: String, profile_mode: String) -> Result<SkinLookup, String> {
    let username = username.trim();
    if username.is_empty()
        || username.len() > 16
        || !username.chars().all(|character| character.is_ascii_alphanumeric() || character == '_')
    {
        return Err("Enter a valid Minecraft username (1 to 16 letters, numbers or underscores).".to_string());
    }
    if profile_mode != "offline" && profile_mode != "online" {
        return Err("Profile mode must be offline or online.".to_string());
    }

    let offline_mode = profile_mode == "offline";
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent(APP_USER_AGENT)
        .build()
        .map_err(|error| format!("Could not initialize profile lookup: {error}"))?;

    match fetch_public_skin(&client, username).await {
        Ok(mut skin) => {
            skin.profile_mode = profile_mode;
            Ok(skin)
        }
        Err(_error) if offline_mode => Ok(offline_avatar(username)),
        Err(error) => Err(error),
    }
}

pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_app_state,
            create_instance,
            set_local_profile,
            save_preferences,
            open_instance_folder,
            modrinth_search,
            modrinth_install,
            modrinth_install_modpack,
            list_instance_mods,
            toggle_mod,
            list_instance_content,
            toggle_instance_content,
            lookup_skin,
            minecraft::get_minecraft_versions,
            minecraft::get_installation_status,
            minecraft::download_minecraft_instance,
            minecraft::get_minecraft_account,
            minecraft::microsoft_sign_out,
            minecraft::begin_microsoft_sign_in,
            minecraft::open_microsoft_verification_page,
            minecraft::poll_microsoft_sign_in,
            minecraft::launch_minecraft_instance
        ])
        .run(tauri::generate_context!())
        .expect("error while running SlickLauncher");
}
