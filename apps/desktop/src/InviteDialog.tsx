import { Check, Copy, X } from "lucide-react";
import { useState } from "react";
import { type Referral, copyText, enterReferral, used } from "./api";
import { useT } from "./i18n";
import { INVITE_TRIGGER } from "./invite";

interface InviteDialogProps {
  info: Referral;
  onChanged: (info: Referral) => void;
  onClose: () => void;
}

/** What inviting friends gives, the link to share, and how far along it is. */
export function InviteDialog({ info, onChanged, onClose }: InviteDialogProps) {
  const t = useT();
  const [copied, setCopied] = useState(false);
  const trial = info.mode === "plus_trial";
  const discount = info.mode === "discount" ? (info.discount ?? { percent: 30, bought: 0, available: 0 }) : null;
  const progress = Math.min(info.qualified, info.trial.friends);

  const copy = async () => {
    try {
      await copyText(info.link);
      used("feature.invite");
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      setCopied(false);
    }
  };

  return (
    <div className="scrim" role="dialog" aria-modal="true" aria-label={t("invite.title")} onClick={(event) => event.target === event.currentTarget && onClose()}>
      <div className="dialog wide invite-dialog">
        <button type="button" className="icon-btn dialog-close" aria-label={t("window.close")} onClick={onClose}>
          <X size={15} strokeWidth={1.6} />
        </button>
        <h2>{t("invite.title")}</h2>
        <p className="muted">
          {discount
            ? t("invite.bodyDiscount", { percent: discount.percent })
            : trial
              ? t("invite.bodyTrial", { words: info.rewardWords, friends: info.trial.friends, days: info.trial.days })
              : t("invite.body", { words: info.rewardWords })}
        </p>

        <div className="invite-link">
          <span className="invite-url" title={info.link}>
            {info.link}
          </span>
          <button type="button" className="btn solid" onClick={() => void copy()}>
            {copied ? <Check size={14} strokeWidth={1.8} /> : <Copy size={14} strokeWidth={1.6} />}
            {copied ? t("invite.copied") : t("invite.copy")}
          </button>
        </div>
        <p className="invite-say">{t("invite.say", { phrase: INVITE_TRIGGER })}</p>

        <dl className="invite-stats">
          <div>
            <dt>{t("invite.invited")}</dt>
            <dd>{info.invited}</dd>
          </div>
          <div>
            <dt>{t(discount ? "invite.bought" : "invite.qualified")}</dt>
            <dd>{discount ? discount.bought : info.qualified}</dd>
          </div>
          <div>
            <dt>{t(discount ? "invite.discounts" : "invite.earned")}</dt>
            <dd>{discount ? discount.available : info.bonusWords}</dd>
          </div>
        </dl>

        {discount && discount.available > 0 && <p className="invite-trial">{t("invite.discountReady", { count: discount.available, percent: discount.percent })}</p>}

        {trial && (
          <div className="invite-trial">
            <p>{info.trial.granted ? t("invite.trialDone", { days: info.trial.days }) : t("invite.trialProgress", { count: progress, friends: info.trial.friends, days: info.trial.days, words: info.trial.words })}</p>
            <div className="invite-steps" aria-hidden="true">
              {Array.from({ length: info.trial.friends }, (_, index) => (
                <span key={index} className={index < progress ? "done" : undefined} />
              ))}
            </div>
          </div>
        )}

        <p className="muted invite-fine">{t(discount ? "invite.fineDiscount" : "invite.fine")}</p>

        {info.canEnterCode && <FriendCode onChanged={onChanged} />}
      </div>
    </div>
  );
}

/** For someone who installed Yozma without the link: a friend's code, typed once in the first days. */
function FriendCode({ onChanged }: { onChanged: (info: Referral) => void }) {
  const t = useT();
  const [code, setCode] = useState("");
  const [waiting, setWaiting] = useState(false);
  const [outcome, setOutcome] = useState<"done" | "invalid" | "problem" | null>(null);

  const apply = async () => {
    setWaiting(true);
    setOutcome(null);
    try {
      const next = await enterReferral(code.trim());
      setCode("");
      setOutcome("done");
      onChanged(next);
    } catch (error) {
      setOutcome(error === "invalid" ? "invalid" : "problem");
    } finally {
      setWaiting(false);
    }
  };

  if (outcome === "done") return <p className="good-note invite-code-done">{t("invite.codeDone")}</p>;

  return (
    <form
      className="invite-code"
      onSubmit={(event) => {
        event.preventDefault();
        if (code.trim() && !waiting) void apply();
      }}
    >
      <h3>{t("invite.codeTitle")}</h3>
      {outcome === "invalid" && <p className="inline-problem">{t("invite.codeInvalid")}</p>}
      {outcome === "problem" && <p className="inline-problem">{t("promo.problem")}</p>}
      <div className="row-actions">
        <input type="text" className="field promo-field" aria-label={t("invite.codeTitle")} placeholder="K7M2QX" maxLength={32} spellCheck={false} autoComplete="off" value={code} onChange={(event) => setCode(event.target.value)} />
        <button type="submit" className="btn soft" disabled={!code.trim() || waiting}>
          {t("promo.apply")}
        </button>
      </div>
    </form>
  );
}
