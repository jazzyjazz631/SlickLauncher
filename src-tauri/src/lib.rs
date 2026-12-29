use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use reqwest::header::USER_AGENT;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha1::{Digest, Sha1};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager};

mod minecraft;

const APP_USER_AGENT: &str = "SlickLauncher/0.4.0 (desktop launcher)";
const MAX_DOWNLOAD_BYTES: usize = 100 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    pub id: String,
    pub name: String,
    pub minecraft_version: String,
    pub loader: String,
    pub created_at: u64,
    pub path: String,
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
        return Err("Minecraft profile names must be 1–16 letters, numbers or underscores.".to_string());
    }
    if profile_mode != "offline" && profile_mode != "online" {
        return Err("Profile mode must be offline or online.".to_string());
    }
    let skin_lookup = skin_lookup.trim();
    if !skin_lookup.is_empty()
        && (skin_lookup.len() > 16
            || !skin_lookup.chars().all(|character| character.is_ascii_alphanumeric() || character == '_'))
    {
        return Err("Skin lookup names must be 1–16 letters, numbers or underscores.".to_string());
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
        "modpack" => return Err("Modpack import is not supported yet. Install individual mods and packs instead.".to_string()),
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
    {
        return Err("Invalid Minecraft version identifier.".to_string());
    }

    let state = load_state(&app)?;
    if !state.instances.iter().any(|instance| instance.id == instance_id) {
        return Err("Select an instance that exists in this launcher.".to_string());
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent(APP_USER_AGENT)
        .build()
        .map_err(|error| format!("Could not initialize the download client: {error}"))?;
    let game_versions = serde_json::to_string(&vec![minecraft_version.clone()]).map_err(|error| error.to_string())?;
    let loaders = serde_json::to_string(&vec![loader.clone()]).map_err(|error| error.to_string())?;
    let request = client.get(format!("https://api.modrinth.com/v2/project/{project_id}/version"));
    let versions_response = if project_type == "mod" {
        request.query(&[("game_versions", game_versions.as_str()), ("loaders", loaders.as_str())]).send().await
    } else {
        request.query(&[("game_versions", game_versions.as_str())]).send().await
    }
    .map_err(|error| format!("Could not retrieve compatible versions: {error}"))?;
    if !versions_response.status().is_success() {
        return Err(format!("Modrinth returned HTTP {} while checking versions.", versions_response.status()));
    }
    let versions: Vec<Value> = versions_response.json().await.map_err(|error| format!("Invalid version response: {error}"))?;
    let version = versions.first().ok_or_else(|| "No compatible file was found for this game version and loader.".to_string())?;
    let files = version["files"].as_array().ok_or_else(|| "This Modrinth version has no downloadable files.".to_string())?;
    let selected = files.iter().find(|file| file["primary"].as_bool() == Some(true)).or_else(|| files.first())
        .ok_or_else(|| "This Modrinth version has no downloadable files.".to_string())?;
    let download_url = selected["url"].as_str().ok_or_else(|| "The selected file has no download URL.".to_string())?;
    if !download_url.starts_with("https://cdn.modrinth.com/") {
        return Err("The download URL did not match the trusted Modrinth CDN.".to_string());
    }
    let file_name = selected["filename"].as_str().ok_or_else(|| "The selected file has no filename.".to_string())?;
    let path_name = Path::new(file_name).file_name().and_then(|name| name.to_str()).ok_or_else(|| "Invalid download filename.".to_string())?;
    let expected_extension = if project_type == "mod" { ".jar" } else { ".zip" };
    if path_name != file_name || file_name.contains('/') || file_name.contains('\\') || !file_name.to_ascii_lowercase().ends_with(expected_extension) {
        return Err(format!("The selected file is not a safe {expected_extension} filename for this content type."));
    }
    let expected_size = selected["size"].as_u64().unwrap_or(0);
    if expected_size > MAX_DOWNLOAD_BYTES as u64 {
        return Err("This file is larger than the 100 MB install limit.".to_string());
    }

    let download_response = client.get(download_url).send().await
        .map_err(|error| format!("Content download failed: {error}"))?;
    if !download_response.status().is_success() {
        return Err(format!("Content download returned HTTP {}.", download_response.status()));
    }
    let bytes = download_response.bytes().await.map_err(|error| format!("Could not read downloaded file: {error}"))?;
    if bytes.len() > MAX_DOWNLOAD_BYTES {
        return Err("This file is larger than the 100 MB install limit.".to_string());
    }
    if expected_size != 0 && bytes.len() as u64 != expected_size {
        return Err("The downloaded content size did not match Modrinth's metadata.".to_string());
    }
    if let Some(expected_hash) = selected["hashes"]["sha1"].as_str() {
        let actual_hash = format!("{:x}", Sha1::digest(&bytes));
        if !actual_hash.eq_ignore_ascii_case(expected_hash) {
            return Err("The downloaded content failed SHA-1 verification.".to_string());
        }
    }

    let target_dir = instance_root(&app)?.join(&instance_id).join(target_folder);
    fs::create_dir_all(&target_dir).map_err(|error| format!("Could not create {target_folder} folder: {error}"))?;
    let target = target_dir.join(file_name);
    if target.exists() {
        return Err("This file is already installed in the selected instance.".to_string());
    }
    let temporary = target_dir.join(format!("{file_name}.{}.{}.slick-part", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()));
    fs::write(&temporary, &bytes).map_err(|error| format!("Could not write temporary content file: {error}"))?;
    if let Err(error) = fs::rename(&temporary, &target) {
        let _ = fs::remove_file(&temporary);
        return Err(format!("Could not activate downloaded content file: {error}"));
    }

    let display_name = file_name
        .trim_end_matches(expected_extension)
        .replace('_', " ")
        .replace('-', " ");
    Ok(ModFile {
        file_name: file_name.to_string(),
        display_name,
        enabled: true,
        size_bytes: bytes.len() as u64,
    })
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
        mods.push(ModFile { file_name, display_name, enabled, size_bytes: metadata.len() });
    }
    mods.sort_by(|left, right| left.display_name.to_lowercase().cmp(&right.display_name.to_lowercase()));
    Ok(mods)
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
        return Err("Enter a valid Minecraft username (1–16 letters, numbers or underscores).".to_string());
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
            list_instance_mods,
            toggle_mod,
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
