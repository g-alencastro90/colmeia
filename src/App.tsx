import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import pkg from "../package.json";
import type { Fingerprint, OsKind, Profile } from "./types";
import { Rail } from "./components/Rail";
import { ProfilesView } from "./views/ProfilesView";
import { EditorView } from "./views/EditorView";
import { OS_LABEL, newProfile, readLS, writeLS } from "./lib";

type Theme = "dark" | "light";

function plural(n: number, one: string, many: string) {
  return `${n} ${n === 1 ? one : many}`;
}

function sameSet(a: Set<string>, b: string[]) {
  return a.size === b.length && b.every((id) => a.has(id));
}

export default function App() {
  const [profiles, setProfiles] = useState<Profile[]>([]);
  const [running, setRunning] = useState<Set<string>>(new Set());
  const [editing, setEditing] = useState<Profile | null>(null);
  const [status, setStatus] = useState("Pronto");

  const [railOpen, setRailOpen] = useState(() => readLS("colmeia-rail") === "1");
  const [quickOs, setQuickOs] = useState<OsKind>(() => {
    const v = readLS("colmeia-quick-os");
    return v === "macos" || v === "linux" ? v : "windows";
  });
  const [theme, setTheme] = useState<Theme | null>(() => {
    const v = readLS("colmeia-theme");
    return v === "dark" || v === "light" ? v : null; // null = segue o sistema
  });
  const [systemDark, setSystemDark] = useState(() => window.matchMedia("(prefers-color-scheme: dark)").matches);

  const dark = theme ? theme === "dark" : systemDark;

  useEffect(() => {
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const on = (e: MediaQueryListEvent) => setSystemDark(e.matches);
    mq.addEventListener("change", on);
    return () => mq.removeEventListener("change", on);
  }, []);

  useEffect(() => {
    if (theme) document.documentElement.dataset.theme = theme;
    else delete document.documentElement.dataset.theme;
  }, [theme]);

  const refresh = useCallback(async () => {
    try {
      setProfiles(await invoke<Profile[]>("list_profiles"));
    } catch (e) {
      setStatus("Erro ao carregar os perfis: " + String(e));
    }
  }, []);

  const pollRunning = useCallback(async () => {
    try {
      const ids = await invoke<string[]>("running_profiles");
      setRunning((prev) => (sameSet(prev, ids) ? prev : new Set(ids)));
    } catch {
      /* backend indisponível: mantém o último estado */
    }
  }, []);

  useEffect(() => {
    refresh();
    pollRunning();
    const t = window.setInterval(pollRunning, 1500);
    return () => window.clearInterval(t);
  }, [refresh, pollRunning]);

  function toggleRail() {
    setRailOpen((open) => {
      writeLS("colmeia-rail", open ? "0" : "1");
      return !open;
    });
  }

  function toggleTheme() {
    const next: Theme = dark ? "light" : "dark";
    setTheme(next);
    writeLS("colmeia-theme", next);
  }

  async function launch(id: string, url?: string) {
    try {
      await invoke<number>("launch_profile", { id, url: url ?? null });
      setStatus(url ? "Teste aberto no navegador do perfil" : "Navegador aberto");
      await pollRunning();
    } catch (e) {
      setStatus("Erro ao abrir: " + String(e));
    }
  }

  async function stop(id: string) {
    try {
      await invoke("stop_profile", { id });
      setStatus("Navegador fechado (abas salvas para a próxima abertura)");
      await pollRunning();
    } catch (e) {
      setStatus("Erro ao encerrar: " + String(e));
    }
  }

  async function persist(profile: Profile): Promise<Profile> {
    return invoke<Profile>("save_profile", { profile });
  }

  async function save(profile: Profile, andLaunch: boolean) {
    try {
      const saved = await persist(profile);
      await refresh();
      setEditing(null);
      setStatus("Perfil salvo");
      if (andLaunch) await launch(saved.id);
    } catch (e) {
      setStatus("Erro ao salvar: " + String(e));
    }
  }

  async function patch(p: Profile, changes: Partial<Profile>) {
    try {
      await persist({ ...p, ...changes });
      await refresh();
    } catch (e) {
      setStatus("Erro ao salvar: " + String(e));
    }
  }

  async function remove(ids: string[]) {
    try {
      for (const id of ids) await invoke("delete_profile", { id });
      await refresh();
      await pollRunning();
      setStatus(ids.length === 1 ? "Perfil excluído" : `${ids.length} perfis excluídos`);
    } catch (e) {
      setStatus("Erro ao excluir: " + String(e));
    }
  }

  async function duplicate(p: Profile) {
    try {
      await persist({
        ...p,
        id: "",
        created_at: "",
        name: `${p.name || "Sem nome"} (cópia)`,
        // semente nova: a cópia não compartilha o hash de canvas do original
        fingerprint: { ...p.fingerprint, canvas_noise_seed: Math.floor(Math.random() * 2 ** 32) },
      });
      await refresh();
      setStatus("Perfil duplicado");
    } catch (e) {
      setStatus("Erro ao duplicar: " + String(e));
    }
  }

  async function quick(os: OsKind) {
    setQuickOs(os);
    writeLS("colmeia-quick-os", os);
    try {
      const fp = await invoke<Fingerprint>("generate_fingerprint", { os });
      const hora = new Date().toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" });
      const saved = await persist({
        ...newProfile(fp),
        name: `Rápido ${OS_LABEL[os]} ${hora}`,
        tags: ["rápido"],
      });
      await refresh();
      await launch(saved.id);
    } catch (e) {
      setStatus("Erro ao criar o perfil rápido: " + String(e));
    }
  }

  async function startNew() {
    try {
      const fp = await invoke<Fingerprint>("generate_fingerprint", { os: "windows" });
      setEditing(newProfile(fp));
    } catch (e) {
      setStatus("Erro: " + String(e));
    }
  }

  async function openFolder(id: string) {
    try {
      await invoke("open_profile_folder", { id });
    } catch (e) {
      setStatus("Erro ao abrir a pasta: " + String(e));
    }
  }

  return (
    <div className={"shell" + (railOpen ? " rail-open" : "")}>
      <Rail open={railOpen} dark={dark} onToggleTheme={toggleTheme} />

      <div className="content">
        {editing ? (
          <EditorView
            key={editing.id || "novo"}
            initial={editing}
            railOpen={railOpen}
            onToggleRail={toggleRail}
            onBack={() => setEditing(null)}
            onSave={save}
          />
        ) : (
          <ProfilesView
            profiles={profiles}
            running={running}
            railOpen={railOpen}
            onToggleRail={toggleRail}
            quickOs={quickOs}
            onQuick={quick}
            onCreate={startNew}
            onEdit={setEditing}
            onLaunch={launch}
            onStop={stop}
            onDelete={remove}
            onDuplicate={duplicate}
            onFolder={openFolder}
            onPatch={patch}
            onRefresh={() => {
              refresh();
              pollRunning();
            }}
          />
        )}

        <div className="statusbar">
          <span>{status}</span>
          <span>
            {plural(profiles.length, "perfil", "perfis")} · {running.size} em execução · v{pkg.version}
          </span>
        </div>
      </div>
    </div>
  );
}
