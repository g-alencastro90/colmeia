use crate::profile::Fingerprint;
use rand::seq::SliceRandom;
use rand::Rng;

const CHROME_FULL: &str = "131.0.6778.86";

pub fn generate(os_in: &str) -> Fingerprint {
    let mut rng = rand::thread_rng();
    let os = match os_in {
        "macos" | "mac" => "macos",
        "linux" => "linux",
        _ => "windows",
    };

    let platform: &str;
    let ua_platform: &str;
    let ua: String;
    let fonts: Vec<&str>;
    let gpus: Vec<(&str, &str)>;
    let resolutions: Vec<(u32, u32)>;
    let dpr: f32;

    match os {
        "macos" => {
            platform = "MacIntel";
            ua_platform = "macOS";
            ua = format!(
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{} Safari/537.36",
                CHROME_FULL
            );
            fonts = vec![
                "Helvetica Neue", "Helvetica", "Arial", "Times", "Courier", "Menlo",
                "Monaco", "Geneva", "Lucida Grande", "San Francisco", "Apple Color Emoji",
            ];
            gpus = vec![
                ("Google Inc. (Apple)", "ANGLE (Apple, ANGLE Metal Renderer: Apple M1, Unspecified Version)"),
                ("Google Inc. (Apple)", "ANGLE (Apple, ANGLE Metal Renderer: Apple M2, Unspecified Version)"),
                ("Google Inc. (Intel Inc.)", "ANGLE (Intel Inc., Intel(R) Iris(TM) Plus Graphics OpenGL Engine, OpenGL 4.1)"),
            ];
            resolutions = vec![(2560, 1600), (1680, 1050), (1440, 900), (1512, 982)];
            dpr = 2.0;
        }
        "linux" => {
            platform = "Linux x86_64";
            ua_platform = "Linux";
            ua = format!(
                "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{} Safari/537.36",
                CHROME_FULL
            );
            fonts = vec![
                "DejaVu Sans", "DejaVu Serif", "Liberation Sans", "Liberation Mono",
                "Ubuntu", "Noto Sans", "FreeSans", "Cantarell",
            ];
            gpus = vec![
                ("Google Inc. (Intel)", "ANGLE (Intel, Mesa Intel(R) UHD Graphics (CML GT2), OpenGL 4.6)"),
                ("Google Inc. (AMD)", "ANGLE (AMD, AMD Radeon Graphics (radeonsi), OpenGL 4.6)"),
            ];
            resolutions = vec![(1920, 1080), (1366, 768), (1600, 900)];
            dpr = 1.0;
        }
        _ => {
            platform = "Win32";
            ua_platform = "Windows";
            ua = format!(
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{} Safari/537.36",
                CHROME_FULL
            );
            fonts = vec![
                "Arial", "Calibri", "Cambria", "Consolas", "Segoe UI", "Tahoma",
                "Times New Roman", "Verdana", "Georgia", "Trebuchet MS", "Courier New", "Segoe UI Emoji",
            ];
            gpus = vec![
                ("Google Inc. (NVIDIA)", "ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 Direct3D11 vs_5_0 ps_5_0, D3D11)"),
                ("Google Inc. (Intel)", "ANGLE (Intel, Intel(R) UHD Graphics 630 Direct3D11 vs_5_0 ps_5_0, D3D11)"),
                ("Google Inc. (AMD)", "ANGLE (AMD, AMD Radeon RX 6600 Direct3D11 vs_5_0 ps_5_0, D3D11)"),
            ];
            resolutions = vec![(1920, 1080), (1536, 864), (1366, 768), (2560, 1440)];
            dpr = 1.0;
        }
    }

    let (gpu_vendor, gpu_renderer) = *gpus.choose(&mut rng).unwrap();
    let (sw, sh) = *resolutions.choose(&mut rng).unwrap();
    let hc = *[4u32, 8, 12, 16].choose(&mut rng).unwrap();
    let dm = *[4u32, 8, 16].choose(&mut rng).unwrap();

    Fingerprint {
        os: os.to_string(),
        user_agent: ua,
        platform: platform.to_string(),
        ua_platform: ua_platform.to_string(),
        ua_full_version: CHROME_FULL.to_string(),
        languages: vec!["pt-BR".to_string(), "pt".to_string()],
        locale: "pt-BR".to_string(),
        timezone: "America/Sao_Paulo".to_string(),
        screen_w: sw,
        screen_h: sh,
        pixel_ratio: dpr,
        hardware_concurrency: hc,
        device_memory: dm,
        webgl_vendor: gpu_vendor.to_string(),
        webgl_renderer: gpu_renderer.to_string(),
        fonts: fonts.iter().map(|s| s.to_string()).collect(),
        canvas_noise_seed: rng.gen::<u64>(),
    }
}
