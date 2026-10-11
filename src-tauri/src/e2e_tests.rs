//! Testes de ponta a ponta com o Chrome/Edge instalado (abrem janelas fora da
//! tela, em perfis temporarios - nunca nos perfis reais).
//! Nao rodam por padrao:  cargo test -- --ignored --nocapture --test-threads=1 > log 2>&1
//!
//! Os sites de teste sao servidores locais; as paginas "reportam" o que enxergam
//! (navigator, tela, WebGL, canvas, worker, iframe de outro site) e o servidor
//! guarda tambem os cabecalhos HTTP recebidos: e exatamente o que um site veria.

use crate::{cdp, fingerprint, launcher, profile::Profile, profile::Proxy, proxy, stop_browser, ua, winproc};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

const MARKER: &str = "colmeia-e2e-marker";

// ------------------------------------------------------------------ site de teste

#[derive(Default)]
struct SiteState {
    reports: HashMap<String, Vec<Value>>,
    heads: Vec<(String, HashMap<String, String>)>,
}

struct Site {
    port: u16,
    state: Arc<Mutex<SiteState>>,
}

const REPORTER: &str = r#"
(async () => {
  const SRC = new URL(document.currentScript.src).searchParams.get('src');
  const hash = (s) => { let h = 5381; for (let i = 0; i < s.length; i++) h = ((h << 5) + h + s.charCodeAt(i)) >>> 0; return h; };
  const out = {};
  out.platform = navigator.platform; out.ua = navigator.userAgent; out.languages = navigator.languages;
  out.hc = navigator.hardwareConcurrency; out.dm = navigator.deviceMemory; out.webdriver = navigator.webdriver;
  const d = navigator.userAgentData;
  if (d) { out.uaplat = d.platform; out.brands = d.brands;
    out.high = await d.getHighEntropyValues(['architecture','bitness','model','platformVersion','fullVersionList','wow64']); }
  const ro = Intl.DateTimeFormat().resolvedOptions(); out.tz = ro.timeZone; out.locale = ro.locale;
  out.screen = [screen.width, screen.height, devicePixelRatio];
  try { const c = document.createElement('canvas'); const gl = c.getContext('webgl'); const e = gl.getExtension('WEBGL_debug_renderer_info');
    out.gl = [gl.getParameter(e.UNMASKED_VENDOR_WEBGL), gl.getParameter(e.UNMASKED_RENDERER_WEBGL)]; } catch (e) { out.gl = String(e); }
  try { const c = document.createElement('canvas'); c.width = 200; c.height = 50; const x = c.getContext('2d');
    x.fillStyle = '#f60'; x.fillRect(10, 10, 100, 30); x.fillStyle = '#069'; x.font = '16px Arial'; x.fillText('Colmeia', 12, 30);
    const a = c.toDataURL(), b = c.toDataURL(); out.canvasStable = a === b; out.canvasHash = hash(a); } catch (e) { out.canvas = String(e); }
  try { out.tostr = [
    Function.prototype.toString.call(Object.getOwnPropertyDescriptor(Screen.prototype, 'width').get),
    HTMLCanvasElement.prototype.toDataURL.toString(),
    'protoOwn:' + Function.prototype.toString.hasOwnProperty('prototype'),
    'navOwnDM:' + (Object.getOwnPropertyDescriptor(navigator, 'deviceMemory') !== undefined)
  ]; } catch (e) { out.tostr = String(e); }
  // cookie de sessao (sem validade) criado por JS: o que ja existia ANTES desta visita
  out.cookieBefore = document.cookie;
  if (!out.cookieBefore.includes('jsess=')) document.cookie = 'jsess=' + Date.now() + '; path=/';
  const finish = () => fetch('/report?src=' + SRC, { method: 'POST', body: JSON.stringify(out) });
  try {
    const w = new Worker(URL.createObjectURL(new Blob(['postMessage({ua:navigator.userAgent,platform:navigator.platform,hc:navigator.hardwareConcurrency,dm:navigator.deviceMemory,tz:Intl.DateTimeFormat().resolvedOptions().timeZone,langs:navigator.languages})'])));
    w.onmessage = (m) => { out.worker = m.data; finish(); };
    setTimeout(() => { if (!out.worker) { out.worker = 'sem resposta'; finish(); } }, 3000);
  } catch (e) { out.worker = String(e); finish(); }
})();"#;

fn read_request(s: &mut TcpStream) -> Option<(String, String, HashMap<String, String>, Vec<u8>)> {
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break p;
        }
        let n = s.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.lines();
    let first = lines.next()?;
    let mut it = first.split_whitespace();
    let method = it.next()?.to_string();
    let target = it.next()?.to_string();
    let headers: HashMap<String, String> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    let want: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut body = buf[head_end + 4..].to_vec();
    while body.len() < want {
        let n = s.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    Some((method, target, headers, body))
}

fn respond(s: &mut TcpStream, status: &str, extra: &str, body: &str) {
    let _ = write!(
        s,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: *\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

fn start_site() -> Site {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let state = Arc::new(Mutex::new(SiteState::default()));
    let st = state.clone();
    std::thread::spawn(move || {
        for conn in listener.incoming().flatten() {
            let st = st.clone();
            std::thread::spawn(move || {
                let mut s = conn;
                let Some((method, target, headers, body)) = read_request(&mut s) else { return };
                let (path, query) = target.split_once('?').unwrap_or((&target, ""));
                match (method.as_str(), path) {
                    ("OPTIONS", _) => respond(&mut s, "204 No Content", "", ""),
                    ("POST", "/report") => {
                        let src = query.strip_prefix("src=").unwrap_or("?").to_string();
                        if let Ok(v) = serde_json::from_slice::<Value>(&body) {
                            st.lock().unwrap().reports.entry(src).or_default().push(v);
                        }
                        respond(&mut s, "200 OK", "", "ok");
                    }
                    (_, "/reporter.js") => respond(&mut s, "200 OK", "Content-Type: text/javascript\r\n", REPORTER),
                    (_, "/favicon.ico") => respond(&mut s, "404 Not Found", "", ""),
                    (_, "/frame") => {
                        st.lock().unwrap().heads.push((path.to_string(), headers));
                        let html = format!(
                            "<title>frame</title><script src=\"http://localhost:{port}/reporter.js?src=frame\"></script>"
                        );
                        respond(&mut s, "200 OK", "", &html);
                    }
                    _ => {
                        st.lock().unwrap().heads.push((path.to_string(), headers));
                        let cookie = "";
                        let html = format!(
                            "<title>{path}</title><script src=\"/reporter.js?src={src}\"></script><iframe src=\"http://localhost:{port}/frame\"></iframe>",
                            src = path.trim_start_matches('/')
                        );
                        respond(&mut s, "200 OK", cookie, &html);
                    }
                }
            });
        }
    });
    Site { port, state }
}

impl Site {
    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    fn wait_report(&self, src: &str, ok: impl Fn(&Value) -> bool, secs: u64) -> Option<Value> {
        wait_for(Duration::from_secs(secs), || {
            self.state.lock().unwrap().reports.get(src)?.iter().rev().find(|v| ok(v)).cloned()
        })
    }

    fn last_head(&self, path: &str) -> Option<HashMap<String, String>> {
        self.state.lock().unwrap().heads.iter().rev().find(|(p, _)| p == path).map(|(_, h)| h.clone())
    }
}

// ------------------------------------------------------------------ utilitarios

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

/// Abas do navegador de teste (url, titulo), lidas pela porta de depuracao do perfil.
fn open_tabs(user_data: &Path) -> Option<Vec<(String, String)>> {
    let port: u16 = std::fs::read_to_string(user_data.join("DevToolsActivePort"))
        .ok()?
        .lines()
        .next()?
        .trim()
        .parse()
        .ok()?;
    let mut s = TcpStream::connect_timeout(&format!("127.0.0.1:{port}").parse().unwrap(), Duration::from_secs(2)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    write!(s, "GET /json/list HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").ok()?;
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
    let v: Value = serde_json::from_str(text.split_once("\r\n\r\n")?.1).ok()?;
    Some(
        v.as_array()?
            .iter()
            .filter(|t| t["type"] == "page")
            .map(|t| (t["url"].as_str().unwrap_or("").to_string(), t["title"].as_str().unwrap_or("").to_string()))
            .collect(),
    )
}

fn wait_tab(ud: &Path, secs: u64, ok: impl Fn(&(String, String)) -> bool) -> Option<Vec<(String, String)>> {
    wait_for(Duration::from_secs(secs), || open_tabs(ud).filter(|t| t.iter().any(&ok)))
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
    let n = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos();
    std::env::temp_dir().join(format!("colmeia-e2e-{n}"))
}

fn browser() -> Option<ua::Browser> {
    launcher::find_browser().and_then(|p| ua::installed_version(&p))
}

/// Perfil de teste "Mac em Toquio": tudo diferente do computador real.
fn mac_profile(id: &str) -> Profile {
    let mut fp = fingerprint::generate_for("macos", browser());
    fp.timezone = "Asia/Tokyo".into();
    fp.languages = vec!["ja-JP".into(), "ja".into()];
    fp.locale = "ja-JP".into();
    fp.screen_w = 2560;
    fp.screen_h = 1600;
    fp.pixel_ratio = 2.0;
    fp.hardware_concurrency = 8;
    fp.device_memory = 8;
    fp.webgl_vendor = "Google Inc. (Apple)".into();
    fp.webgl_renderer = "ANGLE (Apple, ANGLE Metal Renderer: Apple M2, Unspecified Version)".into();
    Profile { id: id.into(), name: id.into(), fingerprint: fp, ..Default::default() }
}

/// Abre o perfil exatamente como o app faz (`open_browser`): sem janela, controle
/// CDP anexado primeiro, janela depois.
struct Opened {
    child: std::process::Child,
    ctl: cdp::Controller,
    _chain: Option<proxy::ProxyChain>,
    ud: PathBuf,
}

fn open(base: &Path, p: &Profile, url: Option<String>) -> Opened {
    // janelas fora da tela (gancho de QA do launcher)
    std::env::set_var("COLMEIA_BROWSER_ARGS", "--window-position=-32000,-32000");
    let (child, ctl, chain) = crate::open_browser(base, p, url).unwrap();
    Opened { child, ctl, _chain: chain, ud: launcher::user_data_dir(base, &p.id) }
}
impl Opened {
    fn pid(&self) -> u32 {
        self.child.id()
    }
    /// Fecha como o botao Parar do app e confere que saiu sem precisar de forca.
    fn stop(&self) -> Duration {
        let t0 = Instant::now();
        stop_browser(self.pid(), Some(&self.ctl));
        let took = t0.elapsed();
        assert!(winproc::wait_exit(self.pid(), 0), "o navegador continuou aberto");
        took
    }
}

// ------------------------------------------------------------------ testes

#[test]
#[ignore]
fn fingerprint_via_cdp_chega_ao_site() {
    let base = temp_base();
    let site = start_site();
    let p = mac_profile("fp");
    let fp = p.fingerprint.clone();
    let o = open(&base, &p, Some(site.url("/top")));
    let _guard = Guard(o.ud.clone());

    // a janela so e pedida depois de o controle anexar: a 1a carga ja nasce protegida
    let r = site
        .wait_report("top", |v| v["platform"] == fp.platform.as_str(), 30)
        .expect("a pagina nunca reportou o fingerprint aplicado");
    println!("top: {}", serde_json::to_string(&r).unwrap());
    assert!(o.ctl.attached(), "controle nao ficou conectado");
    std::thread::sleep(Duration::from_secs(1));
    let every = site.state.lock().unwrap().reports.get("top").cloned().unwrap_or_default();
    assert!(
        every.iter().all(|v| v["platform"] == fp.platform.as_str() && v["screen"][0] == 2560 && v["tz"] == "Asia/Tokyo"),
        "alguma carga executou SEM o fingerprint: {every:?}"
    );

    // pagina principal
    assert!(r["ua"].as_str().unwrap().contains("Macintosh"), "UA: {}", r["ua"]);
    assert_eq!(r["uaplat"], "macOS");
    assert_eq!(r["high"]["architecture"], "arm");
    assert_eq!(r["high"]["platformVersion"], "14.5.0");
    assert_eq!(r["hc"], 8);
    assert_eq!(r["dm"], 8);
    assert_eq!(r["tz"], "Asia/Tokyo");
    assert_eq!(r["languages"][0], "ja-JP");
    assert_eq!(r["webdriver"], false, "navigator.webdriver nao pode ser true");
    assert_eq!(r["screen"][0], 2560);
    assert_eq!(r["screen"][2], 2.0);
    assert_eq!(r["gl"][0], fp.webgl_vendor.as_str());
    assert_eq!(r["gl"][1], fp.webgl_renderer.as_str());
    assert_eq!(r["canvasStable"], true, "canvas deve dar o mesmo resultado em chamadas repetidas");
    assert_eq!(r["tostr"][2], "protoOwn:false");
    assert_eq!(r["tostr"][3], "navOwnDM:false");
    assert!(r["tostr"][0].as_str().unwrap().contains("[native code]"));
    assert!(r["tostr"][1].as_str().unwrap().contains("[native code]"));
    // Client Hints: a lista de marcas e da versao REAL do navegador
    let real = browser().unwrap();
    assert_eq!(r["brands"][0]["version"], real.major.to_string().as_str());

    // worker dedicado
    let w = &r["worker"];
    assert_eq!(w["platform"], fp.platform.as_str(), "worker vaza a plataforma real: {w}");
    assert_eq!(w["hc"], 8);
    assert_eq!(w["dm"], 8);
    assert_eq!(w["tz"], "Asia/Tokyo");
    assert!(w["ua"].as_str().unwrap().contains("Macintosh"));

    // iframe de OUTRO site (localhost x 127.0.0.1 = processo separado)
    let f = site
        .wait_report("frame", |v| v["platform"] == fp.platform.as_str(), 15)
        .expect("o iframe de outro site nao recebeu o fingerprint");
    println!("frame: {}", serde_json::to_string(&f).unwrap());
    assert_eq!(f["screen"][0], 2560, "script de pagina nao chegou ao iframe: {f}");
    assert_eq!(f["gl"][0], fp.webgl_vendor.as_str());
    assert_eq!(f["canvasHash"], r["canvasHash"], "mesmo perfil = mesmo canvas em qualquer frame");
    assert_eq!(f["uaplat"], "macOS");

    // cabecalhos HTTP. A 1a requisicao da janela (/top) sai antes de o CDP assumir: UA e idioma
    // ja vao nativos e o sistema REAL nao pode aparecer em Sec-CH-UA-Platform.
    let h = site.last_head("/top").unwrap();
    println!("cabecalhos de /top (1a requisicao): {h:?}");
    assert!(h["user-agent"].contains("Macintosh"), "UA no cabecalho: {}", h["user-agent"]);
    assert!(h["accept-language"].starts_with("ja"), "Accept-Language: {}", h["accept-language"]);
    assert_ne!(
        h.get("sec-ch-ua-platform").map(String::as_str),
        Some("\"Windows\""),
        "a 1a requisicao entregou o sistema real em Sec-CH-UA-Platform"
    );
    // ja o iframe de outro site (carregado depois de o CDP assumir) sai 100% com os valores do perfil
    let hf = site.last_head("/frame").unwrap();
    println!("cabecalhos de /frame: {hf:?}");
    assert!(hf["user-agent"].contains("Macintosh"));
    assert_eq!(hf["sec-ch-ua-platform"], "\"macOS\"", "o CDP nao assumiu os Client Hints do iframe");
    assert!(hf["sec-ch-ua"].contains("Google Chrome"));

    let took = o.stop();
    println!("Parar via CDP em {took:?}");
    assert!(took < Duration::from_secs(7));
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
#[ignore]
fn parar_via_cdp_preserva_aba_e_cookie_de_sessao() {
    let base = temp_base();
    let site = start_site();
    let p = mac_profile("cookie");
    let o = open(&base, &p, Some(site.url("/cookie")));
    let _guard = Guard(o.ud.clone());
    let first = site
        .wait_report("cookie", |v| v["platform"] == p.fingerprint.platform.as_str(), 30)
        .expect("pagina nao reportou");
    assert_eq!(first["cookieBefore"], "", "o cookie ja existia na 1a visita?");
    std::thread::sleep(Duration::from_secs(2));
    let took = o.stop();
    println!("Parar via CDP em {took:?}");
    drop(o);
    let n_before = site.state.lock().unwrap().reports.get("cookie").map_or(0, |v| v.len());

    // reabre SEM url: a aba volta (ja protegida) e o cookie SEM validade tambem (login preservado)
    let o2 = open(&base, &p, None);
    let _g2 = Guard(o2.ud.clone());
    let r = wait_for(Duration::from_secs(30), || {
        site.state.lock().unwrap().reports.get("cookie")?.iter().skip(n_before).next().cloned()
    });
    let tabs = open_tabs(&o2.ud);
    o2.stop();
    let _ = std::fs::remove_dir_all(&base);
    let r = r.unwrap_or_else(|| panic!("a aba nao voltou; abas: {tabs:?}"));
    println!("apos reabrir: {r}");
    assert!(r["cookieBefore"].as_str().unwrap().contains("jsess="), "o cookie de sessao se perdeu: {}", r["cookieBefore"]);
    assert_eq!(r["platform"], p.fingerprint.platform.as_str(), "a aba restaurada executou sem fingerprint");
    assert_eq!(r["screen"][0], 2560, "a aba restaurada executou sem fingerprint");
}

#[test]
#[ignore]
fn fechar_a_ultima_janela_encerra_o_navegador() {
    // O processo abre sem janela inicial; ao fechar a ultima, o app tem de encerrar o navegador
    // (o Chrome sozinho ficaria vivo em segundo plano).
    let base = temp_base();
    let site = start_site();
    let p = mac_profile("lastwin");
    let o = open(&base, &p, Some(site.url("/top")));
    let _guard = Guard(o.ud.clone());
    wait_tab(&o.ud, 20, |(u, _)| u.contains("/top")).expect("a janela nao abriu");
    std::thread::sleep(Duration::from_secs(2));
    assert!(winproc::close_windows(o.pid()), "nao achei a janela para fechar");
    let t0 = Instant::now();
    let gone = wait_for(Duration::from_secs(12), || winproc::wait_exit(o.pid(), 0).then_some(()));
    println!("navegador saiu {:?} apos fechar a ultima janela", t0.elapsed());
    let _ = std::fs::remove_dir_all(&base);
    assert!(gone.is_some(), "o navegador ficou vivo em segundo plano sem nenhuma janela");
}

/// Proxy HTTP "de verdade": exige Basic e responde pagina propria (sem sair para a internet).
struct UpstreamHttp {
    port: u16,
    seen: Arc<Mutex<Vec<String>>>,
}

fn start_upstream_http(user: &'static str, pass: &'static str) -> UpstreamHttp {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s2 = seen.clone();
    std::thread::spawn(move || {
        for conn in l.incoming().flatten() {
            let seen = s2.clone();
            std::thread::spawn(move || {
                let mut s = conn;
                let Some((method, target, headers, _)) = read_request(&mut s) else { return };
                let want = format!("Basic {}", {
                    use base64::Engine;
                    base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"))
                });
                let ok = headers.get("proxy-authorization") == Some(&want);
                seen.lock().unwrap().push(format!("{method} {target} auth={}", if ok { "ok" } else { "ausente/errada" }));
                if !ok {
                    let _ = write!(s, "HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm=\"colmeia\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                } else if method == "CONNECT" {
                    let _ = write!(s, "HTTP/1.1 200 Connection Established\r\n\r\n"); // depois disso a TLS falha: nao importa
                } else {
                    respond(&mut s, "200 OK", "", "<title>proxied-ok</title><h1>via proxy http</h1>");
                }
            });
        }
    });
    UpstreamHttp { port, seen }
}

#[test]
#[ignore]
fn proxy_http_com_senha_via_proxy_local() {
    let base = temp_base();
    let up = start_upstream_http("colmeia", "s3cr3t");
    let mut p = mac_profile("proxy-http");
    p.proxy = Proxy { kind: "http".into(), host: "127.0.0.1".into(), port: up.port, username: "colmeia".into(), password: "s3cr3t".into() };
    let o = open(&base, &p, Some("http://colmeia-http.test/".into()));
    let _guard = Guard(o.ud.clone());

    let tabs = wait_tab(&o.ud, 30, |(_, t)| t == "proxied-ok");
    let seen = up.seen.lock().unwrap().clone();
    println!("o proxy HTTP viu: {seen:?}");
    assert!(tabs.is_some(), "a pagina nao veio pelo proxy autenticado. abas: {:?}", open_tabs(&o.ud));
    assert!(seen.iter().any(|l| l.contains("colmeia-http.test") && l.ends_with("auth=ok")));
    assert!(!seen.iter().any(|l| l.ends_with("auth=ausente/errada")), "o Chrome nao devia falar sem senha com o proxy: {seen:?}");

    // HTTPS: o Chrome pede CONNECT; o proxy local repassa com a senha
    let site_https = "https://colmeia-https.test/";
    let _ = launcher::launch(&base, &p, launcher::LaunchOpts { mode: launcher::Mode::Window { restore: false }, start_url: Some(site_https.into()), ..Default::default() });
    let got = wait_for(Duration::from_secs(20), || {
        up.seen.lock().unwrap().iter().find(|l| l.starts_with("CONNECT colmeia-https.test:443")).cloned()
    });
    println!("CONNECT visto: {got:?}");
    assert!(got.is_some_and(|l| l.ends_with("auth=ok")), "CONNECT nao chegou autenticado");

    o.stop();
    let _ = std::fs::remove_dir_all(&base);
}

/// SOCKS5 com usuario/senha (o Chrome sozinho nao autentica SOCKS5).
fn start_socks5(user: &'static str, pass: &'static str, origin_port: u16) -> (u16, Arc<Mutex<Vec<String>>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s2 = seen.clone();
    std::thread::spawn(move || {
        for conn in l.incoming().flatten() {
            let seen = s2.clone();
            std::thread::spawn(move || {
                let mut c = conn;
                let mut b = [0u8; 2];
                if c.read_exact(&mut b).is_err() || b[0] != 5 {
                    return;
                }
                let mut methods = vec![0u8; b[1] as usize];
                let _ = c.read_exact(&mut methods);
                if !methods.contains(&2) {
                    let _ = c.write_all(&[5, 0xff]);
                    seen.lock().unwrap().push("cliente nao ofereceu usuario/senha".into());
                    return;
                }
                let _ = c.write_all(&[5, 2]);
                let mut v = [0u8; 2];
                let _ = c.read_exact(&mut v);
                let mut u = vec![0u8; v[1] as usize];
                let _ = c.read_exact(&mut u);
                let mut pl = [0u8; 1];
                let _ = c.read_exact(&mut pl);
                let mut pw = vec![0u8; pl[0] as usize];
                let _ = c.read_exact(&mut pw);
                let ok = u == user.as_bytes() && pw == pass.as_bytes();
                let _ = c.write_all(&[1, if ok { 0 } else { 1 }]);
                if !ok {
                    seen.lock().unwrap().push("senha errada".into());
                    return;
                }
                let mut h = [0u8; 4];
                if c.read_exact(&mut h).is_err() {
                    return;
                }
                let host = match h[3] {
                    3 => {
                        let mut l = [0u8; 1];
                        let _ = c.read_exact(&mut l);
                        let mut name = vec![0u8; l[0] as usize];
                        let _ = c.read_exact(&mut name);
                        String::from_utf8_lossy(&name).to_string()
                    }
                    1 => {
                        let mut a = [0u8; 4];
                        let _ = c.read_exact(&mut a);
                        format!("{}.{}.{}.{}", a[0], a[1], a[2], a[3])
                    }
                    _ => return,
                };
                let mut pt = [0u8; 2];
                let _ = c.read_exact(&mut pt);
                seen.lock().unwrap().push(format!("conectar {host}:{} auth=ok", u16::from_be_bytes(pt)));
                // todo destino "falso" cai no site de teste local
                let Ok(origin) = TcpStream::connect(("127.0.0.1", origin_port)) else {
                    let _ = c.write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]);
                    return;
                };
                let _ = c.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0]);
                let (mut c2, mut o2) = (c.try_clone().unwrap(), origin.try_clone().unwrap());
                let t = std::thread::spawn(move || {
                    let _ = std::io::copy(&mut c2, &mut o2);
                    let _ = o2.shutdown(std::net::Shutdown::Write);
                });
                let mut origin_r = origin;
                let _ = std::io::copy(&mut origin_r, &mut c);
                let _ = t.join();
            });
        }
    });
    (port, seen)
}

#[test]
#[ignore]
fn proxy_socks5_com_senha_via_proxy_local() {
    let base = temp_base();
    let site = start_site();
    let (sp, seen) = start_socks5("colmeia", "s3cr3t", site.port);
    let mut p = mac_profile("proxy-socks");
    p.proxy = Proxy { kind: "socks5".into(), host: "127.0.0.1".into(), port: sp, username: "colmeia".into(), password: "s3cr3t".into() };
    let o = open(&base, &p, Some("http://colmeia-socks.test/top".into()));
    let _guard = Guard(o.ud.clone());

    // a pagina vem do site de teste, mas por tras do SOCKS5 autenticado
    let r = site.wait_report("top", |v| v["platform"] == p.fingerprint.platform.as_str(), 30);
    let log = seen.lock().unwrap().clone();
    println!("o SOCKS5 viu: {log:?}");
    assert!(r.is_some(), "nada chegou pelo SOCKS5. abas: {:?}", open_tabs(&o.ud));
    assert!(log.iter().any(|l| l.contains("colmeia-socks.test") && l.ends_with("auth=ok")));
    o.stop();
    let _ = std::fs::remove_dir_all(&base);
}

// -------------------------- restauracao de abas (sessao) - nao depende de fingerprint

#[test]
#[ignore]
fn stop_fecha_com_sessao_preservada_e_reabre_com_as_abas() {
    let base = temp_base();
    let site = start_site();
    let url = site.url(&format!("/{MARKER}"));
    let p = mac_profile("e2e");
    let ud = launcher::user_data_dir(&base, &p.id);
    let _guard = Guard(ud.clone());

    // 1) abre com uma URL; o navegador tem de ser achado pelo caminho do perfil
    let o = open(&base, &p, Some(url));
    let pid = wait_for(Duration::from_secs(20), || winproc::instance_pid(&ud)).expect("navegador nao foi achado pelo --user-data-dir");
    assert_eq!(pid, o.pid(), "instance_pid devolveu outro processo");
    assert!(wait_tab(&ud, 20, |(u, _)| u.contains(MARKER)).is_some(), "a aba com a URL nao abriu");
    std::thread::sleep(Duration::from_secs(5)); // tempo para gravar a sessao

    // 2) Parar: fechamento educado (nao a forca)
    let took = o.stop();
    println!("fechou em {took:?}");
    assert!(took < Duration::from_secs(7), "caiu no kill forcado ({took:?})");
    assert!(wait_for(Duration::from_secs(5), || winproc::instance_pid(&ud).is_none().then_some(())).is_some());
    drop(o);

    // 3) reabre SEM url: a aba de antes tem de voltar
    let o2 = open(&base, &p, None);
    let restored = wait_tab(&ud, 25, |(u, _)| u.contains(MARKER));
    println!("abas na 2a abertura: {restored:?}");
    o2.stop();
    let _ = std::fs::remove_dir_all(&base);
    assert!(restored.is_some(), "a aba aberta antes nao foi restaurada");
}

#[test]
#[ignore]
fn kill_forcado_tambem_restaura_as_abas() {
    let base = temp_base();
    let site = start_site();
    let url = site.url(&format!("/{MARKER}"));
    let p = mac_profile("e2e-kill");
    let ud = launcher::user_data_dir(&base, &p.id);
    let _guard = Guard(ud.clone());

    let mut o = open(&base, &p, Some(url));
    wait_tab(&ud, 20, |(u, _)| u.contains(MARKER)).expect("a aba com a URL nao abriu");
    // O Chrome so grava a sessao em disco depois de alguns segundos (medido: com 8 s
    // ela ainda se perde num kill; com 20 s nao). Por isso o kill espera.
    std::thread::sleep(Duration::from_secs(25));
    crate::kill_pid_tree(o.pid()); // o PC desligando a forca / queda de energia
    let _ = o.child.wait();
    drop(o);
    std::thread::sleep(Duration::from_millis(1500)); // processos filhos soltarem a pasta

    let o2 = open(&base, &p, None);
    let restored = wait_tab(&ud, 25, |(u, _)| u.contains(MARKER));
    println!("abas apos kill forcado: {restored:?}");
    o2.stop();
    let _ = std::fs::remove_dir_all(&base);
    assert!(restored.is_some(), "apos kill forcado a aba nao voltou");
}

#[test]
#[ignore]
fn sem_a_flag_a_aba_nao_volta_controle_negativo() {
    // Garante que o teste detecta a falha de verdade: abre e fecha como o app antigo
    // (sem --restore-last-session) e confere que a aba NAO volta.
    let base = temp_base();
    let site = start_site();
    let url = site.url(&format!("/{MARKER}"));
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
    wait_tab(&ud, 20, |(u, _)| u.contains(MARKER)).expect("a aba nao abriu");
    std::thread::sleep(Duration::from_secs(5));
    crate::close_gracefully(pid);
    drop(child);
    let _ = std::fs::remove_file(ud.join("DevToolsActivePort"));
    let child2 = args(None).spawn().unwrap();
    let pid2 = wait_for(Duration::from_secs(20), || winproc::instance_pid(&ud)).expect("reabertura");
    std::thread::sleep(Duration::from_secs(6));
    let tabs = open_tabs(&ud).unwrap_or_default();
    println!("abas sem a flag: {tabs:?}");
    drop(child2);
    crate::close_gracefully(pid2);
    let _ = std::fs::remove_dir_all(&base);
    assert!(!tabs.iter().any(|(u, _)| u.contains(MARKER)), "sem a flag a aba voltou?! o teste nao distingue");
}
