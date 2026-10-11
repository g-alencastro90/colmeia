//! User-Agent e Client Hints coerentes com o navegador REAL instalado.
//!
//! O fingerprint do perfil escolhe o sistema operacional; a versao do navegador
//! vem sempre do navegador que esta de fato rodando, para nao anunciar um Chrome
//! que nao existe (versao antiga no UA + recursos modernos = incoerencia).

use crate::profile::Fingerprint;
use serde_json::{json, Value};
use std::path::Path;

/// Navegador real: versao completa, versao principal e se e o Edge.
#[derive(Clone, Debug, PartialEq)]
pub struct Browser {
    pub full: String,
    pub major: u32,
    pub edge: bool,
}

/// Interpreta o `product` de `Browser.getVersion` ("Chrome/142.0.7444.162",
/// "Edg/155.0.4283.45", "HeadlessChrome/...").
pub fn parse_product(product: &str) -> Option<Browser> {
    let (name, full) = product.split_once('/')?;
    let major: u32 = full.split('.').next()?.parse().ok()?;
    Some(Browser {
        full: full.to_string(),
        major,
        edge: name.starts_with("Edg"),
    })
}

/// Versao do navegador instalado, lida do nome da pasta `...\Application\142.0.7444.162`.
pub fn installed_version(browser_exe: &Path) -> Option<Browser> {
    let dir = browser_exe.parent()?;
    let mut best: Option<(Vec<u32>, String)> = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let parts: Vec<u32> = name.split('.').filter_map(|p| p.parse().ok()).collect();
        if parts.len() == 4 && name.split('.').count() == 4 && e.path().is_dir() {
            if best.as_ref().map_or(true, |(b, _)| &parts > b) {
                best = Some((parts, name));
            }
        }
    }
    let (parts, full) = best?;
    let exe = browser_exe.file_name()?.to_string_lossy().to_lowercase();
    Some(Browser { full, major: parts[0], edge: exe.contains("msedge") })
}

/// User-Agent no formato "reduzido" que o Chrome real usa (versao `N.0.0.0`).
pub fn ua_string(os: &str, b: &Browser) -> String {
    let platform = match os {
        "macos" => "Macintosh; Intel Mac OS X 10_15_7",
        "linux" => "X11; Linux x86_64",
        _ => "Windows NT 10.0; Win64; x64",
    };
    let mut ua = format!(
        "Mozilla/5.0 ({platform}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{}.0.0.0 Safari/537.36",
        b.major
    );
    if b.edge {
        ua.push_str(&format!(" Edg/{}.0.0.0", b.major));
    }
    ua
}

/// Lista de marcas igual a do Chromium: a marca "GREASE" e a ordem dependem da
/// versao principal (components/embedder_support/user_agent_utils.cc).
pub fn brands(major: u32, edge: bool) -> Vec<(String, String)> {
    const CHARS: [&str; 11] = [" ", "(", ":", "-", ".", "/", ")", ";", "=", "?", "_"];
    const VERS: [&str; 3] = ["8", "99", "24"];
    const ORDERS: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];
    let seed = major as usize;
    let grease = (
        format!("Not{}A{}Brand", CHARS[seed % CHARS.len()], CHARS[(seed + 1) % CHARS.len()]),
        VERS[seed % VERS.len()].to_string(),
    );
    let order = ORDERS[seed % ORDERS.len()];
    let mut list = vec![(String::new(), String::new()); 3];
    list[order[0]] = grease;
    list[order[1]] = ("Chromium".into(), major.to_string());
    let vendor = if edge { "Microsoft Edge" } else { "Google Chrome" };
    list[order[2]] = (vendor.into(), major.to_string());
    list
}

/// `userAgentMetadata` do CDP (`Emulation.setUserAgentOverride`).
pub fn metadata(fp: &Fingerprint, b: &Browser) -> Value {
    let list = brands(b.major, b.edge);
    let to_json = |full: bool| -> Vec<Value> {
        list.iter()
            .map(|(brand, v)| {
                let version = if !full {
                    v.clone()
                } else if brand.contains("Brand") {
                    format!("{v}.0.0.0")
                } else {
                    b.full.clone()
                };
                json!({ "brand": brand, "version": version })
            })
            .collect()
    };
    let (platform_version, arch) = match fp.os.as_str() {
        "macos" => ("14.5.0", if fp.webgl_renderer.contains("Apple M") { "arm" } else { "x86" }),
        "linux" => ("6.5.0", "x86"),
        _ => ("15.0.0", "x86"),
    };
    json!({
        "brands": to_json(false),
        "fullVersionList": to_json(true),
        "platform": fp.ua_platform,
        "platformVersion": platform_version,
        "architecture": arch,
        "model": "",
        "mobile": false,
        "bitness": "64",
        "wow64": false
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(v: &[(String, String)]) -> Vec<String> {
        v.iter().map(|(b, v)| format!("{b} {v}")).collect()
    }

    #[test]
    fn marcas_batem_com_o_chrome_142_real() {
        // medido no Chrome 142.0.7444.162 desta maquina (navigator.userAgentData.brands)
        assert_eq!(
            names(&brands(142, false)),
            ["Chromium 142", "Google Chrome 142", "Not_A Brand 99"]
        );
    }

    #[test]
    fn edge_troca_a_marca_e_o_user_agent() {
        let l = brands(155, true);
        assert!(l.iter().any(|(b, _)| b == "Microsoft Edge"));
        assert!(l.iter().all(|(b, _)| b != "Google Chrome"));
        let b = parse_product("Edg/155.0.4283.45").unwrap();
        assert!(b.edge && b.major == 155);
        assert!(ua_string("windows", &b).ends_with("Edg/155.0.0.0"));
    }

    #[test]
    fn interpreta_o_produto_e_monta_o_ua_por_so() {
        let b = parse_product("Chrome/142.0.7444.162").unwrap();
        assert_eq!(b, Browser { full: "142.0.7444.162".into(), major: 142, edge: false });
        assert!(ua_string("macos", &b).contains("Macintosh; Intel Mac OS X 10_15_7"));
        assert!(ua_string("macos", &b).contains("Chrome/142.0.0.0"));
        assert!(ua_string("linux", &b).contains("X11; Linux x86_64"));
        assert!(ua_string("windows", &b).contains("Windows NT 10.0; Win64; x64"));
        assert!(parse_product("sem-barra").is_none());
    }
}
