mod fingerprint;
mod launcher;
mod profile;

use profile::{Fingerprint, Profile};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Child;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{Manager, State};

/// Navegadores abertos por este app, indexados pelo id do perfil.
#[derive(Default)]
struct Running(Mutex<HashMap<String, Child>>);

fn data_dir(app: &tauri::AppHandle) -> PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
}

fn now_string() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        .to_string()
}

/// Encerra o navegador e os processos filhos (renderer, GPU...).
fn kill_tree(child: &mut Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[tauri::command]
fn list_profiles(app: tauri::AppHandle) -> Vec<Profile> {
    profile::load_all(&data_dir(&app))
}

#[tauri::command]
fn generate_fingerprint(os: String) -> Fingerprint {
    fingerprint::generate(&os)
}

#[tauri::command]
fn save_profile(app: tauri::AppHandle, mut profile: Profile) -> Result<Profile, String> {
    let base = data_dir(&app);
    let mut all = profile::load_all(&base);

    if profile.id.is_empty() {
        profile.id = uuid::Uuid::new_v4().to_string();
        profile.created_at = now_string();
        all.push(profile.clone());
    } else if let Some(existing) = all.iter_mut().find(|p| p.id == profile.id) {
        *existing = profile.clone();
    } else {
        all.push(profile.clone());
    }

    profile::save_all(&base, &all).map_err(|e| e.to_string())?;
    Ok(profile)
}

#[tauri::command]
fn delete_profile(
    app: tauri::AppHandle,
    running: State<Running>,
    id: String,
) -> Result<(), String> {
    if let Ok(mut map) = running.0.lock() {
        if let Some(mut child) = map.remove(&id) {
            kill_tree(&mut child);
        }
    }
    let base = data_dir(&app);
    let mut all = profile::load_all(&base);
    all.retain(|p| p.id != id);
    profile::save_all(&base, &all).map_err(|e| e.to_string())
}

#[tauri::command]
fn launch_profile(
    app: tauri::AppHandle,
    running: State<Running>,
    id: String,
    url: Option<String>,
) -> Result<u32, String> {
    let mut map = running.0.lock().map_err(|e| e.to_string())?;

    let base = data_dir(&app);
    let p = profile::load_all(&base)
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| "perfil nao encontrado".to_string())?;

    // ja esta aberto: nao abre outra instancia; se veio uma URL, ela abre
    // numa nova aba da instancia existente (o novo processo repassa e sai)
    let alive = match map.get_mut(&id) {
        Some(child) => match child.try_wait() {
            Ok(None) => Some(child.id()),
            _ => None,
        },
        None => None,
    };
    if let Some(pid) = alive {
        if url.as_deref().is_some_and(|u| !u.is_empty()) {
            let _ = launcher::launch(&base, &p, None, url);
        }
        return Ok(pid);
    }
    map.remove(&id);

    let child = launcher::launch(&base, &p, None, url)?;
    let pid = child.id();
    map.insert(id, child);
    Ok(pid)
}

#[tauri::command]
fn stop_profile(running: State<Running>, id: String) -> Result<(), String> {
    let mut map = running.0.lock().map_err(|e| e.to_string())?;
    if let Some(mut child) = map.remove(&id) {
        kill_tree(&mut child);
    }
    Ok(())
}

/// Ids dos perfis com navegador ainda aberto (limpa os que ja foram fechados).
#[tauri::command]
fn running_profiles(running: State<Running>) -> Vec<String> {
    let mut map = match running.0.lock() {
        Ok(m) => m,
        Err(_) => return Vec::new(),
    };
    map.retain(|_, child| matches!(child.try_wait(), Ok(None)));
    map.keys().cloned().collect()
}

#[tauri::command]
fn open_profile_folder(app: tauri::AppHandle, id: String) -> Result<(), String> {
    let dir = data_dir(&app).join("profiles").join(&id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::process::Command::new("explorer")
        .arg(&dir)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(Running::default())
        .invoke_handler(tauri::generate_handler![
            list_profiles,
            generate_fingerprint,
            save_profile,
            delete_profile,
            launch_profile,
            stop_profile,
            running_profiles,
            open_profile_folder
        ])
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o app Tauri");
}
