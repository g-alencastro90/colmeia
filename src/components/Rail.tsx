import { Icon } from "../icons";

export function Rail({
  open,
  dark,
  onToggleTheme,
}: {
  open: boolean;
  dark: boolean;
  onToggleTheme: () => void;
}) {
  return (
    <nav className="rail" aria-label="Navegação">
      <div className="rail-brand">
        <span className="logo-tile">
          <span className="logo-mask" />
        </span>
        {open && <span className="rail-name">Colmeia</span>}
      </div>

      <div className="rail-nav">
        <button className="rail-item on" title="Perfis">
          <Icon name="window" size={20} />
          {open && <span>Perfis</span>}
        </button>
      </div>

      <div className="rail-foot">
        <button
          className="rail-item"
          onClick={onToggleTheme}
          title={dark ? "Mudar para o tema claro" : "Mudar para o tema escuro"}
        >
          <Icon name={dark ? "moon" : "sun"} size={20} />
          {open && <span>{dark ? "Tema escuro" : "Tema claro"}</span>}
        </button>
      </div>
    </nav>
  );
}
