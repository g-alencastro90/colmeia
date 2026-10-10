import { useRef, useState } from "react";
import type { ReactNode } from "react";

/** Texto clicável que vira campo de edição; Enter/saída confirma, Esc cancela. */
export function InlineEdit({
  value,
  placeholder,
  display,
  onCommit,
}: {
  value: string;
  placeholder: string;
  display?: ReactNode;
  onCommit: (value: string) => void;
}) {
  const [editing, setEditing] = useState(false);
  const [text, setText] = useState(value);
  const cancelled = useRef(false);

  function finish() {
    setEditing(false);
    if (!cancelled.current && text !== value) onCommit(text);
  }

  if (editing) {
    return (
      <input
        className="inline-input"
        autoFocus
        value={text}
        onChange={(e) => setText(e.target.value)}
        onBlur={finish}
        onKeyDown={(e) => {
          if (e.key === "Enter") finish();
          if (e.key === "Escape") {
            cancelled.current = true;
            setEditing(false);
          }
        }}
      />
    );
  }

  return (
    <button
      className="inline-view"
      title={value}
      onClick={() => {
        cancelled.current = false;
        setText(value);
        setEditing(true);
      }}
    >
      {display ?? (value ? value : <span className="ph">{placeholder}</span>)}
    </button>
  );
}
