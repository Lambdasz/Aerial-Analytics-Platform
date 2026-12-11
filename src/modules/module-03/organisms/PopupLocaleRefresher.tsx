import { useEffect, useRef } from "react";
import { useMap } from "react-leaflet";

import { useI18n } from "../../../lib/i18n";

/**
 * Keeps an open Leaflet popup in the current UI language.
 *
 * Popups are bound with content functions that run when they open, so a popup
 * opened after a language switch is already translated. This handles the one
 * that is open during the switch: function content is re-run in place, and a
 * popup with static HTML is closed so the next open builds it anew.
 */
export function PopupLocaleRefresher() {
  const map = useMap();
  const { locale } = useI18n();
  const previous = useRef(locale);

  useEffect(() => {
    if (previous.current === locale) return;
    previous.current = locale;
    let updated = false;
    map.eachLayer((layer) => {
      const popup = layer.getPopup();
      if (popup?.isOpen() && typeof popup.getContent() === "function") {
        popup.update();
        updated = true;
      }
    });
    // Anything else open has static HTML (or belongs to no layer): close it.
    if (!updated) map.closePopup();
  }, [locale, map]);

  return null;
}
