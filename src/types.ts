export type ProxyKind = "none" | "http" | "socks5";

export type Proxy = {
  kind: ProxyKind;
  host: string;
  port: number;
  username: string;
  password: string;
};

export type OsKind = "windows" | "macos" | "linux";

export type Fingerprint = {
  os: OsKind;
  user_agent: string;
  platform: string;
  ua_platform: string;
  ua_full_version: string;
  languages: string[];
  locale: string;
  timezone: string;
  screen_w: number;
  screen_h: number;
  pixel_ratio: number;
  hardware_concurrency: number;
  device_memory: number;
  webgl_vendor: string;
  webgl_renderer: string;
  fonts: string[];
  canvas_noise_seed: number;
};

export type Profile = {
  id: string;
  name: string;
  notes: string;
  /** "" (sem status) | "ready" | "testing" | "blocked" */
  status: string;
  tags: string[];
  proxy: Proxy;
  fingerprint: Fingerprint;
  created_at: string;
};
