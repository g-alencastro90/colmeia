//! Testes de ponta a ponta com o Chrome/Edge instalado (abrem janelas fora da
//! tela). Nao rodam por padrao:  cargo test -- --ignored --nocapture --test-threads=1
//!
//! Para saber quais abas existem, o navegador de teste recebe uma porta de
//! depuracao propria (`--remote-debugging-port=0`, so em 127.0.0.1) e a lista
//! de abas e lida por HTTP em `/json/list`. O app em si NAO abre essa porta.

use crate::{close_gracefully, fingerprint, launcher, profile::Profile, winproc};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

const MARKER: &str = "colmeia-e2e-marker";

fn serve() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut s in l.incoming().flatten() {
            let mut buf = [0u8; 2048];
            let _ = s.read(&mut buf);
            let body = "<title>colmeia-e2e</title><h1>ok</h1>";
            let _ = write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
        }
    });
    port
}

fn wait_for<T>(timeout: Duration, mut f: impl FnMut() -> Option<T>) -> Option<T> {
    let t0 = Instant::now();
    while t0.elapsed() < timeout {
        if let Some(v) = f() {
            return Some(v);
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    None
}

/// URLs das abas abertas, lidas da porta de depuracao do navegador de teste.
fn open_tabs(user_data: &Path) -> Option<Vec<String>> {
    let port: u16 = std::fs::read_to_string(user_data.join("DevToolsActivePort"))
        .ok()?
        .lines()
        .next()?
        .trim()
        .parse()
        .ok()?;
    let mut s = TcpStream::connect_timeout(
        &format!("127.0.0.1:{port}").parse().unwrap(),
        Duration::from_secs(2),
    )
    .ok()?;
    s.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    write!(
        s,
        "GET /json/list HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    )
    .ok()?;
    // o servidor de depuracao mantem a conexao aberta: le ate completar o Content-Length
    let mut raw: Vec<u8> = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = s.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&buf[..n]);
        let text = String::from_utf8_lossy(&raw);
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let want: usize = head
                .lines()
                .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0)))
                .unwrap_or(0);
            if body.len() >= want {
                break;
            }
        }
    }
    let text = String::from_utf8_lossy(&raw).to_string();
    let body = text.split_once("\r\n\r\n")?.1;
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    Some(
        v.as_array()?
            .iter()
            .filter(|t| t["type"] == "page")
            .filter_map(|t| t["url"].as_str().map(str::to_string))
            .collect(),
    )
}

/// Se o teste falhar no meio, nao deixa o navegador de teste aberto.
struct Guard(PathBuf);
impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(pid) = winproc::instance_pid(&self.0) {
            crate::kill_pid_tree(pid);
        }
    }
}

fn temp_base() -> PathBuf {
    let n = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("colmeia-e2e-{n}"))
}

fn test_args() -> Vec<String> {
    vec![
        "--window-position=-32000,-32000".to_string(),
        "--remote-debugging-port=0".to_string(),
    ]
}

/// Espera a pagina com o marcador aparecer entre as abas do navegador de teste.
fn wait_tab_with_marker(ud: &Path) -> Option<Vec<String>> {
    wait_for(Duration::from_secs(20), || {
        open_tabs(ud).filter(|tabs| tabs.iter().any(|u| u.contains(MARKER)))
    })
}

#[test]
#[ignore]
fn stop_fecha_com_sessao_preservada_e_reabre_com_as_abas() {
    let base = temp_base();
    let port = serve();
    let url = format!("http://127.0.0.1:{port}/{MARKER}");
    let p = Profile {
        id: "e2e".into(),
        name: "e2e".into(),
        fingerprint: fingerprint::generate("windows"),
        ..Default::default()
    };
    let ud = launcher::user_data_dir(&base, &p.id);
    let _guard = Guard(ud.clone());

    // 1) abre com uma URL; o navegador tem de ser achado pelo caminho do perfil
    let child = launcher::launch_with_args(&base, &p, None, Some(url), false, &test_args()).unwrap();
    let pid = wait_for(Duration::from_secs(20), || winproc::instance_pid(&ud))
        .expect("navegador nao foi encontrado pelo --user-data-dir");
    assert_eq!(pid, child.id(), "instance_pid devolveu outro processo");
    drop(child); // simula o app ter sido fechado: o navegador segue de pe
    assert_eq!(winproc::instance_pid(&ud), Some(pid), "perfil aberto nao foi readotado");
    let tabs = wait_tab_with_marker(&ud).expect("a aba com a URL nao abriu");
    println!("abas na 1a abertura: {tabs:?}");
    std::thread::sleep(Duration::from_secs(5)); // tempo para gravar a sessao

    // 2) Parar: fechamento educado (nao a forca)
    let t0 = Instant::now();
    close_gracefully(pid);
    let took = t0.elapsed();
    assert!(winproc::wait_exit(pid, 0), "navegador continuou aberto");
    assert!(took < Duration::from_secs(7), "caiu no kill forcado ({took:?})");
    assert!(
        wait_for(Duration::from_secs(5), || winproc::instance_pid(&ud).is_none().then_some(())).is_some()
    );
    println!("fechou em {took:?}");

    // 3) reabre SEM url: a aba de antes tem de voltar
    let _ = std::fs::remove_file(ud.join("DevToolsActivePort"));
    let child2 = launcher::launch_with_args(&base, &p, None, None, false, &test_args()).unwrap();
    let pid2 = wait_for(Duration::from_secs(20), || winproc::instance_pid(&ud)).expect("2a abertura");
    assert_eq!(pid2, child2.id());
    let restored = wait_tab_with_marker(&ud);
    println!("abas na 2a abertura: {restored:?}");
    close_gracefully(pid2);
    let _ = std::fs::remove_dir_all(&base);
    assert!(restored.is_some(), "a aba aberta antes nao foi restaurada");
}

#[test]
#[ignore]
fn kill_forcado_tambem_restaura_as_abas() {
    let base = temp_base();
    let port = serve();
    let url = format!("http://127.0.0.1:{port}/{MARKER}");
    let p = Profile {
        id: "e2e-kill".into(),
        fingerprint: fingerprint::generate("macos"),
        ..Default::default()
    };
    let ud = launcher::user_data_dir(&base, &p.id);
    let _guard = Guard(ud.clone());

    let mut child = launcher::launch_with_args(&base, &p, None, Some(url), false, &test_args()).unwrap();
    wait_for(Duration::from_secs(20), || winproc::instance_pid(&ud)).expect("abertura");
    wait_tab_with_marker(&ud).expect("a aba com a URL nao abriu");
    // O Chrome so grava a sessao em disco depois de alguns segundos (medido: com 8 s
    // ela ainda se perde num kill; com 20 s nao). Por isso o kill espera.
    std::thread::sleep(Duration::from_secs(25));
    crate::kill_pid_tree(child.id()); // como "Parar" fazia antes, ou o PC desligando a forca
    let _ = child.wait();
    std::thread::sleep(Duration::from_millis(1500)); // processos filhos soltarem a pasta

    let _ = std::fs::remove_file(ud.join("DevToolsActivePort"));
    let child2 = launcher::launch_with_args(&base, &p, None, None, false, &test_args()).unwrap();
    wait_for(Duration::from_secs(20), || winproc::instance_pid(&ud)).expect("reabertura");
    let restored = wait_tab_with_marker(&ud);
    println!("abas apos kill forcado: {restored:?}");
    close_gracefully(child2.id());
    let _ = std::fs::remove_dir_all(&base);
    assert!(restored.is_some(), "apos kill forcado a aba nao voltou");
}

#[test]
#[ignore]
fn sem_a_flag_a_aba_nao_volta_controle_negativo() {
    // Garante que o teste detecta a falha de verdade: abre e fecha como o app antigo
    // (sem --restore-last-session) e confere que a aba NAO volta.
    let base = temp_base();
    let port = serve();
    let url = format!("http://127.0.0.1:{port}/{MARKER}");
    let ud = launcher::user_data_dir(&base, "neg");
    std::fs::create_dir_all(&ud).unwrap();
    let _guard = Guard(ud.clone());
    let chrome = launcher::find_browser().expect("sem Chrome/Edge");
    let args = |u: Option<&str>| {
        let mut c = std::process::Command::new(&chrome);
        c.arg(format!("--user-data-dir={}", ud.display()))
            .args(["--no-first-run", "--no-default-browser-check", "--window-position=-32000,-32000", "--remote-debugging-port=0"]);
        if let Some(u) = u {
            c.arg(u);
        }
        c
    };
    let child = args(Some(&url)).spawn().unwrap();
    let pid = wait_for(Duration::from_secs(20), || winproc::instance_pid(&ud)).expect("abertura");
    wait_tab_with_marker(&ud).expect("a aba nao abriu");
    std::thread::sleep(Duration::from_secs(5));
    close_gracefully(pid);
    drop(child);
    let _ = std::fs::remove_file(ud.join("DevToolsActivePort"));
    let child2 = args(None).spawn().unwrap();
    let pid2 = wait_for(Duration::from_secs(20), || winproc::instance_pid(&ud)).expect("reabertura");
    std::thread::sleep(Duration::from_secs(6));
    let tabs = open_tabs(&ud).unwrap_or_default();
    println!("abas sem a flag: {tabs:?}");
    drop(child2);
    close_gracefully(pid2);
    let _ = std::fs::remove_dir_all(&base);
    assert!(!tabs.iter().any(|u| u.contains(MARKER)), "sem a flag a aba voltou?! o teste nao distingue");
}
