import type { ReactNode } from "react";
import { Icon } from "../icons";

export function TopBar({
  title,
  railOpen,
  onToggleRail,
  onBack,
  children,
}: {
  title: string;
  railOpen: boolean;
  onToggleRail: () => void;
  onBack?: () => void;
  children?: ReactNode;
}) {
  return (
    <header className="topbar">
      {onBack ? (
        <button className="ibtn" onClick={onBack} aria-label="Voltar" title="Voltar">
          <Icon name="arrowLeft" />
        </button>
      ) : (
        <button
          className={"ibtn rail-toggle" + (railOpen ? " open" : "")}
          onClick={onToggleRail}
          aria-label="Expandir ou recolher o menu"
          title="Expandir ou recolher o menu"
        >
          <Icon name="chevsRight" />
        </button>
      )}
      <h1>{title}</h1>
      <div className="spacer" />
      {children}
    </header>
  );
}
