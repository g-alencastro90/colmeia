use crate::profile::Profile;
use crate::ua;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

/// Localiza um binario Chromium instalado (Chrome ou Edge).
pub fn find_browser() -> Option<PathBuf> {
    let candidates = [
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
    ];
    candidates.iter().map(PathBuf::from).find(|p| p.exists())
}

/// Pasta de dados do navegador de um perfil (o `--user-data-dir`).
pub fn user_data_dir(base: &Path, id: &str) -> PathBuf {
    base.join("profiles").join(id).join("user-data")
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mode {
    /// Processo completo: flags, restauracao da sessao e URL de uma vez.
    #[default]
    Normal,
    /// Processo do navegador SEM janela: o controle CDP conecta antes de qualquer
    /// pagina existir e so entao a janela e pedida (`Window`). Assim nenhuma aba,
    /// nem as restauradas, carrega antes de o fingerprint estar aplicado.
    Deferred,
    /// Pede uma janela a um navegador ja aberto (mesmo --user-data-dir): o novo
    /// processo entrega o pedido e sai.
    Window { restore: bool },
}

#[derive(Default)]
pub struct LaunchOpts<'a> {
    pub mode: Mode,
    pub browser: Option<String>,
    pub start_url: Option<String>,
    /// Porta do proxy local encadeado (quando o proxy do perfil tem usuario/senha).
    pub local_proxy: Option<u16>,
    pub extra_args: &'a [String],
}

const RESTORE_FLAGS: [&str; 2] = [
    // Retoma abas e janelas da ultima vez, seja o navegador fechado, parado pelo app,
    // encerrado a forca ou o PC reiniciado.
    "--restore-last-session",
    // Sem isto, o aviso "o Chrome nao foi fechado corretamente" bloquearia a
    // restauracao automatica depois de um encerramento abrupto.
    "--hide-crash-restore-bubble",
];

/// Abre o navegador isolado do perfil. O fingerprint e aplicado por CDP (ver
/// `cdp.rs`); aqui vao as flags nativas que valem desde o primeiro byte.
pub fn launch(base: &Path, profile: &Profile, o: LaunchOpts) -> Result<Child, String> {
    let browser_path = o
        .browser
        .clone()
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .or_else(find_browser)
        .ok_or_else(|| "Chrome/Edge nao encontrado no sistema.".to_string())?;

    let user_data = user_data_dir(base, &profile.id);
    let mut cmd = Command::new(&browser_path);
    cmd.arg(format!("--user-data-dir={}", user_data.display()));

    if let Mode::Window { restore } = o.mode {
        // so entrega o pedido de janela ao navegador que ja esta aberto
        if restore {
            cmd.args(RESTORE_FLAGS);
        }
        if let Some(url) = o.start_url.filter(|u| !u.is_empty()) {
            cmd.arg(url);
        }
        return cmd.spawn().map_err(|e| e.to_string());
    }

    // Sem Preferences = primeiro uso deste perfil.
    let first_run = !user_data.join("Default").join("Preferences").exists();
    fs::create_dir_all(&user_data).map_err(|e| e.to_string())?;
    // arquivo velho de uma execucao anterior faria o controle conectar no nada
    let _ = fs::remove_file(user_data.join("DevToolsActivePort"));

    let fp = &profile.fingerprint;
    cmd.arg("--no-first-run");
    cmd.arg("--no-default-browser-check");
    cmd.arg("--disable-features=Translate");
    cmd.arg(format!("--lang={}", fp.locale));
    // Idiomas e User-Agent ja na primeira requisicao (o CDP assume depois de conectar).
    if !fp.languages.is_empty() {
        cmd.arg(format!("--accept-lang={}", fp.languages.join(",")));
    }
    if let Some(b) = ua::installed_version(&browser_path) {
        cmd.arg(format!("--user-agent={}", ua::ua_string(&fp.os, &b)));
    }
    // Porta de depuracao local (127.0.0.1): e por onde o fingerprint e aplicado.
    // O segundo argumento impede que o Chrome marque navigator.webdriver = true.
    cmd.arg("--remote-debugging-port=0");
    cmd.arg("--disable-blink-features=AutomationControlled");
    // A 1a requisicao de uma janela nova sai antes de o CDP assumir. Com isto ela vai sem
    // Client Hints (em vez de entregar o sistema real em Sec-CH-UA-Platform); as seguintes
    // ja saem com os valores do perfil.
    cmd.arg("--enable-features=UACHOverrideBlank");

    // Tamanho fixo so na primeira abertura: depois o proprio navegador devolve
    // a janela ao tamanho/posicao em que foi deixada.
    if first_run {
        cmd.arg("--window-size=1280,800");
    }

    // As flags de restauracao vao no processo do navegador mesmo quando ele abre sem
    // janela: e ele quem restaura quando a janela e pedida depois (medido: se faltarem
    // aqui, o pedido de janela abre so uma aba nova).
    cmd.args(RESTORE_FLAGS);
    if o.mode == Mode::Deferred {
        cmd.arg("--no-startup-window");
    }

    // Timezone nativo via variavel de ambiente (vale ate para workers).
    if !fp.timezone.is_empty() {
        cmd.env("TZ", &fp.timezone);
    }

    // Proxy por perfil.
    let has_proxy = profile.proxy.kind != "none" && !profile.proxy.host.is_empty();
    if let Some(port) = o.local_proxy {
        cmd.arg(format!("--proxy-server=http://127.0.0.1:{port}"));
    } else if has_proxy {
        let scheme = if profile.proxy.kind == "socks5" { "socks5" } else { "http" };
        cmd.arg(format!(
            "--proxy-server={}://{}:{}",
            scheme, profile.proxy.host, profile.proxy.port
        ));
    }
    if has_proxy {
        // WebRTC nao pode revelar o IP real por fora do proxy
        cmd.arg("--force-webrtc-ip-handling-policy=disable_non_proxied_udp");
    }

    for a in o.extra_args {
        cmd.arg(a);
    }
    // Gancho de QA/testes: COLMEIA_BROWSER_ARGS="--flag1 --flag2" (ex.: abrir fora da tela).
    if let Ok(extra) = std::env::var("COLMEIA_BROWSER_ARGS") {
        for a in extra.split_whitespace() {
            cmd.arg(a);
        }
    }

    if o.mode == Mode::Normal {
        if let Some(url) = o.start_url.filter(|u| !u.is_empty()) {
            cmd.arg(url);
        }
    }

    cmd.spawn().map_err(|e| e.to_string())
}
