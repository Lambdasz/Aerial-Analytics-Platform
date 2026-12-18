import React from "react";
import { Button } from "@blueprintjs/core";

interface TactileToggleProps {
  isChecked: boolean;
  onToggle: () => void;
  labelOn?: string;
  labelOff?: string;
  disabled?: boolean;
}

export const TactileToggle: React.FC<TactileToggleProps> = ({
  isChecked,
  onToggle,
  labelOn = "ON",
  labelOff = "OFF",
  disabled = false,
}) => {
  return (
    <Button
      text={isChecked ? labelOn : labelOff}
      small
      minimal
      disabled={disabled}
      style={{
        borderRadius: "999px",
        fontWeight: 600,
        fontSize: "11px",
        padding: "4px 12px",
        background: isChecked ? "var(--surface-inverse)" : "var(--surface-chip)",
        color: isChecked ? "var(--text-inverse)" : "var(--text-muted)",
        boxShadow: "none",
        outline: "none",
      }}
      onClick={onToggle}
    />
  );
};
