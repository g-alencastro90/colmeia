import type { Fingerprint, OsKind, Profile, ProxyKind } from "./types";

export const CREEPJS = "https://abrahamjuliot.github.io/creepjs/";

export const OS_OPTIONS: { id: OsKind; label: string }[] = [
  { id: "windows", label: "Windows" },
  { id: "macos", label: "macOS" },
  { id: "linux", label: "Linux" },
];

export const OS_LABEL: Record<OsKind, string> = {
  windows: "Windows",
  macos: "macOS",
  linux: "Linux",
};

export const PROXY_OPTIONS: { id: ProxyKind; label: string }[] = [
  { id: "none", label: "Nenhum" },
  { id: "http", label: "HTTP" },
  { id: "socks5", label: "SOCKS5" },
];

export type StatusTone = "none" | "ok" | "info" | "bad";

export const STATUS_OPTIONS: { key: string; label: string; tone: StatusTone }[] = [
  { key: "", label: "Sem status", tone: "none" },
  { key: "ready", label: "Ready", tone: "ok" },
  { key: "testing", label: "Em teste", tone: "info" },
  { key: "blocked", label: "Bloqueado", tone: "bad" },
];

export function statusOf(key: string) {
  return STATUS_OPTIONS.find((s) => s.key === key) ?? STATUS_OPTIONS[0];
}

export function newProfile(fp: Fingerprint): Profile {
  return {
    id: "",
    name: "",
    notes: "",
    status: "",
    tags: [],
    proxy: { kind: "none", host: "", port: 0, username: "", password: "" },
    fingerprint: fp,
    created_at: "",
  };
}

export function proxyLabel(p: Profile): string {
  if (p.proxy.kind === "none" || !p.proxy.host) return "";
  const scheme = p.proxy.kind === "socks5" ? "socks5" : "http";
  return `${scheme}://${p.proxy.host}${p.proxy.port ? ":" + p.proxy.port : ""}`;
}

export function parseTags(text: string): string[] {
  const out: string[] = [];
  for (const raw of text.split(",")) {
    const t = raw.trim();
    if (t && !out.includes(t)) out.push(t);
  }
  return out;
}

/** `q` já vem em minúsculas. */
export function matches(p: Profile, q: string): boolean {
  const hay = [
    p.name,
    p.notes,
    p.tags.join(" "),
    proxyLabel(p),
    OS_LABEL[p.fingerprint.os],
    statusOf(p.status).label,
  ]
    .join(" ")
    .toLowerCase();
  return hay.includes(q);
}

export function readLS(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

export function writeLS(key: string, value: string | null) {
  try {
    if (value === null) localStorage.removeItem(key);
    else localStorage.setItem(key, value);
  } catch {
    /* sem armazenamento: segue sem persistir */
  }
}
