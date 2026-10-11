//! Controle do navegador por CDP (Chrome DevTools Protocol).
//!
//! O Google Chrome ignora `--load-extension`, entao o fingerprint nao pode vir de
//! uma extensao. Aqui cada navegador de perfil abre uma porta de depuracao local
//! (127.0.0.1) e uma thread conecta nela, "pega" cada aba/iframe/worker assim que
//! nasce (auto-attach pausado) e aplica, antes de a pagina rodar:
//!   - UA, Client Hints, plataforma e idiomas nativos (cabecalhos HTTP incluidos);
//!   - fuso horario e nucleos de CPU;
//!   - um script que cobre o que o CDP nao cobre (memoria, tela, WebGL, canvas);
//!   - um patch nos workers (plataforma e CPU).
//! Tambem fecha o navegador por `Browser.close`, que preserva a sessao inteira.

use crate::profile::Fingerprint;
use crate::ua;
use serde_json::{json, Value};
use std::collections::{HashSet, VecDeque};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use tungstenite::{Message, WebSocket};

const FP_INJECT: &str = include_str!("js/fp_inject.js");
const WORKER_PATCH: &str = include_str!("js/worker_patch.js");

/// Tudo que o navegador deve "ser", calculado a partir do fingerprint + navegador real.
pub struct Spoof {
    pub user_agent: String,
    pub accept_language: String,
    pub platform: String,
    pub metadata: Value,
    pub timezone: String,
    pub hardware_concurrency: u32,
    page_script: String,
    worker_script: String,
}

pub fn build_spoof(fp: &Fingerprint, browser: &ua::Browser) -> Spoof {
    let fp_json = serde_json::to_string(fp).unwrap_or_else(|_| "{}".into());
    Spoof {
        user_agent: ua::ua_string(&fp.os, browser),
        accept_language: fp.languages.join(","),
        platform: fp.platform.clone(),
        metadata: ua::metadata(fp, browser),
        timezone: fp.timezone.clone(),
        hardware_concurrency: fp.hardware_concurrency,
        page_script: FP_INJECT.replace("__FP_JSON__", &fp_json),
        worker_script: WORKER_PATCH.replace("__FP_JSON__", &fp_json),
    }
}

#[derive(Default)]
struct Shared {
    attached: AtomicBool,
    finished: AtomicBool,
}

enum Cmd {
    Close,
}

pub struct Options {
    pub user_data: PathBuf,
    pub fp: Fingerprint,
    /// Chamado UMA vez, assim que o controle esta anexado (ou se ele falhar antes disso).
    /// E aqui que se pede a janela ao navegador que abriu sem nenhuma: tudo que nascer
    /// depois chega pausado e ja recebe o fingerprint antes de executar.
    pub on_ready: Option<Box<dyn FnOnce() + Send>>,
    /// Fecha o navegador quando a ultima janela fecha (o processo aberto sem janela
    /// inicial, ao contrario do Chrome normal, ficaria vivo em segundo plano).
    pub exit_when_empty: bool,
}

/// Controlador de UM navegador de perfil (uma thread propria).
#[derive(Clone)]
pub struct Controller {
    tx: mpsc::Sender<Cmd>,
    shared: Arc<Shared>,
}

impl Controller {
    pub fn start(mut opts: Options) -> Controller {
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(Shared::default());
        let s2 = shared.clone();
        let mut ready = opts.on_ready.take();
        let spawned = std::thread::Builder::new().name("cdp".into()).spawn(move || {
            let _ = run(&opts, rx, &s2, &mut ready);
            s2.finished.store(true, Ordering::SeqCst);
            // o controle falhou antes de anexar: ainda assim o usuario precisa da janela
            if let Some(f) = ready.take() {
                f();
            }
        });
        if spawned.is_err() {
            shared.finished.store(true, Ordering::SeqCst);
        }
        Controller { tx, shared }
    }

    /// O controle esta conectado e aplicando o fingerprint.
    pub fn attached(&self) -> bool {
        self.shared.attached.load(Ordering::SeqCst) && !self.finished()
    }

    pub fn finished(&self) -> bool {
        self.shared.finished.load(Ordering::SeqCst)
    }

    /// Pede ao navegador que feche inteiro (`Browser.close`): salva abas, janelas e cookies.
    pub fn close_browser(&self) -> bool {
        self.tx.send(Cmd::Close).is_ok()
    }
}

// ---------------------------------------------------------------- conexao

struct Conn {
    ws: WebSocket<TcpStream>,
    next_id: u64,
    queued: VecDeque<Value>,
}

impl Conn {
    fn send(&mut self, method: &str, params: Value, session: Option<&str>) -> Result<u64, String> {
        self.next_id += 1;
        let mut msg = json!({ "id": self.next_id, "method": method, "params": params });
        if let Some(s) = session {
            msg["sessionId"] = json!(s);
        }
        self.ws
            .send(Message::text(msg.to_string()))
            .map_err(|e| e.to_string())?;
        Ok(self.next_id)
    }

    /// Le uma mensagem; `Ok(None)` = nada chegou dentro do tempo de leitura.
    fn read(&mut self) -> Result<Option<Value>, String> {
        match self.ws.read() {
            Ok(Message::Text(t)) => Ok(serde_json::from_str(t.as_str()).ok()),
            Ok(Message::Close(_)) => Err("conexao encerrada".into()),
            Ok(_) => Ok(None),
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) =>
            {
                Ok(None)
            }
            Err(e) => Err(e.to_string()),
        }
    }

    /// Envia e espera a resposta; eventos que chegarem no meio ficam na fila.
    fn request(&mut self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        let id = self.send(method, params, None)?;
        let t0 = Instant::now();
        while t0.elapsed() < timeout {
            if let Some(m) = self.read()? {
                if m["id"].as_u64() == Some(id) {
                    return match m.get("error") {
                        Some(e) => Err(e.to_string()),
                        None => Ok(m["result"].clone()),
                    };
                }
                self.queued.push_back(m);
            }
        }
        Err(format!("{method}: sem resposta"))
    }
}

/// Porta e caminho do websocket, gravados pelo navegador em `DevToolsActivePort`.
fn read_port_file(user_data: &Path) -> Option<(u16, String)> {
    let text = std::fs::read_to_string(user_data.join("DevToolsActivePort")).ok()?;
    let mut lines = text.lines();
    let port: u16 = lines.next()?.trim().parse().ok()?;
    let path = lines.next()?.trim().to_string();
    (!path.is_empty()).then_some((port, path))
}

fn connect(user_data: &Path, wait: Duration) -> Result<WebSocket<TcpStream>, String> {
    let t0 = Instant::now();
    let mut last = String::from("porta de depuracao nao apareceu");
    while t0.elapsed() < wait {
        if let Some((port, path)) = read_port_file(user_data) {
            let addr: std::net::SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
            match TcpStream::connect_timeout(&addr, Duration::from_secs(2)) {
                Ok(stream) => {
                    let _ = stream.set_nodelay(true);
                    let url = format!("ws://127.0.0.1:{port}{path}");
                    match tungstenite::client::client(url.as_str(), stream) {
                        Ok((ws, _)) => return Ok(ws),
                        Err(e) => last = format!("handshake: {e}"),
                    }
                }
                Err(e) => last = format!("conexao: {e}"),
            }
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    Err(last)
}

// ---------------------------------------------------------------- laco principal

/// Pagina real de navegacao (nao DevTools nem paginas internas de extensao).
fn is_user_page(kind: &str, url: &str) -> bool {
    kind == "page" && !url.starts_with("devtools://") && !url.starts_with("chrome-extension://")
}

fn run(
    opts: &Options,
    rx: mpsc::Receiver<Cmd>,
    shared: &Shared,
    ready: &mut Option<Box<dyn FnOnce() + Send>>,
) -> Result<(), String> {
    let ws = connect(&opts.user_data, Duration::from_secs(15))?;
    ws.get_ref()
        .set_read_timeout(Some(Duration::from_millis(100)))
        .map_err(|e| e.to_string())?;
    let mut conn = Conn { ws, next_id: 0, queued: VecDeque::new() };

    let version = conn.request("Browser.getVersion", json!({}), Duration::from_secs(8))?;
    let product = version["product"].as_str().unwrap_or("");
    let browser = ua::parse_product(product).ok_or_else(|| format!("produto desconhecido: {product}"))?;
    let spoof = build_spoof(&opts.fp, &browser);

    conn.request(
        "Target.setAutoAttach",
        json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true }),
        Duration::from_secs(8),
    )?;
    shared.attached.store(true, Ordering::SeqCst);
    // Anexado: agora e seguro pedir a janela (e restaurar a sessao anterior).
    if let Some(f) = ready.take() {
        f();
    }

    // Sessoes das paginas abertas, para fechar o navegador quando a ultima fechar.
    let mut pages: HashSet<String> = HashSet::new();
    let mut had_pages = false;
    let mut empty_since: Option<Instant> = None;
    let mut closing = false;

    loop {
        match rx.try_recv() {
            Ok(Cmd::Close) => {
                closing = true;
                let _ = conn.send("Browser.close", json!({}), None);
            }
            Err(mpsc::TryRecvError::Empty) | Err(mpsc::TryRecvError::Disconnected) => {}
        }
        let msg = match conn.queued.pop_front() {
            Some(m) => Some(m),
            None => conn.read()?,
        };
        if let Some(m) = msg {
            match m["method"].as_str() {
                Some("Target.attachedToTarget") => {
                    let p = &m["params"];
                    let kind = p["targetInfo"]["type"].as_str().unwrap_or("");
                    let url = p["targetInfo"]["url"].as_str().unwrap_or("");
                    if is_user_page(kind, url) {
                        if let Some(sid) = p["sessionId"].as_str() {
                            pages.insert(sid.to_string());
                            had_pages = true;
                            empty_since = None;
                        }
                    }
                    configure_target(&mut conn, &spoof, p)?;
                }
                Some("Target.detachedFromTarget") => {
                    if let Some(sid) = m["params"]["sessionId"].as_str() {
                        if pages.remove(sid) && pages.is_empty() && had_pages {
                            empty_since = Some(Instant::now());
                        }
                    }
                }
                _ => {}
            }
        }
        // Ultima janela fechada: encerra o navegador (como o Chrome normal faria).
        if opts.exit_when_empty
            && !closing
            && empty_since.is_some_and(|t| t.elapsed() > Duration::from_millis(1500))
        {
            closing = true;
            let _ = conn.send("Browser.close", json!({}), None);
        }
    }
}

/// Aplica o fingerprint a um alvo recem-anexado e libera sua execucao.
fn configure_target(conn: &mut Conn, spoof: &Spoof, p: &Value) -> Result<(), String> {
    let Some(sid) = p["sessionId"].as_str() else { return Ok(()) };
    let kind = p["targetInfo"]["type"].as_str().unwrap_or("");
    let url = p["targetInfo"]["url"].as_str().unwrap_or("");
    let waiting = p["waitingForDebugger"].as_bool().unwrap_or(false);
    let ours = !url.starts_with("chrome-extension://");

    match kind {
        "page" | "iframe" => {
            // Page.enable e necessario para o script persistir entre navegacoes.
            conn.send("Page.enable", json!({}), Some(sid))?;
            conn.send(
                "Page.addScriptToEvaluateOnNewDocument",
                json!({ "source": spoof.page_script, "runImmediately": true }),
                Some(sid),
            )?;
            conn.send(
                "Emulation.setUserAgentOverride",
                json!({
                    "userAgent": spoof.user_agent,
                    "acceptLanguage": spoof.accept_language,
                    "platform": spoof.platform,
                    "userAgentMetadata": spoof.metadata,
                }),
                Some(sid),
            )?;
            conn.send("Emulation.setTimezoneOverride", json!({ "timezoneId": spoof.timezone }), Some(sid))?;
            conn.send(
                "Emulation.setHardwareConcurrencyOverride",
                json!({ "hardwareConcurrency": spoof.hardware_concurrency }),
                Some(sid),
            )?;
        }
        "worker" | "service_worker" | "shared_worker" if ours => {
            conn.send(
                "Network.setUserAgentOverride",
                json!({
                    "userAgent": spoof.user_agent,
                    "acceptLanguage": spoof.accept_language,
                    "platform": spoof.platform,
                    "userAgentMetadata": spoof.metadata,
                }),
                Some(sid),
            )?;
            conn.send("Runtime.evaluate", json!({ "expression": spoof.worker_script }), Some(sid))?;
        }
        _ => {}
    }

    // iframes de outro site e workers viram alvos filhos desta sessao
    conn.send(
        "Target.setAutoAttach",
        json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true }),
        Some(sid),
    )?;
    if waiting {
        conn.send("Runtime.runIfWaitingForDebugger", json!({}), Some(sid))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fingerprint;

    #[test]
    fn spoof_segue_o_so_do_fingerprint_e_a_versao_real() {
        let fp = fingerprint::generate_for("macos", None);
        let b = ua::Browser { full: "142.0.7444.162".into(), major: 142, edge: false };
        let s = build_spoof(&fp, &b);
        assert!(s.user_agent.contains("Macintosh") && s.user_agent.contains("Chrome/142.0.0.0"));
        assert_eq!(s.platform, "MacIntel");
        assert_eq!(s.metadata["platform"], "macOS");
        assert!(s.page_script.contains("\"platform\":\"MacIntel\""));
        assert!(!s.page_script.contains("__FP_JSON__"));
        assert!(!s.worker_script.contains("__FP_JSON__"));
    }
}
