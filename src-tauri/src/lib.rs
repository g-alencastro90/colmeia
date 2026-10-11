mod fingerprint;
mod launcher;
mod profile;
mod winproc;

#[cfg(all(test, windows))]
mod e2e_tests;

use profile::{Fingerprint, Profile};
use std::collections::{HashMap, HashSet};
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

/// Encerra a forca o navegador e os processos filhos (renderer, GPU...).
fn kill_pid_tree(pid: u32) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .status();
    }
    #[cfg(not(windows))]
    let _ = pid;
}

fn kill_tree(child: &mut Child) {
    kill_pid_tree(child.id());
    let _ = child.kill();
    let _ = child.wait();
}

/// Fecha o navegador como o menu "Sair" (salva todas as janelas e abas, grava
/// cookies em disco); so se ele nao sair a tempo e que cai para a forca.
fn close_gracefully(pid: u32) {
    if winproc::request_exit(pid) && winproc::wait_exit(pid, 8000) {
        return;
    }
    kill_pid_tree(pid);
    winproc::wait_exit(pid, 3000);
}

/// Pid do navegador do perfil: o que este app abriu ou um que ja estava aberto.
fn browser_pid(map: &mut HashMap<String, Child>, base: &std::path::Path, id: &str) -> Option<u32> {
    let spawned = match map.get_mut(id) {
        Some(child) => match child.try_wait() {
            Ok(None) => Some(child.id()),
            _ => None,
        },
        None => None,
    };
    spawned.or_else(|| winproc::instance_pid(&launcher::user_data_dir(base, id)))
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
    let base = data_dir(&app);
    if let Ok(mut map) = running.0.lock() {
        if let Some(mut child) = map.remove(&id) {
            kill_tree(&mut child);
        }
    }
    // navegador que ja estava aberto antes deste app (nao esta no mapa)
    if let Some(pid) = winproc::instance_pid(&launcher::user_data_dir(&base, &id)) {
        kill_pid_tree(pid);
    }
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

    // ja esta aberto (aberto por este app ou por uma execucao anterior): nao
    // abre outra instancia; se veio uma URL, ela abre numa nova aba da instancia
    // existente (o novo processo repassa e sai)
    if let Some(pid) = browser_pid(&mut map, &base, &id) {
        if url.as_deref().is_some_and(|u| !u.is_empty()) {
            let _ = launcher::launch(&base, &p, None, url, true);
        }
        return Ok(pid);
    }
    map.remove(&id);

    let child = launcher::launch(&base, &p, None, url, false)?;
    let pid = child.id();
    map.insert(id, child);
    Ok(pid)
}

/// Fecha o navegador do perfil preservando a sessao (abas, janelas, cookies).
#[tauri::command]
async fn stop_profile(
    app: tauri::AppHandle,
    running: State<'_, Running>,
    id: String,
) -> Result<(), String> {
    let base = data_dir(&app);
    let pid = {
        let mut map = running.0.lock().map_err(|e| e.to_string())?;
        browser_pid(&mut map, &base, &id)
    };
    if let Some(pid) = pid {
        // a espera pode levar alguns segundos: fora da thread da interface
        tauri::async_runtime::spawn_blocking(move || close_gracefully(pid))
            .await
            .map_err(|e| e.to_string())?;
    }
    if let Ok(mut map) = running.0.lock() {
        if let Some(mut child) = map.remove(&id) {
            let _ = child.kill(); // no-op se ja saiu
            let _ = child.wait();
        }
    }
    Ok(())
}

/// Ids dos perfis com navegador aberto: os abertos por este app e os que ja
/// estavam abertos antes de o app iniciar (ex.: o app foi fechado e reaberto).
#[tauri::command]
fn running_profiles(app: tauri::AppHandle, running: State<Running>) -> Vec<String> {
    let mut ids: HashSet<String> = match running.0.lock() {
        Ok(mut map) => {
            map.retain(|_, child| matches!(child.try_wait(), Ok(None)));
            map.keys().cloned().collect()
        }
        Err(_) => HashSet::new(),
    };
    let base = data_dir(&app);
    for p in profile::load_all(&base) {
        if !ids.contains(&p.id)
            && winproc::instance_pid(&launcher::user_data_dir(&base, &p.id)).is_some()
        {
            ids.insert(p.id);
        }
    }
    ids.into_iter().collect()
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
