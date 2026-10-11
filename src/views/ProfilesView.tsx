import { useEffect, useMemo, useRef, useState } from "react";
import type { MouseEvent } from "react";
import type { OsKind, Profile } from "../types";
import { Icon, OsGlyph } from "../icons";
import { Menu } from "../components/Menu";
import type { MenuItem, MenuState } from "../components/Menu";
import { InlineEdit } from "../components/InlineEdit";
import { TopBar } from "../components/TopBar";
import { CREEPJS, OS_LABEL, OS_OPTIONS, STATUS_OPTIONS, matches, parseTags, proxyLabel, statusOf } from "../lib";

const PAGE_SIZES = [25, 50, 100];
const NO_TAGS = "__sem_tags__";

const TONE_COLOR: Record<string, string> = {
  none: "var(--faint)",
  ok: "var(--ok)",
  info: "var(--info)",
  bad: "var(--danger)",
};

type Props = {
  profiles: Profile[];
  running: Set<string>;
  /** Navegadores abertos com o fingerprint sendo aplicado. */
  protectedIds: Set<string>;
  /** Navegadores abertos que seguem sem proteção (aviso). */
  unprotected: Set<string>;
  railOpen: boolean;
  onToggleRail: () => void;
  quickOs: OsKind;
  onQuick: (os: OsKind) => void;
  onCreate: () => void;
  onEdit: (p: Profile) => void;
  onLaunch: (id: string, url?: string) => void;
  onStop: (id: string) => void;
  onDelete: (ids: string[]) => void;
  onDuplicate: (p: Profile) => void;
  onFolder: (id: string) => void;
  onPatch: (p: Profile, patch: Partial<Profile>) => void;
  onRefresh: () => void;
};

export function ProfilesView(props: Props) {
  const { profiles, running } = props;

  const [query, setQuery] = useState("");
  const [osFilter, setOsFilter] = useState<"all" | OsKind>("all");
  const [tagFilter, setTagFilter] = useState<string | null>(null);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [pageSize, setPageSize] = useState(100);
  const [page, setPage] = useState(1);
  const [menu, setMenu] = useState<MenuState | null>(null);
  const [confirm, setConfirm] = useState<Profile[] | null>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const allRef = useRef<HTMLInputElement>(null);

  const allTags = useMemo(() => {
    const set = new Set<string>();
    profiles.forEach((p) => p.tags.forEach((t) => set.add(t)));
    return [...set].sort((a, b) => a.localeCompare(b));
  }, [profiles]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return profiles.filter((p) => {
      if (osFilter !== "all" && p.fingerprint.os !== osFilter) return false;
      if (tagFilter === NO_TAGS && p.tags.length > 0) return false;
      if (tagFilter && tagFilter !== NO_TAGS && !p.tags.includes(tagFilter)) return false;
      return !q || matches(p, q);
    });
  }, [profiles, query, osFilter, tagFilter]);

  const pageCount = Math.max(1, Math.ceil(filtered.length / pageSize));
  const cur = Math.min(page, pageCount);
  const start = (cur - 1) * pageSize;
  const visible = filtered.slice(start, start + pageSize);

  useEffect(() => setPage(1), [query, osFilter, tagFilter, pageSize]);

  // descarta da seleção o que deixou de existir
  useEffect(() => {
    setSelected((prev) => {
      const ids = new Set(profiles.map((p) => p.id));
      const next = new Set([...prev].filter((id) => ids.has(id)));
      return next.size === prev.size ? prev : next;
    });
  }, [profiles]);

  // atalho "/" foca a busca
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null;
      if (e.key === "/" && !(t && /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName))) {
        e.preventDefault();
        searchRef.current?.focus();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const allVisibleSelected = visible.length > 0 && visible.every((p) => selected.has(p.id));
  const someSelected = visible.some((p) => selected.has(p.id));
  useEffect(() => {
    if (allRef.current) allRef.current.indeterminate = someSelected && !allVisibleSelected;
  }, [someSelected, allVisibleSelected]);

  function toggle(id: string) {
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  function toggleAll() {
    setSelected((prev) => {
      const next = new Set(prev);
      if (allVisibleSelected) visible.forEach((p) => next.delete(p.id));
      else visible.forEach((p) => next.add(p.id));
      return next;
    });
  }

  function openMenu(e: MouseEvent<HTMLElement>, items: MenuItem[], align: "start" | "end" = "start") {
    setMenu({ anchor: e.currentTarget.getBoundingClientRect(), items, align });
  }

  function rowMenu(p: Profile): MenuItem[] {
    return [
      { label: "Editar", icon: <Icon name="edit" size={16} />, onClick: () => props.onEdit(p) },
      { label: "Duplicar", icon: <Icon name="copy" size={16} />, onClick: () => props.onDuplicate(p) },
      {
        label: "Testar fingerprint",
        icon: <Icon name="shield" size={16} />,
        onClick: () => props.onLaunch(p.id, CREEPJS),
      },
      { label: "Abrir pasta do perfil", icon: <Icon name="folder" size={16} />, onClick: () => props.onFolder(p.id) },
      { divider: true },
      { label: "Excluir", icon: <Icon name="trash" size={16} />, danger: true, onClick: () => setConfirm([p]) },
    ];
  }

  function statusMenu(p: Profile): MenuItem[] {
    return STATUS_OPTIONS.map((s) => ({
      label: s.label,
      dot: TONE_COLOR[s.tone],
      checked: s.key === p.status,
      onClick: () => props.onPatch(p, { status: s.key }),
    }));
  }

  const selectedProfiles = profiles.filter((p) => selected.has(p.id));
  const end = Math.min(start + pageSize, filtered.length);

  return (
    <>
      <TopBar title="Todos os perfis" railOpen={props.railOpen} onToggleRail={props.onToggleRail}>
        <button className="btn primary" onClick={props.onCreate}>
          Criar perfil
        </button>

        <div className="split">
          <button className="btn outline" onClick={() => props.onQuick(props.quickOs)}>
            <OsGlyph os={props.quickOs} size={14} />
            Perfil rápido
          </button>
          <button
            className="btn outline caret"
            aria-label="Escolher o sistema do perfil rápido"
            onClick={(e) =>
              openMenu(
                e,
                OS_OPTIONS.map((o) => ({
                  label: o.label,
                  icon: <OsGlyph os={o.id} size={16} />,
                  checked: o.id === props.quickOs,
                  onClick: () => props.onQuick(o.id),
                })),
                "end",
              )
            }
          >
            <Icon name="chevD" size={14} />
          </button>
        </div>

        <button
          className={"ibtn" + (osFilter !== "all" ? " active" : "")}
          aria-label="Filtrar por sistema"
          title="Filtrar por sistema"
          onClick={(e) =>
            openMenu(
              e,
              [
                { label: "Todos os sistemas", checked: osFilter === "all", onClick: () => setOsFilter("all") },
                ...OS_OPTIONS.map((o) => ({
                  label: o.label,
                  icon: <OsGlyph os={o.id} size={16} />,
                  checked: osFilter === o.id,
                  onClick: () => setOsFilter(o.id),
                })),
              ],
              "end",
            )
          }
        >
          <Icon name="filter" />
        </button>
        <button className="ibtn" aria-label="Atualizar a lista" title="Atualizar a lista" onClick={props.onRefresh}>
          <Icon name="refresh" />
        </button>

        <label className="search">
          <Icon name="search" size={16} />
          <input
            ref={searchRef}
            value={query}
            placeholder="Pesquisar (pressione /)"
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                setQuery("");
                e.currentTarget.blur();
              }
            }}
          />
        </label>
      </TopBar>

      {selectedProfiles.length > 0 && (
        <div className="bulk">
          <strong>
            {selectedProfiles.length} {selectedProfiles.length === 1 ? "selecionado" : "selecionados"}
          </strong>
          <button className="btn ghost sm" onClick={() => selectedProfiles.forEach((p) => props.onLaunch(p.id))}>
            Iniciar
          </button>
          <button className="btn ghost sm" onClick={() => selectedProfiles.forEach((p) => props.onStop(p.id))}>
            Parar
          </button>
          <button className="btn ghost sm danger" onClick={() => setConfirm(selectedProfiles)}>
            Excluir
          </button>
          <div className="spacer" />
          <button className="btn quiet sm" onClick={() => setSelected(new Set())}>
            Limpar seleção
          </button>
        </div>
      )}

      <div className="table-wrap">
        <table className="grid">
          <colgroup>
            <col className="c-check" />
            <col className="c-os" />
            <col className="c-menu" />
            <col />
            <col className="c-act" />
            <col className="c-notes" />
            <col className="c-tags" />
            <col className="c-proxy" />
          </colgroup>
          <thead>
            <tr>
              <th>
                <input
                  ref={allRef}
                  type="checkbox"
                  aria-label="Selecionar todos"
                  checked={allVisibleSelected}
                  onChange={toggleAll}
                />
              </th>
              <th colSpan={3}>Nome</th>
              <th>Status</th>
              <th>Notas</th>
              <th>Tags</th>
              <th>Proxy</th>
            </tr>
          </thead>
          <tbody>
            {visible.map((p) => {
              const isRunning = running.has(p.id);
              const st = statusOf(p.status);
              const proxy = proxyLabel(p);
              return (
                <tr key={p.id} className={selected.has(p.id) ? "sel" : ""}>
                  <td>
                    <input
                      type="checkbox"
                      aria-label={`Selecionar ${p.name}`}
                      checked={selected.has(p.id)}
                      onChange={() => toggle(p.id)}
                    />
                  </td>
                  <td
                    className={
                      "os-cell" +
                      (props.protectedIds.has(p.id) ? " prot-ok" : props.unprotected.has(p.id) ? " prot-warn" : "")
                    }
                    title={
                      props.protectedIds.has(p.id)
                        ? "Fingerprint ativo neste navegador"
                        : props.unprotected.has(p.id)
                          ? "Sem proteção: o fingerprint não está sendo aplicado a este navegador. Pare e inicie o perfil de novo."
                          : undefined
                    }
                  >
                    <OsGlyph os={p.fingerprint.os} size={18} />
                  </td>
                  <td>
                    <button
                      className="ibtn sm"
                      aria-label={`Ações de ${p.name}`}
                      onClick={(e) => openMenu(e, rowMenu(p))}
                    >
                      <Icon name="more" size={18} />
                    </button>
                  </td>
                  <td>
                    <button className="name-btn" title={p.name} onClick={() => props.onEdit(p)}>
                      {p.name || "Sem nome"}
                    </button>
                  </td>
                  <td>
                    <div className="cell-actions">
                      <button
                        className={"act " + (isRunning ? "stop" : "start")}
                        onClick={() => (isRunning ? props.onStop(p.id) : props.onLaunch(p.id))}
                      >
                        <Icon name={isRunning ? "stop" : "play"} size={12} />
                        {isRunning ? "Parar" : "Iniciar"}
                      </button>
                      <button
                        className={"badge tone-" + st.tone}
                        title="Alterar o status"
                        onClick={(e) => openMenu(e, statusMenu(p))}
                      >
                        {st.label}
                      </button>
                    </div>
                  </td>
                  <td>
                    <InlineEdit
                      value={p.notes}
                      placeholder="notas"
                      onCommit={(v) => props.onPatch(p, { notes: v })}
                    />
                  </td>
                  <td>
                    <InlineEdit
                      value={p.tags.join(", ")}
                      placeholder="tags"
                      display={
                        p.tags.length > 0 ? (
                          <span className="chips">
                            {p.tags.map((t) => (
                              <span className="chip" key={t}>
                                {t}
                              </span>
                            ))}
                          </span>
                        ) : undefined
                      }
                      onCommit={(v) => props.onPatch(p, { tags: parseTags(v) })}
                    />
                  </td>
                  <td>
                    <div className="proxy" title={proxy}>
                      {proxy || "—"}
                    </div>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>

        {filtered.length === 0 && (
          <div className="empty">
            {profiles.length === 0 ? (
              <>
                <p>Nenhum perfil ainda.</p>
                <button className="btn primary" onClick={props.onCreate}>
                  Criar perfil
                </button>
              </>
            ) : (
              <p>Nenhum perfil corresponde aos filtros.</p>
            )}
          </div>
        )}
      </div>

      <footer className="listfoot">
        <div className="tagfilter">
          <button
            className={"tagbtn" + (tagFilter === NO_TAGS ? " on" : "")}
            onClick={() => setTagFilter(tagFilter === NO_TAGS ? null : NO_TAGS)}
          >
            Sem tags
          </button>
          {allTags.map((t) => (
            <button
              key={t}
              className={"tagbtn" + (tagFilter === t ? " on" : "")}
              onClick={() => setTagFilter(tagFilter === t ? null : t)}
            >
              {t}
            </button>
          ))}
        </div>

        <div className="pager">
          <span>Itens por página</span>
          <select value={pageSize} onChange={(e) => setPageSize(Number(e.target.value))}>
            {PAGE_SIZES.map((n) => (
              <option key={n} value={n}>
                {n}
              </option>
            ))}
          </select>
          <span>Página {cur}</span>
          <span className="range">
            {filtered.length === 0 ? 0 : start + 1}-{end} de {filtered.length}
          </span>
          <button className="ibtn sm" aria-label="Primeira página" disabled={cur <= 1} onClick={() => setPage(1)}>
            <Icon name="first" size={16} />
          </button>
          <button className="ibtn sm" aria-label="Página anterior" disabled={cur <= 1} onClick={() => setPage(cur - 1)}>
            <Icon name="chevL" size={16} />
          </button>
          <button
            className="ibtn sm"
            aria-label="Próxima página"
            disabled={cur >= pageCount}
            onClick={() => setPage(cur + 1)}
          >
            <Icon name="chevR" size={16} />
          </button>
          <button
            className="ibtn sm"
            aria-label="Última página"
            disabled={cur >= pageCount}
            onClick={() => setPage(pageCount)}
          >
            <Icon name="last" size={16} />
          </button>
        </div>
      </footer>

      {menu && <Menu {...menu} onClose={() => setMenu(null)} />}

      {confirm && (
        <div className="scrim" onMouseDown={() => setConfirm(null)}>
          <div className="dialog" role="alertdialog" onMouseDown={(e) => e.stopPropagation()}>
            <h2>
              {confirm.length === 1 ? "Excluir este perfil?" : `Excluir ${confirm.length} perfis?`}
            </h2>
            <p>
              {confirm.length === 1
                ? `“${confirm[0].name || "Sem nome"}” será removido da lista e o navegador, se aberto, será fechado.`
                : "Os perfis serão removidos da lista e os navegadores abertos serão fechados."}{" "}
              Os dados de navegação ficam no disco.
            </p>
            <div className="dialog-actions">
              <button className="btn ghost" onClick={() => setConfirm(null)}>
                Cancelar
              </button>
              <button
                className="btn danger-solid"
                autoFocus
                onClick={() => {
                  props.onDelete(confirm.map((p) => p.id));
                  setConfirm(null);
                }}
              >
                Excluir
              </button>
            </div>
          </div>
        </div>
      )}
    </>
  );
}
