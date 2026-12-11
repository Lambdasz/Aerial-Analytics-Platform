import { Fragment, type ReactNode } from "react";

interface RichProps {
  /** A translated message that still contains `{name}` placeholders. */
  readonly text: string;
  /** React nodes (e.g. `<strong>`) to drop into those placeholders. */
  readonly values: Readonly<Record<string, ReactNode>>;
}

/**
 * Renders a translated message with React nodes in its placeholders, so word
 * order stays the translator's: `t("key")` → "Delete {name}?" + `{ name: <strong>…</strong> }`.
 */
export function Rich({ text, values }: RichProps) {
  const parts = text.split(/\{(\w+)\}/g);
  return (
    <>
      {parts.map((part, index) =>
        index % 2 === 1 ? (
          <Fragment key={index}>{part in values ? values[part] : `{${part}}`}</Fragment>
        ) : (
          part
        ),
      )}
    </>
  );
}
