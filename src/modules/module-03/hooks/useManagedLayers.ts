import { useState, useMemo, useEffect, useCallback, useRef } from "react";
import type { LayerState } from "../types/layer";
import type { LayerPayload } from "../types/map";
import {
  getInitialMapLayers,
  getSavedSpatialResults,
  saveLayersOrder,
  upsertLayerState,
} from "../services/api";
import { parseFlightSessionLayerId } from "../lib/sessionLayers";
import { parseAnnotationSessionLayerId, parseAoiSessionLayerId } from "../lib/sessionOverlays";
import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  ANNOTATIONS_LAYER_ID,
  AOI_LAYER_ID,
  applyLayerOrder,
  extractSavedOrderFromDbLayers,
  moveLayerWithinView,
  partitionDbLayerRows,
  type SavedLayerPref,
} from "../lib/layerOrder";
import { matchesActiveProject } from "../lib/spResultScope";

const OPACITY_PERSIST_DEBOUNCE_MS = 250;

export interface UseManagedLayersOptions {
  /** Active project ID from Module 1 — scopes saved ortho/raster, session, AOI & annotation layers. */
  activeProjectId?: string | null;
  /** Dynamic per-session flight-photo layers (only populated active sessions; never ghost entries). */
  sessionLayers?: ReadonlyArray<LayerState>;
  /** Dynamic per-session / project-level AOI layers (only when populated; zero ghost entries). */
  aoiLayers?: ReadonlyArray<LayerState>;
  /** Dynamic per-session / project-level Annotation layers (only when populated; zero ghost entries). */
  annotationLayers?: ReadonlyArray<LayerState>;
  onLayersChange?: (layers: LayerState[]) => void;
}

const EMPTY_LAYERS: ReadonlyArray<LayerState> = [];

function isSyntheticManagedLayerId(layerId: string): boolean {
  return (
    Boolean(parseFlightSessionLayerId(layerId)) ||
    Boolean(parseAoiSessionLayerId(layerId)) ||
    Boolean(parseAnnotationSessionLayerId(layerId)) ||
    layerId === AOI_LAYER_ID ||
    layerId === ANNOTATIONS_LAYER_ID
  );
}

function isBaseMapLayer(layer: LayerState): boolean {
  return (
    layer.category === "Base Maps" ||
    layer.layer_id === "base_osm" ||
    Boolean(layer.layer_name?.toLowerCase().includes("base map"))
  );
}

function attachProjectScope(layer: LayerState, activeProjectId: string | null): LayerState {
  if (layer.project_id) return layer;
  if (isSyntheticManagedLayerId(layer.layer_id) && activeProjectId) {
    return { ...layer, project_id: activeProjectId };
  }
  return layer;
}

export function useManagedLayers({
  activeProjectId = null,
  sessionLayers = EMPTY_LAYERS,
  aoiLayers = EMPTY_LAYERS,
  annotationLayers = EMPTY_LAYERS,
  onLayersChange,
}: UseManagedLayersOptions = {}) {
  const [dbLayers, setDbLayers] = useState<LayerState[]>([]);
  const [savedPrefsById, setSavedPrefsById] = useState<Record<string, SavedLayerPref>>({});
  const [syntheticOverrides, setSyntheticOverrides] = useState<
    Record<string, { is_visible?: boolean; opacity?: number }>
  >({});
  const [selectedCategory, setSelectedCategory] = useState("All");
  // Saved stacking order (layer ids, top first), initialized from SQLite `layer.z_index`.
  const [layerOrder, setLayerOrder] = useState<string[]>([]);

  // Debounce timers & latest pending payloads for slider opacity persistence to SQLite.
  const opacityTimersRef = useRef<Map<string, ReturnType<typeof setTimeout>>>(new Map());
  const pendingOpacityPayloadsRef = useRef<Map<string, LayerState>>(new Map());

  const persistSingleLayerNow = useCallback((state: LayerState) => {
    void upsertLayerState(state).catch((err: unknown) => {
      console.warn("[useManagedLayers] Gagal menyimpan status layer ke SQLite:", err);
    });
  }, []);

  const schedulePersistOpacity = useCallback(
    (state: LayerState) => {
      const timers = opacityTimersRef.current;
      const pending = pendingOpacityPayloadsRef.current;
      const existing = timers.get(state.layer_id);
      if (existing) clearTimeout(existing);

      pending.set(state.layer_id, state);
      const handle = setTimeout(() => {
        timers.delete(state.layer_id);
        const latest = pending.get(state.layer_id);
        pending.delete(state.layer_id);
        if (latest) {
          persistSingleLayerNow(latest);
        }
      }, OPACITY_PERSIST_DEBOUNCE_MS);
      timers.set(state.layer_id, handle);
    },
    [persistSingleLayerNow],
  );

  // Flush any pending debounced opacity writes on unmount so the last slider value is never lost.
  useEffect(() => {
    const timers = opacityTimersRef.current;
    const pending = pendingOpacityPayloadsRef.current;
    return () => {
      timers.forEach((handle) => clearTimeout(handle));
      timers.clear();
      pending.forEach((latest) => {
        void upsertLayerState(latest).catch(() => {});
      });
      pending.clear();
    };
  }, []);

  const mergeSyntheticPrefs = useCallback(
    (items: ReadonlyArray<LayerState>): LayerState[] =>
      items.map((layer) => {
        const savedPref =
          savedPrefsById[layer.layer_id] ??
          (layer.source_id && layer.source_type === "session_images"
            ? savedPrefsById[layer.source_id]
            : undefined);
        const override = syntheticOverrides[layer.layer_id];
        return {
          ...layer,
          is_visible: override?.is_visible ?? savedPref?.is_visible ?? layer.is_visible,
          opacity: override?.opacity ?? savedPref?.opacity ?? layer.opacity,
        };
      }),
    [savedPrefsById, syntheticOverrides],
  );

  const resolvedDynamicLayers = useMemo(
    () => [
      ...mergeSyntheticPrefs(annotationLayers),
      ...mergeSyntheticPrefs(aoiLayers),
      ...mergeSyntheticPrefs(sessionLayers),
    ],
    [annotationLayers, aoiLayers, sessionLayers, mergeSyntheticPrefs],
  );

  const combinedLayers = useMemo(
    () => [...resolvedDynamicLayers, ...dbLayers],
    [resolvedDynamicLayers, dbLayers],
  );

  // List order is stacking order: the first layer is drawn on top of the map.
  const effectiveLayers = useMemo(
    () => applyLayerOrder(combinedLayers, layerOrder),
    [combinedLayers, layerOrder],
  );

  const effectiveLayersRef = useRef<LayerState[]>(effectiveLayers);
  useEffect(() => {
    effectiveLayersRef.current = effectiveLayers;
  }, [effectiveLayers]);

  const categories = useMemo(() => {
    const uniqueCategories = Array.from(new Set(effectiveLayers.map((layer) => layer.category)));
    return ["All", ...uniqueCategories];
  }, [effectiveLayers]);

  const effectiveSelectedCategory = categories.includes(selectedCategory)
    ? selectedCategory
    : "All";

  const visibleLayers = useMemo(() => {
    if (effectiveSelectedCategory === "All") {
      return effectiveLayers;
    }
    return effectiveLayers.filter((layer) => layer.category === effectiveSelectedCategory);
  }, [effectiveLayers, effectiveSelectedCategory]);

  useEffect(() => {
    onLayersChange?.(effectiveLayers);
  }, [effectiveLayers, onLayersChange]);

  useEffect(() => {
    // Technical reason for `let`: the React useEffect cleanup callback must cancel state
    // updates from the Tauri invoke() Promise when activeProjectId changes or the component unmounts.
    let cancelled = false;

    Promise.all([
      getInitialMapLayers(activeProjectId).catch(() => []),
      activeProjectId
        ? getSavedSpatialResults(activeProjectId).catch(() => [])
        : Promise.resolve([]),
    ])
      .then(([initialData, spatialData]) => {
        if (cancelled) return;

        const cleanDbRows = (initialData || []).filter((layer) => !isBaseMapLayer(layer));
        const { persistentLayers, savedPrefsById: nextPrefs } = partitionDbLayerRows(cleanDbRows);
        const restoredOrder = extractSavedOrderFromDbLayers(cleanDbRows);

        const existingIds = new Set(persistentLayers.map((l) => l.layer_id));
        const missingSpatialLayers: LayerState[] = (spatialData || [])
          .filter(
            (sr) =>
              !existingIds.has(sr.layer_id) && matchesActiveProject(sr.project_id, activeProjectId),
          )
          .map((sr) => ({
            layer_id: sr.layer_id,
            layer_name: sr.layer_name,
            category: "spatial_result",
            is_visible: true,
            opacity: 1.0,
            z_index: 10,
            source_type: "spatial_result",
            source_id: sr.layer_id,
            project_id: sr.project_id ?? activeProjectId,
            session_id: sr.session_id ?? null,
          }));

        setSavedPrefsById(nextPrefs);
        setSyntheticOverrides({});
        setLayerOrder(restoredOrder);
        setDbLayers([...persistentLayers, ...missingSpatialLayers]);
      })
      .catch((err) => {
        console.error("Gagal memuat initial layers dari SQLite:", err);
      });

    const handleSpatialResultSaved = (event: Event) => {
      const customEvent = event as CustomEvent<LayerPayload>;
      const payload = customEvent.detail;
      if (!payload?.layer_id) return;
      if (!matchesActiveProject(payload.project_id, activeProjectId)) return;

      setDbLayers((prev) => {
        const existingIndex = prev.findIndex((l) => l.layer_id === payload.layer_id);
        if (existingIndex >= 0) {
          return prev.map((entry, idx) =>
            idx === existingIndex ? { ...entry, layer_name: payload.layer_name } : entry,
          );
        }
        return [
          ...prev,
          {
            layer_id: payload.layer_id,
            layer_name: payload.layer_name,
            category: "spatial_result",
            is_visible: true,
            opacity: 1.0,
            z_index: 10,
            source_type: "spatial_result",
            source_id: payload.layer_id,
            project_id: payload.project_id ?? activeProjectId,
            session_id: payload.session_id ?? null,
          },
        ];
      });
    };

    const handleSpatialResultDeleted = (event: Event) => {
      const customEvent = event as CustomEvent<{ id: string }>;
      const id = customEvent.detail?.id;
      if (!id) return;
      setDbLayers((prev) => prev.filter((l) => l.layer_id !== id && l.source_id !== id));
    };

    const handleOrthoImageSaved = () => {
      getInitialMapLayers(activeProjectId)
        .then((initialData) => {
          if (cancelled) return;
          const cleanDbRows = (initialData || []).filter((layer) => !isBaseMapLayer(layer));
          const { persistentLayers, savedPrefsById: nextPrefs } = partitionDbLayerRows(cleanDbRows);
          setSavedPrefsById((prev) => ({ ...prev, ...nextPrefs }));
          setDbLayers((prev) => {
            const nonRasters = prev.filter(
              (l) => l.category !== "raster" && l.source_type !== "raster",
            );
            const filteredIds = new Set(persistentLayers.map((l) => l.layer_id));
            return [...persistentLayers, ...nonRasters.filter((l) => !filteredIds.has(l.layer_id))];
          });
        })
        .catch(() => {});
    };

    const handleOrthoImageDeleted = (event: Event) => {
      const customEvent = event as CustomEvent<{ id: string }>;
      const id = customEvent.detail?.id;
      if (!id) return;
      setDbLayers((prev) => prev.filter((l) => l.layer_id !== id && l.source_id !== id));
    };

    window.addEventListener("spatial_result:saved", handleSpatialResultSaved);
    window.addEventListener("spatial_result:deleted", handleSpatialResultDeleted);
    window.addEventListener("ortho_image:saved", handleOrthoImageSaved);
    window.addEventListener("ortho_image:deleted", handleOrthoImageDeleted);

    // Technical reason for `let`: unlisten handles from Tauri listen() are resolved asynchronously
    // but must be called synchronously inside the React useEffect cleanup function.
    let unlistenSaved: (() => void) | undefined;
    let unlistenDeleted: (() => void) | undefined;

    if (isTauri()) {
      void listen<LayerPayload>("spatial_result:saved", (event) => {
        handleSpatialResultSaved(
          new CustomEvent("spatial_result:saved", { detail: event.payload }),
        );
      }).then((fn) => {
        if (cancelled) {
          fn();
        } else {
          unlistenSaved = fn;
        }
      });

      void listen<{ id: string }>("spatial_result:deleted", (event) => {
        handleSpatialResultDeleted(
          new CustomEvent("spatial_result:deleted", { detail: event.payload }),
        );
      }).then((fn) => {
        if (cancelled) {
          fn();
        } else {
          unlistenDeleted = fn;
        }
      });
    }

    return () => {
      cancelled = true;
      window.removeEventListener("spatial_result:saved", handleSpatialResultSaved);
      window.removeEventListener("spatial_result:deleted", handleSpatialResultDeleted);
      window.removeEventListener("ortho_image:saved", handleOrthoImageSaved);
      window.removeEventListener("ortho_image:deleted", handleOrthoImageDeleted);
      unlistenSaved?.();
      unlistenDeleted?.();
    };
  }, [activeProjectId]);

  const applyLayerMutation = useCallback(
    (
      target: LayerState,
      patch: Partial<Pick<LayerState, "is_visible" | "opacity">>,
      debounceOpacity: boolean,
    ) => {
      const updated = attachProjectScope(
        {
          ...target,
          ...patch,
        },
        activeProjectId,
      );

      if (isSyntheticManagedLayerId(target.layer_id)) {
        setSyntheticOverrides((prev) => ({
          ...prev,
          [target.layer_id]: {
            ...prev[target.layer_id],
            ...patch,
          },
        }));
      } else {
        setDbLayers((currentLayers) =>
          currentLayers.map((item) => (item.layer_id === target.layer_id ? updated : item)),
        );
      }

      if (debounceOpacity) {
        schedulePersistOpacity(updated);
      } else {
        persistSingleLayerNow(updated);
      }
    },
    [activeProjectId, persistSingleLayerNow, schedulePersistOpacity],
  );

  useEffect(() => {
    const handleToggleLayerVisibility = (e: Event) => {
      const customEvent = e as CustomEvent<{ layerId: string; nextState?: boolean }>;
      const { layerId, nextState } = customEvent.detail || {};
      if (!layerId) return;

      const target = effectiveLayersRef.current.find(
        (item) =>
          item.layer_id === layerId || item.source_id === layerId || item.layer_name === layerId,
      );
      if (!target) return;

      const nextVal = nextState !== undefined ? nextState : !target.is_visible;
      applyLayerMutation(target, { is_visible: nextVal }, false);
    };

    window.addEventListener("toggle-layer-visibility", handleToggleLayerVisibility);
    return () => {
      window.removeEventListener("toggle-layer-visibility", handleToggleLayerVisibility);
    };
  }, [applyLayerMutation]);

  const handleToggleVisibility = useCallback(
    (layer: LayerState) => {
      applyLayerMutation(layer, { is_visible: !layer.is_visible }, false);
    },
    [applyLayerMutation],
  );

  const handleSetOpacity = useCallback(
    (layer: LayerState, value: number) => {
      applyLayerMutation(layer, { opacity: value }, true);
    },
    [applyLayerMutation],
  );

  /**
   * Moves a layer to `targetIndex` of the list currently shown (which may be filtered
   * by category), counted with the dragged layer removed, and persists the new order to SQLite.
   */
  const handleReorder = useCallback(
    (layerId: string, targetIndex: number) => {
      const allIds = effectiveLayers.map((l) => l.layer_id);
      const visibleIds = visibleLayers.map((l) => l.layer_id);
      const nextOrder = moveLayerWithinView(allIds, visibleIds, layerId, targetIndex);
      setLayerOrder(nextOrder);

      const reorderedLayers = applyLayerOrder(combinedLayers, nextOrder).map((entry) =>
        attachProjectScope(entry, activeProjectId),
      );
      void saveLayersOrder(reorderedLayers).catch((err: unknown) => {
        console.warn("[useManagedLayers] Gagal menyimpan urutan layer ke SQLite:", err);
      });
    },
    [activeProjectId, combinedLayers, effectiveLayers, visibleLayers],
  );

  return {
    layers: combinedLayers,
    effectiveLayers,
    selectedCategory: effectiveSelectedCategory,
    setSelectedCategory,
    categories,
    visibleLayers,
    handleToggleVisibility,
    handleSetOpacity,
    handleReorder,
  };
}
