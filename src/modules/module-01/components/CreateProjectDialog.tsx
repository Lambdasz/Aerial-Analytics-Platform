import { useRef, useState, type FC, type FormEvent } from "react";
import { Button, Dialog, FormGroup, InputGroup, Intent } from "@blueprintjs/core";
import { useI18n } from "../../../lib/i18n";
import { commandErrorMessage } from "../sessionCommands";
import { type Project, createProject } from "../projectCommands";

export interface CreateProjectDialogProps {
  isOpen: boolean;
  onClose: () => void;
  onCreated: (project: Project) => void | Promise<void>;
  onError: (message: string) => void;
}

export const CreateProjectDialog: FC<CreateProjectDialogProps> = ({
  isOpen,
  onClose,
  onCreated,
  onError,
}) => {
  const { t } = useI18n();
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [busy, setBusy] = useState(false);
  const nameInputRef = useRef<HTMLInputElement>(null);

  const requestClose = () => {
    if (!busy) onClose();
  };

  const handleSubmit = async (e?: FormEvent) => {
    e?.preventDefault();
    if (!name.trim() || busy) return;
    setBusy(true);
    try {
      const project = await createProject(name.trim(), description.trim() || null);
      onClose();
      await onCreated(project);
    } catch (err) {
      onError(commandErrorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      isOpen={isOpen}
      onClose={requestClose}
      onClosed={() => {
        setName("");
        setDescription("");
      }}
      onOpened={() => nameInputRef.current?.focus()}
      title={t("shell.picker.newProject")}
      className="m1-custom-dialog"
      portalClassName="m1-dialog-portal"
      canEscapeKeyClose={!busy}
      canOutsideClickClose={!busy}
    >
      <form onSubmit={(e) => void handleSubmit(e)}>
        <div className="m1-dialog-content">
          <FormGroup label={t("m01.project.nameLabel")} labelFor="m1-pp-create-name">
            <InputGroup
              id="m1-pp-create-name"
              inputRef={nameInputRef}
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder={t("m01.project.namePlaceholder")}
              disabled={busy}
              required
            />
          </FormGroup>
          <FormGroup
            label={t("m01.project.descriptionLabel")}
            labelInfo={t("m01.optional")}
            labelFor="m1-pp-create-desc"
          >
            <InputGroup
              id="m1-pp-create-desc"
              value={description}
              onChange={(e) => setDescription(e.target.value)}
              placeholder={t("m01.project.descriptionPlaceholder")}
              disabled={busy}
            />
          </FormGroup>
        </div>
        <div className="m1-dialog-footer">
          <Button text={t("common.cancel")} onClick={requestClose} disabled={busy} />
          <Button
            type="submit"
            intent={Intent.PRIMARY}
            text={t("m01.project.create")}
            loading={busy}
            disabled={!name.trim() || busy}
          />
        </div>
      </form>
    </Dialog>
  );
};
