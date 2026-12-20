import { Lock, Plus, RotateCcw, Trash2, X } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { PlansDialog, usePlan } from "./AccountPanel";
import { Art } from "./Art";
import { PageHead } from "./PageHead";
import { TransformIntro } from "./TransformIntro";
import { Select } from "./Select";
import { type SettingKey, type Settings, type Transform, transformDelete, transformSave, transformsList, transformsReset } from "./api";
import { type MessageKey, useT } from "./i18n";
import { TRANSFORM_KEYS } from "./shortcut";
import { useLibraryChanges } from "./library-events";

const NAMES: Record<string, MessageKey> = {
  polish: "transforms.polish",
  formal: "transforms.formal",
  script: "transforms.script",
  alphabet: "transforms.alphabet",
};

const NOTES: Record<string, MessageKey> = {
  polish: "transforms.polishNote",
  formal: "transforms.formalNote",
  script: "transforms.scriptNote",
  alphabet: "transforms.alphabetNote",
};

const MAX_SHORTCUT = 9;

/** Transforms that change the alphabet by rule, with no model: free for everyone. */
const BY_RULE = new Set(["script", "alphabet"]);

/** Every other transform asks a model, which is for paid plans. */
export function needsModel(key: string): boolean {
  return !BY_RULE.has(key);
}

function Shortcut({ digit }: { digit: number | null }) {
  const t = useT();
  if (digit === null) return <span className="transform-keys muted">{t("transforms.noKey")}</span>;
  return (
    <span className="transform-keys">
      {TRANSFORM_KEYS.map((key) => (
        <kbd key={key}>{key}</kbd>
      ))}
      <kbd>{digit}</kbd>
    </span>
  );
}

interface TransformsPageProps {
  current: Settings;
  onChoose: (key: SettingKey, value: string) => void;
}

export function TransformsPage({ current, onChoose }: TransformsPageProps) {
  const t = useT();
  const [transforms, setTransforms] = useState<Transform[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const [editing, setEditing] = useState<Transform | "new" | null>(null);
  const [resetting, setResetting] = useState(false);
  const [intro, setIntro] = useState(false);
  const [plansOpen, setPlansOpen] = useState(false);
  // Edits by a model are for paid plans; the engine and the backend hold Free to the same.
  const locked = usePlan() === "free";

  const refresh = useCallback(() => {
    transformsList()
      .then((next) => {
        setTransforms(next);
        setProblem(null);
      })
      .catch(() => setProblem(t("words.readProblem")));
  }, [t]);

  useEffect(refresh, [refresh]);
  useLibraryChanges(refresh);

  const on = current.transforms_enabled === "on";
  const label = (transform: Transform) => (NAMES[transform.key] ? t(NAMES[transform.key]!) : transform.name);

  const hasOwn = transforms.some((transform) => transform.custom);

  // This deletes what someone wrote, so the first press only asks.
  const reset = async () => {
    if (!resetting) {
      setResetting(true);
      return;
    }
    setResetting(false);
    try {
      await transformsReset();
      refresh();
    } catch {
      setProblem(t("words.saveProblem"));
    }
  };

  return (
    <div className="page-inner narrow">
      <PageHead title={t("nav.transforms")} badge="Beta">
        <span className="opt-in">
          {t("transforms.on")}
          <button type="button" className="toggle" role="switch" aria-checked={on} aria-label={t("transforms.on")} onClick={() => onChoose("transforms_enabled", on ? "off" : "on")} />
        </span>
      </PageHead>
      {problem && (
        <p className="problem" role="alert">
          {problem}
        </p>
      )}
      <section className="banner transforms-banner">
        <Art name="banner-transforms.webp" />
        <h2>{t("transforms.bannerTitle")}</h2>
        <p>{t("transforms.bannerBody")}</p>
        <button type="button" className="btn pulse" onClick={() => setIntro(true)}>
          {t("transforms.tryIt")}
        </button>
      </section>
      {intro && <TransformIntro onTurnOn={() => !on && onChoose("transforms_enabled", "on")} onClose={() => setIntro(false)} />}
      {locked && (
        <div className="style-lock" role="note">
          <Lock size={15} strokeWidth={1.6} />
          <p>{t("transforms.locked")}</p>
          <button type="button" className="btn" onClick={() => setPlansOpen(true)}>
            {t("usage.plans")}
          </button>
        </div>
      )}
      <div className="auto-row">
        <div>
          <h3>{t("transforms.autoTitle")}</h3>
          <p className="muted">{t("transforms.autoBody")}</p>
        </div>
        <div className="auto-controls">
          <Select
            className="wide"
            aria-label={t("transforms.autoTitle")}
            value={locked ? "" : current.transform_auto}
            disabled={locked}
            onChange={(event) => onChoose("transform_auto", event.target.value)}
          >
            <option value="">{t("transforms.autoOff")}</option>
            {transforms
              .filter((transform) => !BY_RULE.has(transform.key))
              .map((transform) => (
                <option key={transform.key} value={transform.key}>
                  {label(transform)}
                </option>
              ))}
          </Select>
        </div>
      </div>
      <div className="mine-head">
        <h2>{t("transforms.mine")}</h2>
        <div className="page-actions">
          <button type="button" className="btn link" disabled={!hasOwn} onBlur={() => setResetting(false)} onClick={() => void reset()}>
            <RotateCcw size={13} strokeWidth={1.6} />
            {t(resetting ? "transforms.resetSure" : "transforms.reset")}
          </button>
          <button type="button" className="btn solid" onClick={() => (locked ? setPlansOpen(true) : setEditing("new"))}>
            {t("transforms.create")}
          </button>
        </div>
      </div>
      <div className="transform-cards">
        {transforms.map((transform) => {
          const paidOnly = locked && needsModel(transform.key);
          return (
            <button
              key={transform.key}
              type="button"
              className="transform-card"
              onClick={() => (paidOnly ? setPlansOpen(true) : transform.custom && setEditing(transform))}
              disabled={!transform.custom && !paidOnly}
            >
              <Shortcut digit={transform.digit} />
              <h3>
                {paidOnly && <Lock size={13} strokeWidth={1.6} aria-label="Plus" />} {label(transform)}
              </h3>
              <p>{NOTES[transform.key] ? t(NOTES[transform.key]!) : transform.prompt}</p>
            </button>
          );
        })}
        <button type="button" className="transform-card" onClick={() => (locked ? setPlansOpen(true) : setEditing("new"))}>
          <span className="round-plus">
            <Plus size={12} strokeWidth={1.8} />
          </span>
          <h3>{t("transforms.createTitle")}</h3>
          <p>{t("transforms.createBody")}</p>
        </button>
      </div>
      {editing && (
        <TransformSheet
          transform={editing === "new" ? null : editing}
          taken={transforms.filter((transform) => transform !== editing).map((transform) => transform.digit)}
          onClose={() => setEditing(null)}
          onSaved={refresh}
        />
      )}
      {plansOpen && <PlansDialog onClose={() => setPlansOpen(false)} />}
    </div>
  );
}

interface TransformSheetProps {
  transform: Transform | null;
  taken: (number | null)[];
  onClose: () => void;
  onSaved: () => void;
}

function TransformSheet({ transform, taken, onClose, onSaved }: TransformSheetProps) {
  const t = useT();
  const [name, setName] = useState(transform?.name ?? "");
  const [digit, setDigit] = useState(transform?.digit ?? null);
  const [prompt, setPrompt] = useState(transform?.prompt ?? "");
  const [problem, setProblem] = useState(false);
  const ready = name.trim() !== "" && prompt.trim() !== "";

  const save = async () => {
    try {
      await transformSave(transform?.key ?? null, name.trim(), digit, prompt.trim());
      onSaved();
      onClose();
    } catch {
      setProblem(true);
    }
  };

  const remove = async () => {
    if (!transform) return;
    try {
      await transformDelete(transform.key);
      onSaved();
      onClose();
    } catch {
      setProblem(true);
    }
  };

  return (
    <div className="scrim" role="dialog" aria-modal="true" aria-label={t("transforms.createTitle")} onClick={(event) => event.target === event.currentTarget && onClose()}>
      <div className="sheet transform-sheet">
        <div className="transform-left">
          <h1>{t("transforms.createTitle")}</h1>
          <p>{t("transforms.createHelp")}</p>
        </div>
        <form
          className="transform-right"
          onSubmit={(event) => {
            event.preventDefault();
            if (ready) void save();
          }}
        >
          <button type="button" className="icon-btn dialog-close" aria-label={t("window.close")} onClick={onClose}>
            <X size={15} strokeWidth={1.6} />
          </button>
          <section className="group">
            <label className="field-label pad">
              {t("transforms.name")}
              <input type="text" className="field" maxLength={40} autoFocus value={name} onChange={(event) => setName(event.target.value)} />
            </label>
          </section>
          <section className="group">
            <label className="field-label pad">
              {t("transforms.shortcut")}
              <Select className="wide-select" value={digit === null ? "" : String(digit)} onChange={(event) => setDigit(event.target.value === "" ? null : Number(event.target.value))}>
                <option value="">{t("transforms.noKey")}</option>
                {Array.from({ length: MAX_SHORTCUT }, (_, index) => index + 1)
                  .filter((value) => !taken.includes(value) || value === transform?.digit)
                  .map((value) => (
                    <option key={value} value={value}>
                      Win + Alt + {value}
                    </option>
                  ))}
              </Select>
            </label>
          </section>
          <section className="group">
            <label className="field-label pad">
              {t("transforms.prompt")}
              <textarea className="field tall" rows={6} maxLength={1000} placeholder={t("transforms.promptHint")} value={prompt} onChange={(event) => setPrompt(event.target.value)} />
            </label>
          </section>
          {problem && (
            <p className="inline-problem" role="alert">
              {t("words.saveProblem")}
            </p>
          )}
          <div className="dialog-actions spread">
            {transform ? (
              <button type="button" className="btn" onClick={() => void remove()}>
                <Trash2 size={13} strokeWidth={1.6} />
                {t("words.delete")}
              </button>
            ) : (
              <span />
            )}
            <button type="submit" className="btn solid" disabled={!ready}>
              {t("dialog.save")}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
