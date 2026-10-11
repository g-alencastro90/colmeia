mod cdp;
mod fingerprint;
mod launcher;
mod profile;
mod proxy;
mod ua;
mod winproc;

#[cfg(all(test, windows))]
mod e2e_tests;

use profile::{Fingerprint, Profile};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{Manager, State};

/// Um navegador de perfil em execucao e o que o app mantem ligado a ele.
struct Session {
    /// Processo, se foi aberto por este app (senao foi readotado: ja estava aberto).
    child: Option<Child>,
    /// Conexao CDP que aplica o fingerprint e fecha o navegador sem perder a sessao.
    ctl: Option<cdp::Controller>,
    /// Proxy local encadeado (so quando o proxy do perfil tem usuario/senha).
    _proxy: Option<proxy::ProxyChain>,
    last_adopt: Option<Instant>,
}

impl Session {
    fn pid(&mut self, user_data: &Path) -> Option<u32> {
        if let Some(c) = self.child.as_mut() {
            if let Ok(None) = c.try_wait() {
                return Some(c.id());
            }
        }
        winproc::instance_pid(user_data)
    }
}

/// Navegadores abertos, indexados pelo id do perfil.
#[derive(Default)]
struct Running(Mutex<HashMap<String, Session>>);

#[derive(Serialize)]
struct RunningInfo {
    id: String,
    /// O fingerprint esta sendo aplicado a este navegador.
    protected: bool,
}

struct Live {
    id: String,
    pid: u32,
    ctl: Option<cdp::Controller>,
}

fn data_dir(app: &tauri::AppHandle) -> PathBuf {
    // Gancho de QA/testes: dados em outra pasta (nao mexe nos perfis reais).
    if let Ok(dir) = std::env::var("COLMEIA_DATA_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
}

/// Registro simples em `<dados>/colmeia.log` (ajuda a investigar fechamentos e falhas de CDP).
pub(crate) fn log_line(base: &Path, msg: &str) {
    use std::io::Write;
    let path = base.join("colmeia.log");
    if std::fs::metadata(&path).map(|m| m.len() > 256 * 1024).unwrap_or(false) {
        let _ = std::fs::rename(&path, base.join("colmeia.old.log"));
    }
    let _ = std::fs::create_dir_all(base);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{} {}", now_string(), msg);
    }
}

fn now_string() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        .to_string()
}

/// Encerra a forca o navegador e os processos filhos (renderer, GPU...).
pub(crate) fn kill_pid_tree(pid: u32) {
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

/// Fecha o navegador como o menu "Sair" (salva todas as janelas e abas, grava
/// cookies em disco); so se ele nao sair a tempo e que cai para a forca.
pub(crate) fn close_gracefully(pid: u32) {
    if winproc::request_exit(pid) && winproc::wait_exit(pid, 8000) {
        return;
    }
    kill_pid_tree(pid);
    winproc::wait_exit(pid, 3000);
}

/// Fecha o navegador de um perfil preservando a sessao inteira. O caminho
/// preferido e `Browser.close` por CDP (guarda ate os cookies de sessao); sem
/// controle conectado, usa o comando "Sair" do proprio Chrome.
pub(crate) fn stop_browser(pid: u32, ctl: Option<&cdp::Controller>) {
    if let Some(c) = ctl {
        if c.attached() && c.close_browser() && winproc::wait_exit(pid, 8000) {
            return;
        }
    }
    close_gracefully(pid);
}

/// Controle em um navegador que ja estava aberto (porta de depuracao ainda de pe).
fn attach_existing(user_data: &Path, p: &Profile) -> Option<cdp::Controller> {
    user_data.join("DevToolsActivePort").exists().then(|| {
        cdp::Controller::start(cdp::Options {
            user_data: user_data.to_path_buf(),
            fp: p.fingerprint.clone(),
            on_ready: None,
            exit_when_empty: false,
        })
    })
}

/// Pede uma janela ao navegador do perfil (restaurando a sessao anterior).
fn request_window(base: &Path, p: &Profile, url: Option<String>) {
    let ud = launcher::user_data_dir(base, &p.id);
    // se o navegador ja nao existe, abre um completo (sem fingerprint, o aviso aparece)
    let mode = if winproc::instance_pid(&ud).is_some() {
        launcher::Mode::Window { restore: true }
    } else {
        launcher::Mode::Normal
    };
    let opts = launcher::LaunchOpts { mode, start_url: url, ..Default::default() };
    if let Ok(mut c) = launcher::launch(base, p, opts) {
        // o processo que so entrega o pedido sai sozinho; recolhe o status
        std::thread::spawn(move || {
            let _ = c.wait();
        });
    }
}

/// Abre o navegador de um perfil do jeito do app: processo SEM janela, controle CDP
/// anexado primeiro e so entao a janela (com a sessao anterior). Nenhuma aba, nem as
/// restauradas, executa antes de o fingerprint estar aplicado.
/// Devolve o processo, o controle e o proxy local (que precisa ficar vivo enquanto
/// o navegador roda).
pub(crate) fn open_browser(
    base: &Path,
    p: &Profile,
    url: Option<String>,
) -> Result<(Child, cdp::Controller, Option<proxy::ProxyChain>), String> {
    let chain = start_chain(p)?;
    let child = launcher::launch(
        base,
        p,
        launcher::LaunchOpts {
            mode: launcher::Mode::Deferred,
            local_proxy: chain.as_ref().map(|c| c.port),
            ..Default::default()
        },
    )?;
    let (b2, p2) = (base.to_path_buf(), p.clone());
    let ctl = cdp::Controller::start(cdp::Options {
        user_data: launcher::user_data_dir(base, &p.id),
        fp: p.fingerprint.clone(),
        on_ready: Some(Box::new(move || request_window(&b2, &p2, url))),
        exit_when_empty: true,
    });
    Ok((child, ctl, chain))
}

/// Atualiza as sessoes: descarta as de navegadores que fecharam, readota os que ja
/// estavam abertos (app fechado e reaberto) e reconecta o controle que caiu.
fn refresh_sessions(base: &Path, map: &mut HashMap<String, Session>) -> Vec<Live> {
    let profiles = profile::load_all(base);
    map.retain(|id, s| s.pid(&launcher::user_data_dir(base, id)).is_some());

    for p in &profiles {
        let ud = launcher::user_data_dir(base, &p.id);
        match map.get_mut(&p.id) {
            None => {
                if winproc::instance_pid(&ud).is_some() {
                    map.insert(
                        p.id.clone(),
                        Session {
                            child: None,
                            ctl: attach_existing(&ud, p),
                            _proxy: None,
                            last_adopt: Some(Instant::now()),
                        },
                    );
                }
            }
            Some(s) => {
                let dead = s.ctl.as_ref().map_or(true, |c| c.finished());
                let due = s.last_adopt.map_or(true, |t| t.elapsed() > Duration::from_secs(20));
                if dead && due {
                    s.last_adopt = Some(Instant::now());
                    if let Some(c) = attach_existing(&ud, p) {
                        s.ctl = Some(c);
                    }
                }
            }
        }
    }

    let mut live = Vec::new();
    for (id, s) in map.iter_mut() {
        if let Some(pid) = s.pid(&launcher::user_data_dir(base, id)) {
            live.push(Live { id: id.clone(), pid, ctl: s.ctl.clone() });
        }
    }
    live
}

#[tauri::command]
fn list_profiles(app: tauri::AppHandle) -> Vec<Profile> {
    profile::load_all(&data_dir(&app))
}

#[tauri::command]
fn generate_fingerprint(os: String) -> Fingerprint {
    let browser = launcher::find_browser().and_then(|p| ua::installed_version(&p));
    fingerprint::generate_for(&os, browser)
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
    let ud = launcher::user_data_dir(&base, &id);
    if let Ok(mut map) = running.0.lock() {
        if let Some(mut s) = map.remove(&id) {
            if let Some(pid) = s.pid(&ud) {
                kill_pid_tree(pid);
            }
            if let Some(c) = s.child.as_mut() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }
    // navegador que ja estava aberto antes deste app (nao esta no mapa)
    if let Some(pid) = winproc::instance_pid(&ud) {
        kill_pid_tree(pid);
    }
    let mut all = profile::load_all(&base);
    all.retain(|p| p.id != id);
    profile::save_all(&base, &all).map_err(|e| e.to_string())
}

/// Proxy local encadeado, necessario quando o proxy do perfil tem usuario/senha.
fn start_chain(p: &Profile) -> Result<Option<proxy::ProxyChain>, String> {
    let px = &p.proxy;
    if px.kind == "none" || px.host.is_empty() || px.username.is_empty() {
        return Ok(None);
    }
    proxy::ProxyChain::start(proxy::Upstream {
        socks5: px.kind == "socks5",
        host: px.host.clone(),
        port: px.port,
        username: px.username.clone(),
        password: px.password.clone(),
    })
    .map(Some)
    .map_err(|e| format!("nao foi possivel iniciar o proxy local: {e}"))
}

#[tauri::command]
fn launch_profile(
    app: tauri::AppHandle,
    running: State<Running>,
    id: String,
    url: Option<String>,
) -> Result<u32, String> {
    let base = data_dir(&app);
    let p = profile::load_all(&base)
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| "perfil nao encontrado".to_string())?;
    let ud = launcher::user_data_dir(&base, &id);
    let want_url = url.as_deref().is_some_and(|u| !u.is_empty());
    let mut map = running.0.lock().map_err(|e| e.to_string())?;

    // ja esta aberto (por este app ou por uma execucao anterior): nao abre outra
    // instancia; se veio uma URL, ela abre numa nova aba da instancia existente
    // (o novo processo repassa e sai)
    let open = match map.get_mut(&id) {
        Some(s) => s.pid(&ud),
        None => winproc::instance_pid(&ud),
    };
    if let Some(pid) = open {
        if !map.contains_key(&id) {
            map.insert(
                id.clone(),
                Session { child: None, ctl: attach_existing(&ud, &p), _proxy: None, last_adopt: Some(Instant::now()) },
            );
        }
        if want_url {
            let _ = launcher::launch(
                &base,
                &p,
                launcher::LaunchOpts {
                    mode: launcher::Mode::Window { restore: false },
                    start_url: url,
                    ..Default::default()
                },
            );
        }
        return Ok(pid);
    }
    map.remove(&id);

    let (child, ctl, chain) = open_browser(&base, &p, url)?;
    let pid = child.id();
    map.insert(id, Session { child: Some(child), ctl: Some(ctl), _proxy: chain, last_adopt: None });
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
    let ud = launcher::user_data_dir(&base, &id);
    let (pid, ctl) = {
        let mut map = running.0.lock().map_err(|e| e.to_string())?;
        match map.get_mut(&id) {
            Some(s) => (s.pid(&ud), s.ctl.clone()),
            None => (winproc::instance_pid(&ud), None),
        }
    };
    if let Some(pid) = pid {
        // a espera pode levar alguns segundos: fora da thread da interface
        tauri::async_runtime::spawn_blocking(move || stop_browser(pid, ctl.as_ref()))
            .await
            .map_err(|e| e.to_string())?;
    }
    if let Ok(mut map) = running.0.lock() {
        if let Some(mut s) = map.remove(&id) {
            if let Some(c) = s.child.as_mut() {
                let _ = c.kill(); // no-op se ja saiu
                let _ = c.wait();
            }
        }
    }
    Ok(())
}

/// Perfis com navegador aberto e se o fingerprint esta sendo aplicado a cada um.
#[tauri::command]
fn running_profiles(app: tauri::AppHandle, running: State<Running>) -> Vec<RunningInfo> {
    let base = data_dir(&app);
    let Ok(mut map) = running.0.lock() else { return Vec::new() };
    refresh_sessions(&base, &mut map)
        .into_iter()
        .map(|l| RunningInfo {
            id: l.id,
            protected: l.ctl.as_ref().is_some_and(|c| c.attached()),
        })
        .collect()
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

// ------------------------------------------------ sessao anterior (ao fechar o app)

fn last_session_path(base: &Path) -> PathBuf {
    base.join("last_session.json")
}

fn save_last_session(base: &Path, ids: &[String]) {
    let path = last_session_path(base);
    if ids.is_empty() {
        let _ = std::fs::remove_file(path);
        return;
    }
    let _ = std::fs::create_dir_all(base);
    let _ = std::fs::write(path, serde_json::to_string(ids).unwrap_or_else(|_| "[]".into()));
}

/// Perfis que estavam abertos quando o app foi fechado (e ainda existem).
#[tauri::command]
fn last_session(app: tauri::AppHandle) -> Vec<String> {
    let base = data_dir(&app);
    let ids: Vec<String> = std::fs::read_to_string(last_session_path(&base))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let existing: Vec<String> = profile::load_all(&base).into_iter().map(|p| p.id).collect();
    ids.into_iter().filter(|id| existing.contains(id)).collect()
}

#[tauri::command]
fn clear_last_session(app: tauri::AppHandle) {
    let _ = std::fs::remove_file(last_session_path(&data_dir(&app)));
}

/// Fecha todos os navegadores em paralelo, guardando a sessao de cada um, e
/// anota quais estavam abertos para oferecer reabri-los na proxima vez.
fn shutdown_all(app: &tauri::AppHandle) {
    let base = data_dir(app);
    log_line(&base, "fechando o app: coletando navegadores abertos");
    let running = app.state::<Running>();
    let live = match running.0.lock() {
        Ok(mut map) => refresh_sessions(&base, &mut map),
        Err(_) => Vec::new(),
    };
    let ids: Vec<String> = live.iter().map(|l| l.id.clone()).collect();
    log_line(&base, &format!("{} navegador(es) aberto(s)", ids.len()));
    save_last_session(&base, &ids);
    let handles: Vec<_> = live
        .into_iter()
        .map(|l| std::thread::spawn(move || stop_browser(l.pid, l.ctl.as_ref())))
        .collect();
    for h in handles {
        let _ = h.join();
    }
    log_line(&base, "navegadores fechados");
    let cleared = running.0.lock().map(|mut map| map.clear());
    drop(cleared);
    log_line(&base, "saindo");
}

static SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(Running::default())
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                log_line(&data_dir(window.app_handle()), "pedido para fechar a janela");
                // O fingerprint so vale com o app conectado: ao fechar o Colmeia, os
                // navegadores fecham guardando abas e cookies, e voltam ao reabrir.
                api.prevent_close();
                if SHUTTING_DOWN.swap(true, Ordering::SeqCst) {
                    return;
                }
                let _ = window.hide();
                let app = window.app_handle().clone();
                let spawned = std::thread::Builder::new().name("shutdown".into()).spawn({
                    let app = app.clone();
                    move || {
                        shutdown_all(&app);
                        app.exit(0);
                    }
                });
                if spawned.is_err() {
                    log_line(&data_dir(&app), "nao foi possivel iniciar a thread de fechamento");
                    app.exit(0);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            list_profiles,
            generate_fingerprint,
            save_profile,
            delete_profile,
            launch_profile,
            stop_profile,
            running_profiles,
            open_profile_folder,
            last_session,
            clear_last_session
        ])
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o app Tauri");
}
