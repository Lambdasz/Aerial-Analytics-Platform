import React from "react";
import type { FieldDef } from "../../types/spatialResult";
import type { LayerPayload } from "../../types/map";
import { FeatureValuesEditor } from "../FeatureValuesEditor";
import { useI18n } from "../../../../lib/i18n";

interface SpResultValuesTabProps {
  layerDetail: LayerPayload | null;
  fields: FieldDef[];
  selectedIndex: number;
  onSelectIndex: (index: number) => void;
  draftSets: Map<number, Record<string, unknown>>;
  onUpdateValue: (featureIndex: number, key: string, value: unknown) => void;
}

export const SpResultValuesTab: React.FC<SpResultValuesTabProps> = ({
  layerDetail,
  fields,
  selectedIndex,
  onSelectIndex,
  draftSets,
  onUpdateValue,
}) => {
  const { t } = useI18n();
  return (
    <div
      style={{
        display: "flex",
        flexDirection: "column",
        gap: "20px",
      }}
    >
      {layerDetail && layerDetail.spatial_results.length > 0 ? (
        <FeatureValuesEditor
          features={layerDetail.spatial_results}
          fields={fields}
          selectedIndex={selectedIndex}
          onSelectIndex={onSelectIndex}
          draftSets={draftSets}
          onUpdateValue={onUpdateValue}
        />
      ) : (
        <div
          style={{
            textAlign: "center",
            padding: "40px 20px",
            color: "var(--text-muted)",
            fontSize: "13px",
            background: "var(--surface-muted)",
            borderRadius: "12px",
          }}
        >
          {t("m03.sp.noFeatures")}
        </div>
      )}
    </div>
  );
};
