import React, { useState } from "react";
import {
  Dialog,
  Button,
  HTMLSelect,
  InputGroup,
  Switch,
  Tag,
  Spinner,
  NonIdealState,
} from "@blueprintjs/core";
import type { PluginDetailsDto, ParameterDefinition } from "../types/plugin";
import { useI18n } from "../lib/i18n";
import { formatRawYaml } from "./yamlFormat";

export type ContractGroup = "metadata" | "parameter" | "input" | "output";

export interface PluginContractModalProps {
  isOpen: boolean;
  onClose: () => void;
  details: PluginDetailsDto | null;
  isLoading: boolean;
}

interface ContractPropertyRowProps {
  label: string;
  propKey?: string;
  badge?: string;
  control: React.ReactNode;
  description?: string;
}

const ContractPropertyRow: React.FC<ContractPropertyRowProps> = ({
  label,
  propKey,
  badge,
  control,
  description,
}) => {
  return (
    <div className="contract-prop-row">
      <div className="contract-prop-label-col">
        <div className="contract-prop-label">{label}</div>
        <div className="contract-prop-meta">
          {propKey && <code className="contract-prop-key">{propKey}</code>}
          {badge && (
            <Tag minimal round className="contract-prop-badge">
              {badge}
            </Tag>
          )}
        </div>
      </div>
      <div className="contract-prop-value-col">
        <div className="contract-prop-control">{control}</div>
        {description && <div className="contract-prop-description">{description}</div>}
      </div>
    </div>
  );
};

function formatUnknownValue(val: unknown): string {
  if (val === undefined || val === null) return "";
  if (typeof val === "string") return val;
  if (typeof val === "number" || typeof val === "boolean") return val.toString();
  if (Array.isArray(val)) return val.map(formatUnknownValue).join(", ");
  try {
    return JSON.stringify(val);
  } catch {
    return "";
  }
}

export const PluginContractModal: React.FC<PluginContractModalProps> = ({
  isOpen,
  onClose,
  details,
  isLoading,
}) => {
  const { t } = useI18n();
  const [activeGroup, setActiveGroup] = useState<ContractGroup>("metadata");
  const [showRawYaml, setShowRawYaml] = useState<boolean>(false);

  const groupOptions = [
    { value: "metadata", label: t("plugins.contract.group.metadata") },
    { value: "parameter", label: t("plugins.contract.group.parameter") },
    { value: "input", label: t("plugins.contract.group.input") },
    { value: "output", label: t("plugins.contract.group.output") },
  ];

  // Helper to extract parameters array safely
  const getParametersList = (): ParameterDefinition[] => {
    if (!details?.parameters) return [];
    const raw = details.parameters;
    if (Array.isArray(raw)) {
      return raw;
    }
    if (typeof raw === "object" && raw !== null && "parameters" in raw) {
      const p = (raw as { parameters?: ParameterDefinition[] }).parameters;
      if (Array.isArray(p)) return p;
    }
    return [];
  };

  const renderMetadataGroup = () => {
    if (!details) return null;
    const meta = details.manifest.metadata;
    const runtime = details.manifest.runtime;
    const execution = details.manifest.execution;

    return (
      <div className="contract-group-content">
        <ContractPropertyRow
          label={t("plugins.contract.pluginName")}
          propKey="name"
          badge="string"
          control={<InputGroup readOnly value={meta.name} fill />}
          description={t("plugins.contract.desc.displayNameOfTheAnalytical")}
        />
        <ContractPropertyRow
          label={t("plugins.contract.pluginId")}
          propKey="id"
          badge="string"
          control={<InputGroup readOnly value={meta.id} fill />}
          description={t("plugins.contract.desc.uniqueSystemIdentifierAcrossThe")}
        />
        <ContractPropertyRow
          label={t("plugins.contract.version")}
          propKey="version"
          badge="semver"
          control={<InputGroup readOnly value={meta.version} fill />}
          description={t("plugins.contract.desc.semanticVersionOfTheInstalled")}
        />
        <ContractPropertyRow
          label={t("plugins.contract.category")}
          propKey="category"
          badge="string"
          control={
            <InputGroup readOnly value={meta.category ?? t("plugins.details.general")} fill />
          }
          description={t("plugins.contract.desc.functionalClassificationCategoryInThe")}
        />
        <ContractPropertyRow
          label={t("plugins.contract.authorMaintainer")}
          propKey="author"
          badge="string"
          control={<InputGroup readOnly value={meta.author ?? t("common.unknown")} fill />}
          description={t("plugins.contract.desc.developerOrganizationOrResearchTeam")}
        />
        <ContractPropertyRow
          label={t("plugins.contract.license")}
          propKey="license"
          badge="string"
          control={
            <InputGroup readOnly value={meta.license ?? t("plugins.contract.notSpecified")} fill />
          }
          description={t("plugins.contract.desc.softwareLicenseAgreementGoverningUse")}
        />
        <ContractPropertyRow
          label={t("plugins.contract.description")}
          propKey="description"
          badge="string"
          control={<InputGroup readOnly value={meta.description} fill />}
          description={t("plugins.contract.desc.highLevelDescriptionOfAlgorithms")}
        />
        {meta.tags && meta.tags.length > 0 && (
          <ContractPropertyRow
            label={t("plugins.contract.tags")}
            propKey="tags"
            badge="array"
            control={<InputGroup readOnly value={meta.tags.join(", ")} fill />}
            description={t("plugins.contract.desc.searchableKeywordIndexingTags")}
          />
        )}
        <ContractPropertyRow
          label={t("plugins.contract.minCoreVersion")}
          propKey="min_core_version"
          badge="string"
          control={<InputGroup readOnly value={meta.min_core_version ?? t("common.none")} fill />}
          description={t("plugins.contract.desc.minimumVersionOfTheHost")}
        />
        <ContractPropertyRow
          label={t("plugins.contract.runtimeEnvironment")}
          propKey="runtime.type"
          badge={runtime.type}
          control={<InputGroup readOnly value={runtime.type} fill />}
          description={t("plugins.contract.desc.executionRuntimeEnvironmentForRunning")}
        />
        <ContractPropertyRow
          label={t("plugins.contract.entrypoint")}
          propKey="runtime.entrypoint"
          badge="path"
          control={<InputGroup readOnly value={runtime.entrypoint} fill />}
          description={t("plugins.contract.desc.relativePathToExecutableBinary")}
        />
        {runtime.healthcheck_flag && (
          <ContractPropertyRow
            label={t("plugins.contract.healthcheckFlag")}
            propKey="runtime.healthcheck_flag"
            badge="cli"
            control={<InputGroup readOnly value={runtime.healthcheck_flag} fill />}
            description={t("plugins.contract.desc.cliFlagExecutedDuringPre")}
          />
        )}
        {runtime.dependencies_file && (
          <ContractPropertyRow
            label={t("plugins.contract.dependenciesManifest")}
            propKey="runtime.dependencies_file"
            badge="path"
            control={<InputGroup readOnly value={runtime.dependencies_file} fill />}
            description={t("plugins.contract.desc.declaredEnvironmentOrPackageDependencies")}
          />
        )}
        <ContractPropertyRow
          label={t("plugins.contract.executionTimeout")}
          propKey="execution.timeout_seconds"
          badge="seconds"
          control={
            <InputGroup
              readOnly
              value={t("plugins.contract.seconds", { count: execution?.timeout_seconds ?? 60 })}
              fill
            />
          }
          description={t("plugins.contract.desc.maximumDurationTheSupervisorPermits")}
        />
        <ContractPropertyRow
          label={t("plugins.contract.concurrencyPolicy")}
          propKey="execution.concurrency"
          badge="policy"
          control={<InputGroup readOnly value={execution?.concurrency ?? "sequential"} fill />}
          description={t("plugins.contract.desc.executionConcurrencyPolicySequentialOr")}
        />
        <ContractPropertyRow
          label={t("plugins.contract.installationDirectory")}
          propKey="install_path"
          badge="path"
          control={<InputGroup readOnly value={details.install_path} fill />}
          description={t("plugins.contract.desc.absolutePathToThePlugin")}
        />
        <ContractPropertyRow
          label={t("plugins.contract.status")}
          propKey="enabled"
          badge="boolean"
          control={
            <Switch
              disabled
              checked={details.enabled}
              label={
                details.enabled ? t("plugins.contract.enabled") : t("plugins.contract.disabled")
              }
              style={{ marginBottom: 0 }}
            />
          }
          description={t("plugins.contract.desc.whetherThisPluginIsActive")}
        />
      </div>
    );
  };

  const renderParameterGroup = () => {
    const params = getParametersList();

    if (params.length === 0) {
      return (
        <NonIdealState
          icon="document"
          title={t("plugins.config.noParamsTitle")}
          description={t("plugins.config.noParamsDescription")}
        />
      );
    }

    return (
      <div className="contract-group-content">
        {params.map((param) => {
          let controlNode: React.ReactNode;
          const defaultValue = param.default;
          const defaultStr = formatUnknownValue(defaultValue);

          if (param.type === "select") {
            const options = param.options ?? (defaultStr ? [defaultStr] : []);
            controlNode = (
              <HTMLSelect
                disabled
                fill
                value={defaultStr}
                options={options.map((opt) => ({ label: opt, value: opt }))}
              />
            );
          } else if (param.type === "number") {
            const hasRange = param.min !== undefined || param.max !== undefined;
            const rangeText = hasRange
              ? `min: ${param.min ?? "—"}, max: ${param.max ?? "—"}, step: ${param.step ?? 1}`
              : undefined;
            controlNode = (
              <InputGroup
                readOnly
                fill
                value={defaultStr}
                rightElement={
                  rangeText ? (
                    <Tag minimal round style={{ marginRight: 6 }}>
                      {rangeText}
                    </Tag>
                  ) : undefined
                }
              />
            );
          } else if (param.type === "boolean") {
            controlNode = (
              <Switch
                disabled
                checked={Boolean(defaultValue)}
                label={
                  defaultValue
                    ? t("plugins.contract.defaultTrue")
                    : t("plugins.contract.defaultFalse")
                }
                style={{ marginBottom: 0 }}
              />
            );
          } else {
            controlNode = (
              <InputGroup
                readOnly
                fill
                value={defaultStr}
                placeholder={t("plugins.contract.emptyString")}
              />
            );
          }

          return (
            <ContractPropertyRow
              key={param.name}
              label={param.label || param.name}
              propKey={param.name}
              badge={param.type}
              control={controlNode}
              description={param.description}
            />
          );
        })}
      </div>
    );
  };

  const renderInputGroup = () => {
    if (!details?.inputs) return null;
    const inputs = details.inputs;

    const granularity =
      typeof inputs.granularity === "string" ? inputs.granularity : "single_image";
    const mimeTypes = Array.isArray(inputs.supported_mime_types)
      ? inputs.supported_mime_types.map(formatUnknownValue).join(", ")
      : typeof inputs.supported_mime_types === "string"
        ? inputs.supported_mime_types
        : "image/jpeg, image/png";
    const reqMeta =
      Array.isArray(inputs.requires_metadata) && inputs.requires_metadata.length > 0
        ? inputs.requires_metadata.map(formatUnknownValue).join(", ")
        : t("common.none");
    const optMeta =
      Array.isArray(inputs.optional_metadata) && inputs.optional_metadata.length > 0
        ? inputs.optional_metadata.map(formatUnknownValue).join(", ")
        : t("common.none");
    const supportsAoi = Boolean(inputs.supports_aoi);
    const aoiFormat = typeof inputs.aoi_format === "string" ? inputs.aoi_format : t("common.none");

    return (
      <div className="contract-group-content">
        <ContractPropertyRow
          label={t("plugins.contract.executionGranularity")}
          propKey="granularity"
          badge="string"
          control={<InputGroup readOnly value={granularity} fill />}
          description={t("plugins.contract.desc.scopeOfAnalysisExecutedPer")}
        />
        <ContractPropertyRow
          label={t("plugins.contract.supportedMimeTypes")}
          propKey="supported_mime_types"
          badge="array"
          control={<InputGroup readOnly value={mimeTypes} fill />}
          description={t("plugins.contract.desc.rasterImageFormatsAcceptedBy")}
        />
        <ContractPropertyRow
          label={t("plugins.contract.requiredMetadata")}
          propKey="requires_metadata"
          badge="array"
          control={<InputGroup readOnly value={reqMeta} fill />}
          description={t("plugins.contract.desc.mandatoryMetadataTagsEG")}
        />
        <ContractPropertyRow
          label={t("plugins.contract.optionalMetadata")}
          propKey="optional_metadata"
          badge="array"
          control={<InputGroup readOnly value={optMeta} fill />}
          description={t("plugins.contract.desc.additionalMetadataConsumedIfAvailable")}
        />
        <ContractPropertyRow
          label={t("plugins.contract.areaOfInterestAoi")}
          propKey="supports_aoi"
          badge="boolean"
          control={
            <Switch
              disabled
              checked={supportsAoi}
              label={
                supportsAoi ? t("plugins.contract.supported") : t("plugins.contract.notSupported")
              }
              style={{ marginBottom: 0 }}
            />
          }
          description={t("plugins.contract.desc.whetherAnalysisCanBeClipped")}
        />
        <ContractPropertyRow
          label={t("plugins.contract.aoiGeometryFormat")}
          propKey="aoi_format"
          badge="format"
          control={<InputGroup readOnly value={aoiFormat} fill />}
          description={t("plugins.contract.desc.spatialGeometryFormatExpectedWhen")}
        />
      </div>
    );
  };

  const renderOutputGroup = () => {
    if (!details?.outputs) return null;
    const outputs = details.outputs as {
      metrics?: Array<{
        key: string;
        label: string;
        type: string;
        unit?: string;
        description?: string;
      }>;
      artifacts?: Array<{
        key: string;
        label: string;
        type: string;
        format: string;
        coordinate_system?: string;
        optional?: boolean;
        layer_hint?: {
          layer_type?: string;
          default_opacity?: number;
          color_palette?: string;
          stroke_color?: string;
        };
      }>;
    };

    const metrics = Array.isArray(outputs.metrics) ? outputs.metrics : [];
    const artifacts = Array.isArray(outputs.artifacts) ? outputs.artifacts : [];

    if (metrics.length === 0 && artifacts.length === 0) {
      return (
        <NonIdealState
          icon="document"
          title={t("plugins.contract.noOutputsDefined")}
          description={t("plugins.contract.desc.noOutputs")}
        />
      );
    }

    return (
      <div className="contract-group-content">
        {metrics.length > 0 && (
          <div className="contract-subgroup-section">
            <h5 className="contract-subgroup-title">
              {t("plugins.contract.metrics", { count: metrics.length })}
            </h5>
            {metrics.map((m) => {
              const displayVal = `${t("plugins.contract.dataType", { type: m.type })}${
                m.unit ? ` | ${t("plugins.contract.unit", { unit: m.unit })}` : ""
              }`;
              return (
                <ContractPropertyRow
                  key={m.key}
                  label={m.label || m.key}
                  propKey={m.key}
                  badge={m.type}
                  control={<InputGroup readOnly value={displayVal} fill />}
                  description={m.description || t("plugins.contract.metricFallback")}
                />
              );
            })}
          </div>
        )}

        {artifacts.length > 0 && (
          <div className="contract-subgroup-section" style={{ marginTop: 20 }}>
            <h5 className="contract-subgroup-title">
              {t("plugins.contract.artifacts", { count: artifacts.length })}
            </h5>
            {artifacts.map((a) => {
              const displayVal = `${t("plugins.contract.typeFormat", { type: a.type, format: a.format })}${
                a.coordinate_system ? ` | CRS: ${a.coordinate_system}` : ""
              } | ${a.optional ? t("plugins.contract.optional") : t("plugins.contract.required")}`;

              const hintParts: string[] = [];
              if (a.layer_hint?.layer_type) {
                hintParts.push(t("plugins.contract.layer", { value: a.layer_hint.layer_type }));
              }
              if (a.layer_hint?.color_palette)
                hintParts.push(
                  t("plugins.contract.palette", { value: a.layer_hint.color_palette }),
                );
              if (a.layer_hint?.default_opacity !== undefined) {
                hintParts.push(
                  t("plugins.contract.opacity", { value: String(a.layer_hint.default_opacity) }),
                );
              }
              const hintDesc = hintParts.length > 0 ? hintParts.join(", ") : undefined;

              return (
                <ContractPropertyRow
                  key={a.key}
                  label={a.label || a.key}
                  propKey={a.key}
                  badge={a.type}
                  control={<InputGroup readOnly value={displayVal} fill />}
                  description={hintDesc || t("plugins.contract.artifactFallback")}
                />
              );
            })}
          </div>
        )}
      </div>
    );
  };

  const getRawYamlData = () => {
    if (!details) return {};
    switch (activeGroup) {
      case "metadata":
        return details.manifest;
      case "parameter":
        return details.parameters;
      case "input":
        return details.inputs;
      case "output":
        return details.outputs;
    }
  };

  return (
    <Dialog
      isOpen={isOpen}
      onClose={onClose}
      title={t("plugins.contract.title", { name: details?.manifest.metadata.name ?? "Plugin" })}
      className="contract-inspector-dialog plugin-manager-dialog"
      style={{ width: 780, maxWidth: "95vw" }}
    >
      <div className="bp6-dialog-body" style={{ maxHeight: 520, overflowY: "auto", padding: 18 }}>
        {isLoading || !details ? (
          <div style={{ textAlign: "center", padding: "48px 0" }}>
            <Spinner size={32} />
          </div>
        ) : (
          <div>
            {/* Group Selector Dropdown Toolbar */}
            <div className="contract-toolbar">
              <div className="contract-toolbar-left">
                <span className="contract-toolbar-label">{t("plugins.contract.groupLabel")}</span>
                <HTMLSelect
                  value={activeGroup}
                  onChange={(e) => setActiveGroup(e.currentTarget.value as ContractGroup)}
                  options={groupOptions}
                  className="contract-group-select"
                />
              </div>
              <div className="contract-toolbar-right">
                <Button
                  minimal
                  small
                  icon={showRawYaml ? "form" : "code"}
                  text={
                    showRawYaml ? t("plugins.contract.formatted") : t("plugins.contract.rawYaml")
                  }
                  onClick={() => setShowRawYaml((prev) => !prev)}
                />
              </div>
            </div>

            {/* Main Content Area */}
            {showRawYaml ? (
              <pre className="contract-raw-yaml">{formatRawYaml(getRawYamlData())}</pre>
            ) : (
              <div className="contract-form-view">
                {activeGroup === "metadata" && renderMetadataGroup()}
                {activeGroup === "parameter" && renderParameterGroup()}
                {activeGroup === "input" && renderInputGroup()}
                {activeGroup === "output" && renderOutputGroup()}
              </div>
            )}
          </div>
        )}
      </div>

      <div className="bp6-dialog-footer">
        <div className="bp6-dialog-footer-actions">
          <Button text={t("common.close")} intent="none" onClick={onClose} />
        </div>
      </div>
    </Dialog>
  );
};
