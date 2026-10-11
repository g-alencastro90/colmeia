import { useState } from "react";
import type { ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Fingerprint, OsKind, Profile, ProxyKind } from "../types";
import { TopBar } from "../components/TopBar";
import { OS_OPTIONS, PROXY_OPTIONS, STATUS_OPTIONS, parseTags } from "../lib";

type Props = {
  initial: Profile;
  railOpen: boolean;
  onToggleRail: () => void;
  onBack: () => void;
  onSave: (profile: Profile, launch: boolean) => void;
};

export function EditorView({ initial, railOpen, onToggleRail, onBack, onSave }: Props) {
  const [draft, setDraft] = useState<Profile>(initial);
  const [tagsText, setTagsText] = useState(initial.tags.join(", "));
  const [error, setError] = useState("");
  const isNew = !initial.id;
  const fp = draft.fingerprint;

  async function regen(os: OsKind) {
    const next = await invoke<Fingerprint>("generate_fingerprint", { os });
    setDraft((d) => ({ ...d, fingerprint: next }));
  }

  function setProxy(patch: Partial<Profile["proxy"]>) {
    setDraft((d) => ({ ...d, proxy: { ...d.proxy, ...patch } }));
  }

  function submit(launch: boolean) {
    if (!draft.name.trim()) {
      setError("Dê um nome ao perfil.");
      return;
    }
    onSave({ ...draft, name: draft.name.trim(), tags: parseTags(tagsText) }, launch);
  }

  return (
    <>
      <TopBar
        title={isNew ? "Novo perfil" : `Editar · ${initial.name || "Sem nome"}`}
        railOpen={railOpen}
        onToggleRail={onToggleRail}
        onBack={onBack}
      >
        <button className="btn ghost" onClick={onBack}>
          Cancelar
        </button>
        <button className="btn outline" onClick={() => submit(true)}>
          Salvar e iniciar
        </button>
        <button className="btn primary" onClick={() => submit(false)}>
          Salvar
        </button>
      </TopBar>

      <div className="page">
        <div className="editor">
          <Section title="Geral" hint="Identificação e organização na lista.">
            <div className="fields">
              <Field label="Nome">
                <input
                  autoFocus={isNew}
                  value={draft.name}
                  className={error ? "invalid" : ""}
                  onChange={(e) => {
                    setError("");
                    setDraft({ ...draft, name: e.target.value });
                  }}
                  onKeyDown={(e) => e.key === "Enter" && submit(false)}
                />
                {error && <span className="field-error">{error}</span>}
              </Field>
              <div className="pair">
                <Field label="Status">
                  <select value={draft.status} onChange={(e) => setDraft({ ...draft, status: e.target.value })}>
                    {STATUS_OPTIONS.map((s) => (
                      <option key={s.key} value={s.key}>
                        {s.label}
                      </option>
                    ))}
                  </select>
                </Field>
                <Field label="Tags (separadas por vírgula)">
                  <input value={tagsText} onChange={(e) => setTagsText(e.target.value)} />
                </Field>
              </div>
              <Field label="Notas">
                <textarea
                  rows={3}
                  value={draft.notes}
                  placeholder="Para que serve este perfil, qual teste de QA…"
                  onChange={(e) => setDraft({ ...draft, notes: e.target.value })}
                />
              </Field>
            </div>
          </Section>

          <Section title="Sistema" hint="Define o pacote coerente de UA, fontes, GPU e tela.">
            <div className="inline">
              <Segmented label="Sistema operacional" value={fp.os} options={OS_OPTIONS} onChange={regen} />
              <button className="btn quiet sm" onClick={() => regen(fp.os)}>
                Gerar novamente
              </button>
            </div>
          </Section>

          <Section title="Rede" hint="Proxy aplicado somente a este perfil.">
            <Segmented
              label="Tipo de proxy"
              value={draft.proxy.kind}
              options={PROXY_OPTIONS}
              onChange={(kind: ProxyKind) => setProxy({ kind })}
            />

            {draft.proxy.kind !== "none" && (
              <div className="fields top">
                <div className="pair">
                  <Field label="Host">
                    <input value={draft.proxy.host} onChange={(e) => setProxy({ host: e.target.value })} />
                  </Field>
                  <Field label="Porta">
                    <input
                      inputMode="numeric"
                      value={draft.proxy.port || ""}
                      onChange={(e) => setProxy({ port: Number(e.target.value.replace(/\D/g, "")) || 0 })}
                    />
                  </Field>
                </div>

                <div className="pair">
                  <Field label="Usuário">
                    <input value={draft.proxy.username} onChange={(e) => setProxy({ username: e.target.value })} />
                  </Field>
                  <Field label="Senha">
                    <input
                      type="password"
                      value={draft.proxy.password}
                      onChange={(e) => setProxy({ password: e.target.value })}
                    />
                  </Field>
                </div>
                <p className="note">
                  Com usuário e senha (HTTP ou SOCKS5), o Colmeia autentica por um proxy local e todo o tráfego do
                  perfil passa por ele. O WebRTC também é impedido de revelar o IP real.
                </p>
              </div>
            )}
          </Section>

          <Section title="Fingerprint" hint="Aplicados antes de qualquer script da página, enquanto o Colmeia está aberto. A versão do navegador acompanha a instalada.">
            <dl className="kv">
              <Row k="User-Agent" v={fp.user_agent} />
              <Row k="Platform" v={fp.platform} />
              <Row k="Client Hints" v={`${fp.ua_platform} · ${fp.ua_full_version}`} />
              <Row k="Idioma" v={`${fp.languages.join(", ")} · ${fp.locale}`} />
              <Row k="Timezone" v={fp.timezone} />
              <Row k="Tela" v={`${fp.screen_w} × ${fp.screen_h} @ ${fp.pixel_ratio}x`} />
              <Row k="CPU · RAM" v={`${fp.hardware_concurrency} núcleos · ${fp.device_memory} GB`} />
              <Row k="WebGL vendor" v={fp.webgl_vendor} />
              <Row k="WebGL renderer" v={fp.webgl_renderer} />
              <Row k="Canvas seed" v={String(fp.canvas_noise_seed)} />
              <Row k={`Fontes (${fp.fonts.length})`} v={fp.fonts.join(", ")} />
            </dl>
          </Section>
        </div>
      </div>
    </>
  );
}

function Section({ title, hint, children }: { title: string; hint?: string; children: ReactNode }) {
  return (
    <section className="sec">
      <div className="sec-label">
        <h3>{title}</h3>
        {hint && <p>{hint}</p>}
      </div>
      <div className="sec-body">{children}</div>
    </section>
  );
}

function Segmented<T extends string>({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: T;
  options: { id: T; label: string }[];
  onChange: (v: T) => void;
}) {
  return (
    <div className="seg" role="radiogroup" aria-label={label}>
      {options.map((o) => (
        <button
          key={o.id}
          type="button"
          role="radio"
          aria-checked={value === o.id}
          className={value === o.id ? "on" : ""}
          onClick={() => onChange(o.id)}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <label className="field">
      <span>{label}</span>
      {children}
    </label>
  );
}

function Row({ k, v }: { k: string; v: string }) {
  return (
    <div>
      <dt>{k}</dt>
      <dd>{v}</dd>
    </div>
  );
}
