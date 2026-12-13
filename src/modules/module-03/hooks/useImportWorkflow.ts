import { useState, useMemo, useContext } from "react";
import type * as L from "leaflet";
import { startImportOrthoJob, getOrthoImage, inspectGeotiffHeader } from "../services/api";
import type { StoredImageMetadata, GeotiffInspectionResult } from "../types/storage";
import type { FileSelectionResult } from "../molecules/import/ImportDropzone";
import { showToast } from "../lib/toaster";
import { translate, useI18n } from "../../../lib/i18n";
import { localizeError } from "../../../lib/i18n/errors";
import { CurrentProjectContext } from "../../../shell/currentProject";
import { readSavedProjectId } from "./useSessionImageMarkers";

export interface UseImportWorkflowOptions {
  map?: L.Map | null;
  onImportSuccess: (image: StoredImageMetadata) => void;
  onClose: () => void;
}

export function useImportWorkflow({ map, onImportSuccess, onClose }: UseImportWorkflowOptions) {
  const { t } = useI18n();
  const projectCtx = useContext(CurrentProjectContext);
  const activeProjectId = projectCtx ? projectCtx.currentProjectId : readSavedProjectId();
  const [activeTab, setActiveTab] = useState<"A" | "B">("A");

  // ── Tab A State (Lightweight JPG / PNG Imagery) ───────────────────────────
  const [selectedFile, setSelectedFile] = useState<FileSelectionResult | null>(null);
  const [customName, setCustomName] = useState<string>("");
  const [saveOriginal, setSaveOriginal] = useState<boolean>(true);
  const [useManualBounds, setUseManualBounds] = useState<boolean>(false);
  const [west, setWest] = useState<string>("");
  const [south, setSouth] = useState<string>("");
  const [east, setEast] = useState<string>("");
  const [north, setNorth] = useState<string>("");
  const [imgDimensions, setImgDimensions] = useState<[number, number] | null>(null);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);

  // ── Tab B State (High-Precision GeoTIFF) ──────────────────────────────────
  const [selectedTiffFile, setSelectedTiffFile] = useState<FileSelectionResult | null>(null);
  const [customNameTiff, setCustomNameTiff] = useState<string>("");
  const [saveOriginalTiff, setSaveOriginalTiff] = useState<boolean>(false);
  const [isInspectingTiff, setIsInspectingTiff] = useState<boolean>(false);
  const [tiffInspection, setTiffInspection] = useState<GeotiffInspectionResult | null>(null);
  const [tiffWest, setTiffWest] = useState<string>("");
  const [tiffSouth, setTiffSouth] = useState<string>("");
  const [tiffEast, setTiffEast] = useState<string>("");
  const [tiffNorth, setTiffNorth] = useState<string>("");
  const [isBboxEdited, setIsBboxEdited] = useState<boolean>(false);
  const [tiffError, setTiffError] = useState<string | null>(null);

  // ── Async Job State ───────────────────────────────────────────────────────
  const [activeJobId, setActiveJobId] = useState<string | null>(null);
  const [isStartingJob, setIsStartingJob] = useState(false);

  const parseCoord = (s: string): number | undefined => {
    const t = s.trim();
    if (t === "") return undefined;
    return Number(t);
  };

  const numWest = useMemo(() => parseCoord(west), [west]);
  const numSouth = useMemo(() => parseCoord(south), [south]);
  const numEast = useMemo(() => parseCoord(east), [east]);
  const numNorth = useMemo(() => parseCoord(north), [north]);

  const numTiffWest = useMemo(() => parseCoord(tiffWest), [tiffWest]);
  const numTiffSouth = useMemo(() => parseCoord(tiffSouth), [tiffSouth]);
  const numTiffEast = useMemo(() => parseCoord(tiffEast), [tiffEast]);
  const numTiffNorth = useMemo(() => parseCoord(tiffNorth), [tiffNorth]);

  const resetForm = () => {
    setSelectedFile(null);
    setCustomName("");
    setSaveOriginal(true);
    setUseManualBounds(false);
    setWest("");
    setSouth("");
    setEast("");
    setNorth("");
    setImgDimensions(null);
    setErrorMessage(null);

    setSelectedTiffFile(null);
    setCustomNameTiff("");
    setSaveOriginalTiff(false);
    setIsInspectingTiff(false);
    setTiffInspection(null);
    setTiffWest("");
    setTiffSouth("");
    setTiffEast("");
    setTiffNorth("");
    setIsBboxEdited(false);
    setTiffError(null);

    setIsStartingJob(false);
  };

  const handleClose = () => {
    if (!isStartingJob) {
      resetForm();
      onClose();
    }
  };

  const handleSelectFile = (file: FileSelectionResult) => {
    setErrorMessage(null);
    setSelectedFile(file);

    if (!customName) {
      const baseName = file.name.replace(/\.[^/.]+$/, "");
      setCustomName(baseName);
    }

    const previewImg = new Image();
    previewImg.src = `asset://${file.path}`;
    previewImg.onload = () => {
      setImgDimensions([previewImg.naturalWidth, previewImg.naturalHeight]);
    };
  };

  const handleRemoveFile = () => {
    setSelectedFile(null);
    setImgDimensions(null);
  };

  const handleSelectTiffFile = async (file: FileSelectionResult) => {
    setTiffError(null);
    setSelectedTiffFile(file);

    if (!customNameTiff) {
      const baseName = file.name.replace(/\.[^/.]+$/, "");
      setCustomNameTiff(baseName);
    }

    setIsInspectingTiff(true);
    try {
      const inspection = await inspectGeotiffHeader(file.path);
      setTiffInspection(inspection);

      if (inspection.is_crs_supported && inspection.detected_bounds) {
        setTiffWest(inspection.detected_bounds.west.toFixed(6));
        setTiffSouth(inspection.detected_bounds.south.toFixed(6));
        setTiffEast(inspection.detected_bounds.east.toFixed(6));
        setTiffNorth(inspection.detected_bounds.north.toFixed(6));
        setIsBboxEdited(false);
      } else {
        setTiffWest("");
        setTiffSouth("");
        setTiffEast("");
        setTiffNorth("");
        setIsBboxEdited(false);
      }
    } catch (err: unknown) {
      const msg = localizeError(err) || translate("m03.imp.err.header");
      setTiffError(msg);
      setTiffInspection(null);
    } finally {
      setIsInspectingTiff(false);
    }
  };

  const handleRemoveTiffFile = () => {
    setSelectedTiffFile(null);
    setTiffInspection(null);
    setTiffWest("");
    setTiffSouth("");
    setTiffEast("");
    setTiffNorth("");
    setIsBboxEdited(false);
  };

  const handleResetToDetectedBbox = () => {
    if (tiffInspection?.detected_bounds) {
      setTiffWest(tiffInspection.detected_bounds.west.toFixed(6));
      setTiffSouth(tiffInspection.detected_bounds.south.toFixed(6));
      setTiffEast(tiffInspection.detected_bounds.east.toFixed(6));
      setTiffNorth(tiffInspection.detected_bounds.north.toFixed(6));
      setIsBboxEdited(false);
    }
  };

  const handleFillFromMap = () => {
    if (!map) return;
    const b = map.getBounds();
    setWest(b.getWest().toFixed(6));
    setSouth(b.getSouth().toFixed(6));
    setEast(b.getEast().toFixed(6));
    setNorth(b.getNorth().toFixed(6));
    setUseManualBounds(true);
  };

  const handleFillTiffFromMap = () => {
    if (!map) return;
    const b = map.getBounds();
    setTiffWest(b.getWest().toFixed(6));
    setTiffSouth(b.getSouth().toFixed(6));
    setTiffEast(b.getEast().toFixed(6));
    setTiffNorth(b.getNorth().toFixed(6));
    setIsBboxEdited(true);
  };

  // ── Tab A Coordinate Validation ──────────────────────────────────────────
  const southError = useMemo(() => {
    if (!useManualBounds || south.trim() === "") return null;
    if (numSouth === undefined || isNaN(numSouth)) return t("m03.imp.v.decimal");
    if (numSouth < -90 || numSouth > 90) return t("m03.imp.v.latRange");
    if (numNorth !== undefined && !isNaN(numNorth) && numSouth >= numNorth) {
      return t("m03.imp.v.ltNorthMax");
    }
    return null;
  }, [useManualBounds, south, numSouth, numNorth, t]);

  const northError = useMemo(() => {
    if (!useManualBounds || north.trim() === "") return null;
    if (numNorth === undefined || isNaN(numNorth)) return t("m03.imp.v.decimal");
    if (numNorth < -90 || numNorth > 90) return t("m03.imp.v.latRange");
    if (numSouth !== undefined && !isNaN(numSouth) && numNorth <= numSouth) {
      return t("m03.imp.v.gtSouthMin");
    }
    return null;
  }, [useManualBounds, north, numSouth, numNorth, t]);

  const westError = useMemo(() => {
    if (!useManualBounds || west.trim() === "") return null;
    if (numWest === undefined || isNaN(numWest)) return t("m03.imp.v.decimal");
    if (numWest < -180 || numWest > 180) return t("m03.imp.v.lonRange");
    if (numEast !== undefined && !isNaN(numEast) && numWest >= numEast) {
      return t("m03.imp.v.ltEastMax");
    }
    return null;
  }, [useManualBounds, west, numWest, numEast, t]);

  const eastError = useMemo(() => {
    if (!useManualBounds || east.trim() === "") return null;
    if (numEast === undefined || isNaN(numEast)) return t("m03.imp.v.decimal");
    if (numEast < -180 || numEast > 180) return t("m03.imp.v.lonRange");
    if (numWest !== undefined && !isNaN(numWest) && numEast <= numWest) {
      return t("m03.imp.v.gtWestMin");
    }
    return null;
  }, [useManualBounds, east, numWest, numEast, t]);

  const aspectRatioWarning = useMemo(() => {
    if (
      !useManualBounds ||
      !imgDimensions ||
      numWest === undefined ||
      numSouth === undefined ||
      numEast === undefined ||
      numNorth === undefined ||
      isNaN(numWest) ||
      isNaN(numSouth) ||
      isNaN(numEast) ||
      isNaN(numNorth)
    ) {
      return null;
    }
    if (numSouth >= numNorth || numWest >= numEast) return null;

    const [imgW, imgH] = imgDimensions;
    if (imgW <= 0 || imgH <= 0) return null;
    const imgAspect = imgW / imgH;

    const latMidRad = (((numSouth + numNorth) / 2) * Math.PI) / 180;
    const cosLat = Math.cos(latMidRad);
    const deltaLon = numEast - numWest;
    const deltaLat = numNorth - numSouth;

    if (deltaLat <= 0 || deltaLon <= 0) return null;

    const bboxAspect = (deltaLon * cosLat) / deltaLat;
    const discrepancy = Math.abs(bboxAspect - imgAspect) / imgAspect;

    if (discrepancy > 0.05) {
      const pctDiff = (discrepancy * 100).toFixed(1);
      return t("m03.imp.aspectWarning", {
        bbox: bboxAspect.toFixed(2),
        pct: String(pctDiff),
        img: imgAspect.toFixed(2),
      });
    }
    return null;
  }, [useManualBounds, imgDimensions, numWest, numSouth, numEast, numNorth, t]);

  const isFormValid = useMemo(() => {
    if (!selectedFile) return false;
    if (useManualBounds) {
      if (
        numWest === undefined ||
        numSouth === undefined ||
        numEast === undefined ||
        numNorth === undefined ||
        isNaN(numWest) ||
        isNaN(numSouth) ||
        isNaN(numEast) ||
        isNaN(numNorth)
      ) {
        return false;
      }
      return !southError && !northError && !westError && !eastError;
    }
    return true;
  }, [
    selectedFile,
    useManualBounds,
    numWest,
    numSouth,
    numEast,
    numNorth,
    southError,
    northError,
    westError,
    eastError,
  ]);

  // ── Tab B Coordinate Validation ──────────────────────────────────────────
  const tiffSouthError = useMemo(() => {
    if (tiffSouth.trim() === "") return t("m03.imp.v.required");
    if (numTiffSouth === undefined || isNaN(numTiffSouth)) return t("m03.imp.v.decimal");
    if (numTiffSouth < -90 || numTiffSouth > 90) return t("m03.imp.v.latRange");
    if (numTiffNorth !== undefined && !isNaN(numTiffNorth) && numTiffSouth >= numTiffNorth) {
      return t("m03.imp.v.ltNorth");
    }
    return null;
  }, [tiffSouth, numTiffSouth, numTiffNorth, t]);

  const tiffNorthError = useMemo(() => {
    if (tiffNorth.trim() === "") return t("m03.imp.v.required");
    if (numTiffNorth === undefined || isNaN(numTiffNorth)) return t("m03.imp.v.decimal");
    if (numTiffNorth < -90 || numTiffNorth > 90) return t("m03.imp.v.latRange");
    if (numTiffSouth !== undefined && !isNaN(numTiffSouth) && numTiffNorth <= numTiffSouth) {
      return t("m03.imp.v.gtSouth");
    }
    return null;
  }, [tiffNorth, numTiffSouth, numTiffNorth, t]);

  const tiffWestError = useMemo(() => {
    if (tiffWest.trim() === "") return t("m03.imp.v.required");
    if (numTiffWest === undefined || isNaN(numTiffWest)) return t("m03.imp.v.decimal");
    if (numTiffWest < -180 || numTiffWest > 180) return t("m03.imp.v.lonRange");
    if (numTiffEast !== undefined && !isNaN(numTiffEast) && numTiffWest >= numTiffEast) {
      return t("m03.imp.v.ltEast");
    }
    return null;
  }, [tiffWest, numTiffWest, numTiffEast, t]);

  const tiffEastError = useMemo(() => {
    if (tiffEast.trim() === "") return t("m03.imp.v.required");
    if (numTiffEast === undefined || isNaN(numTiffEast)) return t("m03.imp.v.decimal");
    if (numTiffEast < -180 || numTiffEast > 180) return t("m03.imp.v.lonRange");
    if (numTiffWest !== undefined && !isNaN(numTiffWest) && numTiffEast <= numTiffWest) {
      return t("m03.imp.v.gtWest");
    }
    return null;
  }, [tiffEast, numTiffWest, numTiffEast, t]);

  const isTiffFormValid = useMemo(() => {
    if (!selectedTiffFile || isInspectingTiff) return false;
    if (
      numTiffSouth === undefined ||
      numTiffNorth === undefined ||
      numTiffWest === undefined ||
      numTiffEast === undefined ||
      isNaN(numTiffSouth) ||
      isNaN(numTiffNorth) ||
      isNaN(numTiffWest) ||
      isNaN(numTiffEast)
    ) {
      return false;
    }
    return !tiffSouthError && !tiffNorthError && !tiffWestError && !tiffEastError;
  }, [
    selectedTiffFile,
    isInspectingTiff,
    numTiffSouth,
    numTiffNorth,
    numTiffWest,
    numTiffEast,
    tiffSouthError,
    tiffNorthError,
    tiffWestError,
    tiffEastError,
  ]);

  // ── Start Async Import Execution (Tab A) ──────────────────────────────────
  const handleStartImport = async () => {
    if (!isFormValid || !selectedFile) return;

    setIsStartingJob(true);
    setErrorMessage(null);

    try {
      const jobId = await startImportOrthoJob({
        mode: "A",
        filePath: selectedFile.path,
        saveOriginal,
        manualBounds:
          useManualBounds &&
          numWest !== undefined &&
          numSouth !== undefined &&
          numEast !== undefined &&
          numNorth !== undefined
            ? { west: numWest, south: numSouth, east: numEast, north: numNorth }
            : undefined,
        customFilename: customName.trim() || undefined,
        projectId: activeProjectId,
      });

      setActiveJobId(jobId);
    } catch (err: unknown) {
      console.error("Gagal memulai job impor Tab A:", err);
      const msg = localizeError(err) || translate("m03.imp.err.start");
      setErrorMessage(msg);
    } finally {
      setIsStartingJob(false);
    }
  };

  // ── Start Async Import Execution (Tab B / GeoTIFF) ────────────────────────
  const handleStartImportTiff = async () => {
    if (!isTiffFormValid || !selectedTiffFile) return;

    setIsStartingJob(true);
    setTiffError(null);

    try {
      const jobId = await startImportOrthoJob({
        mode: "B",
        filePath: selectedTiffFile.path,
        saveOriginal: saveOriginalTiff,
        manualBounds: {
          west: Number(numTiffWest),
          south: Number(numTiffSouth),
          east: Number(numTiffEast),
          north: Number(numTiffNorth),
        },
        customFilename: customNameTiff.trim() || undefined,
        projectId: activeProjectId,
      });

      setActiveJobId(jobId);
    } catch (err: unknown) {
      console.error("Gagal memulai job impor GeoTIFF Tab B:", err);
      const msg = localizeError(err) || translate("m03.imp.err.startTiff");
      setTiffError(msg);
    } finally {
      setIsStartingJob(false);
    }
  };

  // ── Job Completion Handling ───────────────────────────────────────────────
  const handleJobSuccess = async (resultImageId: string) => {
    try {
      const meta = await getOrthoImage(resultImageId);
      window.dispatchEvent(new CustomEvent("ortho_image:saved", { detail: meta }));
      onImportSuccess(meta);

      if (meta.display_dimensions) {
        const [w, h] = meta.display_dimensions;
        if (Math.max(w, h) < 2048) {
          void showToast(translate("m03.imp.lowResWarning", { w, h }), "warning");
        }
      }
    } catch (e) {
      console.error("Gagal mengambil metadata citra hasil impor:", e);
    }
    setActiveJobId(null);
    resetForm();
    onClose();
  };

  return {
    activeTab,
    setActiveTab,
    // Tab A state & actions
    selectedFile,
    handleSelectFile,
    handleRemoveFile,
    imgDimensions,
    customName,
    setCustomName,
    saveOriginal,
    setSaveOriginal,
    useManualBounds,
    setUseManualBounds,
    south,
    setSouth,
    north,
    setNorth,
    west,
    setWest,
    east,
    setEast,
    southError,
    northError,
    westError,
    eastError,
    aspectRatioWarning,
    handleFillFromMap,
    errorMessage,
    setErrorMessage,
    isFormValid,
    handleStartImport,
    // Tab B state & actions
    selectedTiffFile,
    handleSelectTiffFile,
    handleRemoveTiffFile,
    isInspectingTiff,
    tiffInspection,
    customNameTiff,
    setCustomNameTiff,
    saveOriginalTiff,
    setSaveOriginalTiff,
    tiffWest,
    setTiffWest,
    tiffSouth,
    setTiffSouth,
    tiffEast,
    setTiffEast,
    tiffNorth,
    setTiffNorth,
    tiffSouthError,
    tiffNorthError,
    tiffWestError,
    tiffEastError,
    isBboxEdited,
    handleResetToDetectedBbox,
    handleFillTiffFromMap,
    tiffError,
    setTiffError,
    isTiffFormValid,
    handleStartImportTiff,
    // Async job & common
    activeJobId,
    setActiveJobId,
    isStartingJob,
    handleJobSuccess,
    handleClose,
  };
}
