import { Code, FileText, Lock, type LucideIcon, Mail, MessageSquare, NotebookPen, Sparkles } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { type Settings, openLegalPage, setVoiceDonation } from "./api";
import { type MessageKey, useT } from "./i18n";
import { ROLE_GROUPS, SOURCE_GROUPS, groupOf } from "./setup-flow";
import { Chest, Colleagues, Desk, StringPhone } from "./SetupPictures";
import { USES, answer, keptAnswers } from "./survey";
import { VOICE_CONSENT_VERSION } from "../../../packages/shared/src/plans";

export interface StepProps {
  /** Back and Skip, placed by the setup itself. */
  nav: React.ReactNode;
  onNext: () => void;
}

interface SplitProps {
  nav: React.ReactNode;
  title: React.ReactNode;
  lead?: string;
  children: React.ReactNode;
  footer: React.ReactNode;
  picture: React.ReactNode;
  /** The right side in green, as a banner. */
  bold?: boolean;
}

/** Words on the left, a picture on the right, and one button that stays at the bottom. */
export function Split({ nav, title, lead, children, footer, picture, bold = false }: SplitProps) {
  return (
    <div className="setup-body split">
      <div className="split-left ask">
        {nav}
        <div className="ask-words">
          <h1>{title}</h1>
          {lead && <p className="lead">{lead}</p>}
          {children}
        </div>
        <div className="ask-foot">{footer}</div>
      </div>
      <div className={bold ? "split-right scene bold" : "split-right scene"}>{picture}</div>
    </div>
  );
}

export function NextButton({ label, disabled = false, onNext }: { label?: string; disabled?: boolean; onNext: () => void }) {
  const t = useT();
  return (
    <button type="button" className="btn solid ask-next" data-action="next" disabled={disabled} onClick={onNext}>
      {label ?? t("setup.next")}
    </button>
  );
}

interface GroupedProps extends StepProps {
  title: string;
  lead: string;
  which: string;
  picture: React.ReactNode;
  prefix: "source" | "role";
  options: readonly string[];
  groups: Record<string, readonly string[]>;
  kept: string | null;
  onAnswer: (value: string) => void;
}

/** One answer out of a few, and a second, narrower question under it where the first is a wide one. */
function Grouped({ nav, onNext, title, lead, which, picture, prefix, options, groups, kept, onAnswer }: GroupedProps) {
  const t = useT();
  const [chosen, setChosen] = useState(() => groupOf(groups, kept));
  const [detail, setDetail] = useState(kept);
  const more = chosen ? groups[chosen] : undefined;
  const value = more ? (detail && more.includes(detail) ? detail : null) : chosen;
  const second = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (more) second.current?.scrollIntoView({ block: "end", behavior: "smooth" });
  }, [more]);

  const chips = (values: readonly string[], now: string | null, choose: (value: string) => void, label: string) => (
    <div className="chips" role="radiogroup" aria-label={label}>
      {values.map((one) => (
        <button key={one} type="button" role="radio" aria-checked={now === one} className="chip" onClick={() => choose(one)}>
          {t(`about.${prefix}.${one}` as MessageKey)}
        </button>
      ))}
    </div>
  );

  return (
    <Split
      nav={nav}
      title={title}
      lead={lead}
      picture={picture}
      footer={
        <NextButton
          disabled={value === null}
          onNext={() => {
            if (value) onAnswer(value);
            onNext();
          }}
        />
      }
    >
      {chips(options, chosen, setChosen, lead)}
      {more && (
        <div className="ask-more" key={chosen} ref={second}>
          <h2>{which}</h2>
          {chips(more, detail, setDetail, which)}
        </div>
      )}
    </Split>
  );
}

export function SourceStep({ name, ...step }: StepProps & { name: string | null }) {
  const t = useT();
  return (
    <Grouped
      {...step}
      title={name ? t("setup.welcome", { name }) : t("setup.welcomeAnyone")}
      lead={t("about.sourceTitle")}
      which={t("about.sourceWhich")}
      picture={<StringPhone />}
      prefix="source"
      options={["social", "friend", "search", "event", "other"]}
      groups={SOURCE_GROUPS}
      kept={keptAnswers().source}
      onAnswer={(source) => answer({ source })}
    />
  );
}

export function RoleStep(step: StepProps) {
  const t = useT();
  return (
    <Grouped
      {...step}
      title={t("about.selfTitle")}
      lead={t("about.roleTitle")}
      which={t("about.roleWhich")}
      picture={<Colleagues />}
      prefix="role"
      options={["study", "job", "business", "other"]}
      groups={ROLE_GROUPS}
      kept={keptAnswers().role}
      onAnswer={(role) => answer({ role })}
    />
  );
}

const USE_ICONS: Partial<Record<(typeof USES)[number], LucideIcon>> = { messages: MessageSquare, documents: FileText, email: Mail, ai: Sparkles, code: Code, notes: NotebookPen };

export function UsesStep({ nav, onNext }: StepProps) {
  const t = useT();
  const [uses, setUses] = useState(() => keptAnswers().uses);
  return (
    <Split
      nav={nav}
      title={t("about.typingTitle")}
      lead={t("about.usesBody")}
      picture={<Desk />}
      footer={
        <NextButton
          disabled={uses.length === 0}
          onNext={() => {
            answer({ uses });
            onNext();
          }}
        />
      }
    >
      <div className="chips" role="group" aria-label={t("about.typingTitle")}>
        {USES.map((use) => {
          const Icon = USE_ICONS[use];
          return (
            <button key={use} type="button" role="checkbox" aria-checked={uses.includes(use)} className="chip" onClick={() => setUses((now) => (now.includes(use) ? now.filter((one) => one !== use) : [...now, use]))}>
              {Icon && <Icon size={14} strokeWidth={1.6} />}
              {t(`about.use.${use}`)}
            </button>
          );
        })}
      </div>
    </Split>
  );
}

/**
 * The voice donation question. Nothing is given beforehand: the voice staying here is what is chosen
 * from the start, and giving it takes choosing the other, with all of its terms in sight, and "I agree".
 */
export function DataStep({ nav, current, onNext }: StepProps & { current: Settings }) {
  const t = useT();
  const [gives, setGives] = useState(current.voice_donation === "on");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState(false);

  const proceed = async () => {
    if (gives === (current.voice_donation === "on")) return onNext();
    setBusy(true);
    setProblem(false);
    try {
      await setVoiceDonation(gives, VOICE_CONSENT_VERSION);
      onNext();
    } catch {
      setProblem(true);
      setBusy(false);
    }
  };

  return (
    <Split nav={nav} title={t("data.title")} picture={<Chest />} footer={<NextButton label={gives ? t("donate.agree") : undefined} disabled={busy} onNext={() => void proceed()} />}>
      <div className="data-cards" role="radiogroup" aria-label={t("data.title")}>
        <button type="button" role="radio" aria-checked={!gives} className="data-card" onClick={() => setGives(false)}>
          <b>
            {t("data.keep")}
            <Lock size={14} strokeWidth={1.7} />
          </b>
          <span>{t("data.keepBody")}</span>
        </button>
        <button type="button" role="radio" aria-checked={gives} className="data-card" onClick={() => setGives(true)}>
          <b>{t("data.give")}</b>
          {gives ? (
            <ul>
              <li>{t("donate.what")}</li>
              <li>{t("donate.why")}</li>
              <li>{t("donate.where")}</li>
              <li>{t("data.control")}</li>
            </ul>
          ) : (
            <span>{t("data.giveBody")}</span>
          )}
        </button>
      </div>
      <p className="ask-note">
        {t("data.later")}{" "}
        <button type="button" className="btn link" onClick={() => void openLegalPage("privacy")}>
          {t("setup.readPrivacy")}
        </button>
      </p>
      {problem && (
        <p className="problem" role="alert">
          {t("problem.donate")}
        </p>
      )}
    </Split>
  );
}
