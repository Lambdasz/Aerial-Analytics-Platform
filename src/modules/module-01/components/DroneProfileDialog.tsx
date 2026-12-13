import { useCallback, useMemo, useState, type FC } from "react";
import {
  Button,
  Callout,
  Dialog,
  FormGroup,
  Icon,
  InputGroup,
  Intent,
  Radio,
  RadioGroup,
  Tag,
  TextArea,
  type IconName,
} from "@blueprintjs/core";
import { useI18n, type MessageKey, type TFunction } from "../../../lib/i18n";
import { commandErrorMessage, isCommandError, type Session } from "../sessionCommands";
import {
  applyDroneProfilesToSession,
  buildDroneContribution,
  buildDroneFeedback,
  buildDronePrompt,
  deleteDroneProfile,
  listDroneContributions,
  listSessionDrones,
  previewDroneRecipe,
  queueDroneContribution,
  saveDroneProfile,
  type CheckStatus,
  type ContributorKind,
  type DroneProfile,
  type FeedbackProblem,
  type FootprintPair,
  type RecipeCheck,
  type RecipePreview,
  type SessionDrone,
} from "../droneProfileCommands";
import "./DroneProfileDialog.css";

interface DroneProfileDialogProps {
  isOpen: boolean;
  session: Session;
  onClose: () => void;
  /** Toast + refresh of the session's images. */
  onImagesChanged: (message: string) => Promise<void>;
}

const KIND_KEY = "aap_contributor_kind";
const NAME_KEY = "aap_contributor_name";

type ShareStep = "ask" | "form" | "queued" | "declined" | "later";

const STATUS_INTENT: Record<CheckStatus, Intent> = {
  pass: Intent.SUCCESS,
  skipped: Intent.NONE,
  warn: Intent.WARNING,
  fail: Intent.DANGER,
};

const STATUS_ICON: Record<CheckStatus, IconName> = {
  pass: "tick-circle",
  skipped: "minus",
  warn: "warning-sign",
  fail: "error",
};

function droneLabel(drone: { make: string; model: string }): string {
  return `${drone.make} ${drone.model}`;
}

function droneKey(drone: { make: string; model: string }): string {
  return `${drone.make}\u0000${drone.model}`;
}

function storedKind(): ContributorKind {
  const value = window.localStorage.getItem(KIND_KEY);
  return value === "name" || value === "pseudonym" ? value : "anonymous";
}

/** Localised one-line summary of a check, built from its code and numbers. */
function checkText(check: RecipeCheck, t: TFunction, num: (v: number, d: number) => string) {
  const vars = { count: check.count, total: check.total };
  const value = check.value;
  switch (check.code) {
    case "MATCHING_IMAGES":
      return check.status === "fail"
        ? t("m01.drone.check.noMatching")
        : t("m01.drone.check.matching", vars);
    case "REQUIRED_FIELDS":
      return t("m01.drone.check.required", vars);
    case "HEADING_VS_TRACK":
      if (check.status === "skipped" || value === null) return t("m01.drone.check.headingSkipped");
      return check.status === "pass"
        ? t("m01.drone.check.headingPass", { value: num(value, 0) })
        : t("m01.drone.check.headingWarn", { value: num(value, 0) });
    case "GSD_RANGE":
      return value === null
        ? t("m01.drone.check.gsdMissing")
        : t("m01.drone.check.gsd", { ...vars, value: num(value, 2) });
    case "FOOTPRINT_OVERLAP":
      return check.status === "skipped" || value === null
        ? t("m01.drone.check.overlapSkipped")
        : t("m01.drone.check.overlap", { value: num(value * 100, 0) });
    case "STEP_NOTES":
      return check.status === "pass"
        ? t("m01.drone.check.notesPass")
        : t("m01.drone.check.notesWarn", { count: check.total - check.count, total: check.total });
  }
}

async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

/** Camera footprints before (dashed) and after (solid) the recipe, north up. */
const FootprintMap: FC<{ footprints: FootprintPair[] }> = ({ footprints }) => {
  const box = useMemo(() => {
    let reach = 1;
    for (const pair of footprints) {
      for (const fp of [pair.before, pair.after]) {
        if (fp) reach = Math.max(reach, Math.hypot(fp.widthM, fp.heightM) / 2);
      }
    }
    const xs = footprints.map((p) => p.x);
    const ys = footprints.map((p) => -p.y);
    const minX = Math.min(...xs) - reach;
    const minY = Math.min(...ys) - reach;
    const width = Math.max(...xs) + reach - minX;
    const height = Math.max(...ys) + reach - minY;
    return `${minX} ${minY} ${width} ${height}`;
  }, [footprints]);

  return (
    <svg className="m1-drone-map" viewBox={box} preserveAspectRatio="xMidYMid meet" role="img">
      {footprints.map((pair, index) => (
        <g key={index} transform={`translate(${pair.x} ${-pair.y})`}>
          {pair.before && (
            <rect
              className="m1-drone-map__before"
              x={-pair.before.widthM / 2}
              y={-pair.before.heightM / 2}
              width={pair.before.widthM}
              height={pair.before.heightM}
              transform={`rotate(${pair.before.headingDeg})`}
              vectorEffect="non-scaling-stroke"
            />
          )}
          {pair.after && (
            <rect
              className="m1-drone-map__after"
              x={-pair.after.widthM / 2}
              y={-pair.after.heightM / 2}
              width={pair.after.widthM}
              height={pair.after.heightM}
              transform={`rotate(${pair.after.headingDeg})`}
              vectorEffect="non-scaling-stroke"
            />
          )}
          <circle className="m1-drone-map__camera" r={1} vectorEffect="non-scaling-stroke" />
        </g>
      ))}
    </svg>
  );
};

export const DroneProfileDialog: FC<DroneProfileDialogProps> = ({
  isOpen,
  session,
  onClose,
  onImagesChanged,
}) => {
  const { t, formatNumber } = useI18n();
  const num = useCallback(
    (value: number, digits: number) =>
      formatNumber(value, { maximumFractionDigits: digits, minimumFractionDigits: 0 }),
    [formatNumber],
  );

  const [drones, setDrones] = useState<SessionDrone[] | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [selectedKey, setSelectedKey] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);

  const [prompt, setPrompt] = useState<string | null>(null);
  const [promptCopied, setPromptCopied] = useState(false);
  const [recipeText, setRecipeText] = useState("");
  const [preview, setPreview] = useState<RecipePreview | null>(null);
  const [recipeError, setRecipeError] = useState<FeedbackProblem | null>(null);
  const [feedbackCopied, setFeedbackCopied] = useState(false);

  const [savedProfile, setSavedProfile] = useState<DroneProfile | null>(null);
  const [shareStep, setShareStep] = useState<ShareStep>("ask");
  const [kind, setKind] = useState<ContributorKind>(storedKind);
  const [name, setName] = useState(() => window.localStorage.getItem(NAME_KEY) ?? "");
  const [payload, setPayload] = useState<{ yaml: string; credit: string | null } | null>(null);
  const [queuedCount, setQueuedCount] = useState(0);

  const selected = useMemo(
    () => drones?.find((drone) => droneKey(drone) === selectedKey) ?? null,
    [drones, selectedKey],
  );

  /** Selects a drone and starts its panel over, prefilled with its stored recipe. */
  const selectDrone = useCallback((drone: SessionDrone | null) => {
    setSelectedKey(drone ? droneKey(drone) : null);
    setPrompt(null);
    setPromptCopied(false);
    setPreview(null);
    setRecipeError(null);
    setSavedProfile(null);
    setShareStep("ask");
    setPayload(null);
    setRecipeText(drone?.profile?.recipeYaml ?? "");
  }, []);

  /** Reloads the drones; `keep` stays selected (panel untouched) while it exists. */
  const refreshDrones = useCallback(
    async (keep: string | null) => {
      try {
        const list = await listSessionDrones(session.id);
        setDrones(list);
        setLoadError(null);
        if (!(keep !== null && list.some((d) => droneKey(d) === keep))) {
          selectDrone(list[0] ?? null);
        }
        setQueuedCount((await listDroneContributions()).length);
      } catch (err) {
        setLoadError(commandErrorMessage(err));
      }
    },
    [session.id, selectDrone],
  );

  const run = (work: () => Promise<void>) => {
    setBusy(true);
    setNotice(null);
    void work().finally(() => setBusy(false));
  };

  const handleCopyPrompt = () =>
    run(async () => {
      if (!selected) return;
      try {
        const yaml = await buildDronePrompt(session.id, selected.make, selected.model);
        setPrompt(yaml);
        const ok = await copyText(yaml);
        setPromptCopied(ok);
        if (!ok) setNotice(t("m01.drone.copyFailed"));
      } catch (err) {
        setNotice(commandErrorMessage(err));
      }
    });

  const handleCheck = () =>
    run(async () => {
      setPreview(null);
      setRecipeError(null);
      setFeedbackCopied(false);
      setSavedProfile(null);
      setShareStep("ask");
      setPayload(null);
      try {
        setPreview(await previewDroneRecipe(session.id, recipeText));
      } catch (err) {
        setRecipeError(
          isCommandError(err)
            ? { code: err.code, message: err.message }
            : { code: "UNEXPECTED", message: commandErrorMessage(err) },
        );
      }
    });

  const problems: FeedbackProblem[] = useMemo(() => {
    if (recipeError) return [recipeError];
    return (preview?.checks ?? [])
      .filter((check) => check.status === "warn" || check.status === "fail")
      .map((check) => ({ code: check.code, message: check.message }));
  }, [preview, recipeError]);

  const handleCopyFeedback = () =>
    run(async () => {
      const yaml = await buildDroneFeedback(problems, recipeText);
      const ok = await copyText(yaml);
      setFeedbackCopied(ok);
      if (!ok) setNotice(t("m01.drone.copyFailed"));
    });

  const handleSave = () =>
    run(async () => {
      if (!preview || !selected) return;
      try {
        const profile = await saveDroneProfile(recipeText);
        const report = await applyDroneProfilesToSession(session.id);
        setSavedProfile(profile);
        const drone = droneLabel(profile);
        await onImagesChanged(
          report.unreadable > 0
            ? t("m01.drone.savedUnreadable", {
                drone,
                updated: report.updated,
                unreadable: report.unreadable,
              })
            : t("m01.drone.saved", { drone, updated: report.updated }),
        );
        await refreshDrones(selectedKey);
      } catch (err) {
        setNotice(commandErrorMessage(err));
      }
    });

  const handleDeleteProfile = () =>
    run(async () => {
      if (!selected?.profile) return;
      try {
        await deleteDroneProfile(selected.profile.id);
        setNotice(t("m01.drone.profileDeleted", { drone: droneLabel(selected) }));
        setRecipeText("");
        setPreview(null);
        setSavedProfile(null);
        await refreshDrones(selectedKey);
      } catch (err) {
        setNotice(commandErrorMessage(err));
      }
    });

  const contributionRequest = () =>
    preview && savedProfile
      ? {
          sessionId: session.id,
          profileId: savedProfile.id,
          contributorKind: kind,
          contributorName: kind === "anonymous" ? null : name,
          stats: preview.stats,
        }
      : null;

  const handlePreviewPayload = () =>
    run(async () => {
      const request = contributionRequest();
      if (!request) return;
      try {
        const result = await buildDroneContribution(request);
        setPayload({ yaml: result.payloadYaml, credit: result.credit });
        window.localStorage.setItem(KIND_KEY, kind);
        window.localStorage.setItem(NAME_KEY, name);
      } catch (err) {
        setPayload(null);
        setNotice(commandErrorMessage(err));
      }
    });

  const handleQueue = () =>
    run(async () => {
      const request = contributionRequest();
      if (!request || !preview) return;
      try {
        await queueDroneContribution(request, preview.status);
        setShareStep("queued");
        setQueuedCount((await listDroneContributions()).length);
      } catch (err) {
        setNotice(commandErrorMessage(err));
      }
    });

  const canSave = preview !== null && preview.status !== "fail" && !busy;
  const canShare = savedProfile !== null && preview !== null && preview.status !== "fail";

  return (
    <Dialog
      isOpen={isOpen}
      onClose={onClose}
      onOpening={() => void refreshDrones(null)}
      title={t("m01.drone.title")}
      className="m1-custom-dialog m1-drone-dialog"
      portalClassName="m1-dialog-portal"
      canEscapeKeyClose={!busy}
      canOutsideClickClose={!busy}
    >
      <div className="m1-dialog-content m1-drone">
        <p className="m1-drone__intro">{t("m01.drone.intro")}</p>

        {loadError && <Callout intent={Intent.DANGER}>{loadError}</Callout>}
        {!loadError && drones === null && <p>{t("m01.drone.loading")}</p>}
        {drones !== null && drones.length === 0 && <p>{t("m01.drone.none")}</p>}

        {drones !== null && drones.length > 0 && (
          <ul className="m1-drone__list">
            {drones.map((drone) => (
              <li key={droneKey(drone)}>
                <button
                  type="button"
                  className={`m1-drone__item${droneKey(drone) === selectedKey ? " is-selected" : ""}`}
                  onClick={() => selectDrone(drone)}
                  disabled={busy}
                >
                  <span className="m1-drone__name">{droneLabel(drone)}</span>
                  <span className="m1-drone__meta">
                    {t("m01.drone.images", { count: drone.imageCount })}
                    {" · "}
                    {t("m01.drone.missing", {
                      heading: drone.missingHeading,
                      altitude: drone.missingRelativeAltitude,
                      gsd: drone.missingGsd,
                    })}
                  </span>
                  <Tag minimal intent={drone.profile ? Intent.SUCCESS : Intent.NONE}>
                    {drone.profile ? t("m01.drone.hasProfile") : t("m01.drone.noProfile")}
                  </Tag>
                </button>
              </li>
            ))}
          </ul>
        )}

        {notice && <Callout intent={Intent.PRIMARY}>{notice}</Callout>}

        {selected && (
          <>
            {selected.profile && (
              <div className="m1-drone__row">
                <Button
                  small
                  minimal
                  intent={Intent.DANGER}
                  icon="trash"
                  text={t("m01.drone.deleteProfile")}
                  onClick={handleDeleteProfile}
                  disabled={busy}
                />
              </div>
            )}

            <section className="m1-drone__step">
              <h3>{t("m01.drone.step1")}</h3>
              <p className="m1-drone__help">{t("m01.drone.step1Help")}</p>
              <Button
                icon={promptCopied ? "tick" : "clipboard"}
                text={promptCopied ? t("m01.drone.copied") : t("m01.drone.copyPrompt")}
                onClick={handleCopyPrompt}
                disabled={busy}
              />
              {prompt && <pre className="m1-drone__yaml">{prompt}</pre>}
            </section>

            <section className="m1-drone__step">
              <h3>{t("m01.drone.step2")}</h3>
              <p className="m1-drone__help">{t("m01.drone.step2Help")}</p>
              <TextArea
                className="m1-drone__recipe"
                fill
                rows={10}
                value={recipeText}
                placeholder={t("m01.drone.recipePlaceholder")}
                onChange={(e) => setRecipeText(e.target.value)}
                spellCheck={false}
                disabled={busy}
              />
              <Button
                intent={Intent.PRIMARY}
                text={t("m01.drone.check")}
                onClick={handleCheck}
                disabled={busy || recipeText.trim() === ""}
              />
              {recipeError && (
                <Callout intent={Intent.DANGER} title={t("m01.drone.rejected")}>
                  <p>{commandErrorMessage(recipeError)}</p>
                </Callout>
              )}
            </section>

            {preview && (
              <section className="m1-drone__step">
                <h3>{t("m01.drone.step3")}</h3>
                <Callout intent={STATUS_INTENT[preview.status]}>
                  {t(`m01.drone.status.${preview.status}` as MessageKey)}{" "}
                  {t("m01.drone.tried", {
                    sampled: preview.sampledImages,
                    matched: preview.matchedImages,
                  })}
                </Callout>
                <ul className="m1-drone__checks">
                  {preview.checks.map((check) => (
                    <li key={check.code}>
                      <Icon icon={STATUS_ICON[check.status]} intent={STATUS_INTENT[check.status]} />
                      <div>
                        <strong>{t(`m01.drone.checkTitle.${check.code}` as MessageKey)}</strong>
                        <p>{checkText(check, t, num)}</p>
                      </div>
                    </li>
                  ))}
                </ul>
                {preview.notes.length > 0 && (
                  <>
                    <h4>{t("m01.drone.notes")}</h4>
                    <ul className="m1-drone__notes">
                      {preview.notes.map((note) => (
                        <li key={`${note.step}-${note.code}-${note.detail}`}>
                          {t("m01.drone.noteRow", {
                            step: note.step,
                            reason: t(`m01.drone.note.${note.code}` as MessageKey),
                            detail: note.detail,
                            images: note.images,
                          })}
                        </li>
                      ))}
                    </ul>
                  </>
                )}
                <h4>{t("m01.drone.footprints")}</h4>
                {preview.footprints.length > 0 ? (
                  <FootprintMap footprints={preview.footprints} />
                ) : (
                  <p className="m1-drone__help">{t("m01.drone.noFootprints")}</p>
                )}
              </section>
            )}

            {(recipeError || problems.length > 0) && (
              <div className="m1-drone__row">
                <Button
                  icon={feedbackCopied ? "tick" : "clipboard"}
                  text={feedbackCopied ? t("m01.drone.copied") : t("m01.drone.copyFeedback")}
                  onClick={handleCopyFeedback}
                  disabled={busy}
                />
              </div>
            )}

            {preview && !savedProfile && (
              <div className="m1-drone__row">
                <Button
                  intent={Intent.SUCCESS}
                  icon="floppy-disk"
                  text={t("m01.drone.save")}
                  onClick={handleSave}
                  disabled={!canSave}
                />
              </div>
            )}

            {savedProfile && preview?.status === "fail" && (
              <Callout intent={Intent.WARNING}>{t("m01.drone.share.blocked")}</Callout>
            )}

            {canShare && (
              <section className="m1-drone__step">
                <h3>{t("m01.drone.share.title")}</h3>
                <p className="m1-drone__help">{t("m01.drone.share.help")}</p>
                {shareStep === "ask" && (
                  <div className="m1-drone__row">
                    <Button
                      intent={Intent.PRIMARY}
                      text={t("m01.drone.share.yes")}
                      onClick={() => setShareStep("form")}
                    />
                    <Button
                      text={t("m01.drone.share.no")}
                      onClick={() => setShareStep("declined")}
                    />
                    <Button
                      minimal
                      text={t("m01.drone.share.later")}
                      onClick={() => setShareStep("later")}
                    />
                  </div>
                )}
                {shareStep === "declined" && <p>{t("m01.drone.share.declined")}</p>}
                {shareStep === "form" && (
                  <>
                    <RadioGroup
                      label={t("m01.drone.share.credit")}
                      selectedValue={kind}
                      onChange={(e) => {
                        setKind(e.currentTarget.value as ContributorKind);
                        setPayload(null);
                      }}
                      inline
                    >
                      <Radio value="anonymous" label={t("m01.drone.share.anonymous")} />
                      <Radio value="name" label={t("m01.drone.share.name")} />
                      <Radio value="pseudonym" label={t("m01.drone.share.pseudonym")} />
                    </RadioGroup>
                    {kind !== "anonymous" && (
                      <FormGroup helperText={t("m01.drone.share.permanent")}>
                        <InputGroup
                          value={name}
                          maxLength={60}
                          placeholder={t("m01.drone.share.namePlaceholder")}
                          onChange={(e) => {
                            setName(e.target.value);
                            setPayload(null);
                          }}
                        />
                      </FormGroup>
                    )}
                    <div className="m1-drone__row">
                      <Button
                        icon="eye-open"
                        text={t("m01.drone.share.preview")}
                        onClick={handlePreviewPayload}
                        disabled={busy}
                      />
                    </div>
                    {payload && (
                      <>
                        {payload.credit && (
                          <p>{t("m01.drone.share.cleaned", { name: payload.credit })}</p>
                        )}
                        <h4>{t("m01.drone.share.payload")}</h4>
                        <pre className="m1-drone__yaml">{payload.yaml}</pre>
                        <div className="m1-drone__row">
                          <Button
                            intent={Intent.PRIMARY}
                            icon="send-message"
                            text={t("m01.drone.share.queue")}
                            onClick={handleQueue}
                            disabled={busy}
                          />
                        </div>
                      </>
                    )}
                  </>
                )}
                {shareStep === "queued" && (
                  <>
                    <Callout intent={Intent.SUCCESS}>{t("m01.drone.share.queued")}</Callout>
                    {payload && (
                      <div className="m1-drone__row">
                        <Button
                          icon="clipboard"
                          text={t("m01.drone.share.copyPayload")}
                          onClick={() => void copyText(payload.yaml)}
                        />
                      </div>
                    )}
                  </>
                )}
              </section>
            )}

            {queuedCount > 0 && (
              <p className="m1-drone__help">
                {t("m01.drone.share.queueCount", { count: queuedCount })}
              </p>
            )}
          </>
        )}
      </div>
      <div className="m1-dialog-footer">
        <Button text={t("common.close")} onClick={onClose} disabled={busy} />
      </div>
    </Dialog>
  );
};
