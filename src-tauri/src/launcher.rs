use crate::profile::Profile;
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

/// Monta a extensao MV3 do perfil e abre o navegador isolado.
///
/// `forward` = o perfil ja esta aberto e so queremos entregar uma URL a
/// instancia existente; nesse caso nao pedimos restauracao de sessao.
pub fn launch(
    base: &Path,
    profile: &Profile,
    browser: Option<String>,
    start_url: Option<String>,
    forward: bool,
) -> Result<Child, String> {
    launch_with_args(base, profile, browser, start_url, forward, &[])
}

pub fn launch_with_args(
    base: &Path,
    profile: &Profile,
    browser: Option<String>,
    start_url: Option<String>,
    forward: bool,
    extra_args: &[String],
) -> Result<Child, String> {
    let browser_path = browser
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .or_else(find_browser)
        .ok_or_else(|| "Chrome/Edge nao encontrado no sistema.".to_string())?;

    let profile_dir = base.join("profiles").join(&profile.id);
    let user_data = user_data_dir(base, &profile.id);
    let ext_dir = profile_dir.join("ext");
    // Sem Preferences = primeiro uso deste perfil.
    let first_run = !user_data.join("Default").join("Preferences").exists();
    fs::create_dir_all(&user_data).map_err(|e| e.to_string())?;
    fs::create_dir_all(&ext_dir).map_err(|e| e.to_string())?;
    write_extension(&ext_dir, profile).map_err(|e| e.to_string())?;

    let fp = &profile.fingerprint;
    let mut cmd = Command::new(&browser_path);
    cmd.arg(format!("--user-data-dir={}", user_data.display()));
    cmd.arg(format!("--load-extension={}", ext_dir.display()));
    cmd.arg(format!("--disable-extensions-except={}", ext_dir.display()));
    cmd.arg("--no-first-run");
    cmd.arg("--no-default-browser-check");
    cmd.arg("--disable-features=Translate");
    cmd.arg(format!("--lang={}", fp.locale));

    // Tamanho fixo so na primeira abertura: depois o proprio navegador devolve
    // a janela ao tamanho/posicao em que foi deixada.
    if first_run {
        cmd.arg("--window-size=1280,800");
    }

    // Retoma abas e janelas da ultima vez, seja o navegador fechado, parado
    // pelo app, encerrado a forca ou o PC reiniciado. O segundo argumento
    // evita que o aviso "o Chrome nao foi fechado corretamente" bloqueie a
    // restauracao automatica depois de um encerramento abrupto.
    if !forward {
        cmd.arg("--restore-last-session");
        cmd.arg("--hide-crash-restore-bubble");
    }

    for a in extra_args {
        cmd.arg(a);
    }

    // Timezone nativo via variavel de ambiente (Chrome/ICU respeita TZ).
    if !fp.timezone.is_empty() {
        cmd.env("TZ", &fp.timezone);
    }

    // Proxy por perfil.
    if profile.proxy.kind != "none" && !profile.proxy.host.is_empty() {
        let scheme = if profile.proxy.kind == "socks5" { "socks5" } else { "http" };
        cmd.arg(format!(
            "--proxy-server={}://{}:{}",
            scheme, profile.proxy.host, profile.proxy.port
        ));
    }

    if let Some(url) = start_url {
        if !url.is_empty() {
            cmd.arg(url);
        }
    }

    cmd.spawn().map_err(|e| e.to_string())
}

fn write_extension(ext_dir: &Path, profile: &Profile) -> std::io::Result<()> {
    let fp_json = serde_json::to_string(&profile.fingerprint).unwrap_or_else(|_| "{}".into());
    let proxy_json = serde_json::to_string(&profile.proxy).unwrap_or_else(|_| "{}".into());

    fs::write(ext_dir.join("manifest.json"), MANIFEST)?;
    fs::write(ext_dir.join("fp.js"), FP_JS.replace("__FP_JSON__", &fp_json))?;
    fs::write(ext_dir.join("bg.js"), BG_JS.replace("__PROXY_JSON__", &proxy_json))?;
    Ok(())
}

const MANIFEST: &str = r#"{
  "manifest_version": 3,
  "name": "dolphi-fp",
  "version": "1.0.0",
  "permissions": ["webRequest", "webRequestAuthProvider"],
  "host_permissions": ["<all_urls>"],
  "background": { "service_worker": "bg.js" },
  "content_scripts": [
    {
      "matches": ["<all_urls>"],
      "js": ["fp.js"],
      "run_at": "document_start",
      "world": "MAIN",
      "all_frames": true
    }
  ]
}
"#;

const FP_JS: &str = r#"
(() => {
  const FP = __FP_JSON__;
  const def = (obj, prop, value) => {
    try {
      Object.defineProperty(obj, prop, { get: () => value, configurable: true, enumerable: true });
    } catch (e) {}
  };

  // ---- navigator ----
  def(navigator, 'platform', FP.platform);
  def(navigator, 'userAgent', FP.user_agent);
  def(navigator, 'appVersion', FP.user_agent.replace(/^Mozilla\//, ''));
  def(navigator, 'hardwareConcurrency', FP.hardware_concurrency);
  def(navigator, 'deviceMemory', FP.device_memory);
  def(navigator, 'languages', Object.freeze(FP.languages.slice()));
  def(navigator, 'language', FP.languages[0]);

  // ---- Client Hints (UA-CH) ----
  const major = (FP.user_agent.match(/Chrome\/(\d+)/) || [null, '131'])[1];
  const brands = [
    { brand: 'Not_A Brand', version: '24' },
    { brand: 'Chromium', version: major },
    { brand: 'Google Chrome', version: major }
  ];
  const archMap = { windows: 'x86', linux: 'x86', macos: 'arm' };
  const pvMap = { windows: '15.0.0', macos: '14.5.0', linux: '' };
  const uaData = {
    brands: brands,
    mobile: false,
    platform: FP.ua_platform,
    getHighEntropyValues: function () {
      return Promise.resolve({
        architecture: archMap[FP.os] || 'x86',
        bitness: '64',
        brands: brands,
        fullVersionList: brands.map((b) => ({
          brand: b.brand,
          version: b.brand.indexOf('Brand') >= 0 ? '24.0.0.0' : FP.ua_full_version
        })),
        mobile: false,
        model: '',
        platform: FP.ua_platform,
        platformVersion: pvMap[FP.os] || '',
        uaFullVersion: FP.ua_full_version,
        wow64: false
      });
    },
    toJSON: function () {
      return { brands: brands, mobile: false, platform: FP.ua_platform };
    }
  };
  def(navigator, 'userAgentData', uaData);

  // ---- screen ----
  def(screen, 'width', FP.screen_w);
  def(screen, 'height', FP.screen_h);
  def(screen, 'availWidth', FP.screen_w);
  def(screen, 'availHeight', FP.screen_h - 40);
  def(screen, 'colorDepth', 24);
  def(screen, 'pixelDepth', 24);
  try {
    Object.defineProperty(window, 'devicePixelRatio', { get: () => FP.pixel_ratio, configurable: true });
  } catch (e) {}

  // ---- WebGL unmasked vendor/renderer ----
  const patchGL = (proto) => {
    if (!proto) return;
    const orig = proto.getParameter;
    proto.getParameter = function (p) {
      if (p === 37445) return FP.webgl_vendor;
      if (p === 37446) return FP.webgl_renderer;
      return orig.call(this, p);
    };
  };
  patchGL(window.WebGLRenderingContext && WebGLRenderingContext.prototype);
  patchGL(window.WebGL2RenderingContext && WebGL2RenderingContext.prototype);

  // ---- Canvas noise deterministico por seed ----
  const seed = (FP.canvas_noise_seed >>> 0) || 1;
  const noisify = (canvas) => {
    try {
      const ctx = canvas.getContext('2d');
      if (!ctx) return;
      const w = canvas.width, h = canvas.height;
      if (!w || !h) return;
      let s = seed;
      const rnd = () => { s = (s * 1664525 + 1013904223) >>> 0; return s / 4294967296; };
      const img = ctx.getImageData(0, 0, w, h);
      const d = img.data;
      for (let i = 0; i < d.length; i += 4) {
        if (rnd() < 0.003) { d[i] = d[i] ^ 1; }
      }
      ctx.putImageData(img, 0, 0);
    } catch (e) {}
  };
  const origToDataURL = HTMLCanvasElement.prototype.toDataURL;
  HTMLCanvasElement.prototype.toDataURL = function () {
    noisify(this);
    return origToDataURL.apply(this, arguments);
  };
  const origToBlob = HTMLCanvasElement.prototype.toBlob;
  if (origToBlob) {
    HTMLCanvasElement.prototype.toBlob = function () {
      noisify(this);
      return origToBlob.apply(this, arguments);
    };
  }
})();
"#;

const BG_JS: &str = r#"
const PROXY = __PROXY_JSON__;
if (PROXY && PROXY.kind && PROXY.kind !== 'none' && PROXY.username) {
  try {
    chrome.webRequest.onAuthRequired.addListener(
      function (details, callback) {
        callback({ authCredentials: { username: PROXY.username, password: PROXY.password } });
      },
      { urls: ['<all_urls>'] },
      ['asyncBlocking']
    );
  } catch (e) {}
}
"#;
