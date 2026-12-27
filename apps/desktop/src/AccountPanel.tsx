import { Check, Plus } from "lucide-react";
import { useCallback, useContext, useEffect, useState } from "react";
import { CONTACT_EMAIL, PLAN_LIMITS, PLAN_PRICE_SOM, PLAN_WORDS } from "../../../packages/shared/src/plans";
import { type Account, type AuthState, type Provider, account, authState, calendarState, cancelSubscription, deleteAccount, meetingState, meetings, openLegalPage, openSalesChat, redeemPromo, signIn, signOut, telegramOpen, telegramSwitch, telegramUnlink } from "./api";
import { type Checkout, buyLabel, checkoutOptions, payable, needsUpgradeConfirmation, openCheckout, refreshProfiles } from "./billing";
import { formatDate, formatNumber, formatQuota } from "./format";
import { type Locale, LocaleContext, type Translate, useT } from "./i18n";
import { setupAt } from "./later";
import { ROLES, USES, answer, keptAnswers } from "./survey";
import { useUpdate } from "./use-update";

/** Only reads local state, so it can run often. */
const STATE_REFRESH_MS = 1500;
/** Goes to the server. The week's words do not need to be more current than this. */
const ACCOUNT_REFRESH_MS = 60_000;
/** Sent when the plan changes, so that the card in the rail does not wait for its next look. */
const ACCOUNT_CHANGED = "yozma-account-changed";

/** The login's state, read often: finishing it happens in the browser, out of our sight. */
export function useAuthState(onProblem: (message: string) => void, t: Translate) {
  const [state, setState] = useState<AuthState | null>(null);

  const read = useCallback(
    () =>
      void authState()
        .then(setState)
        .catch(() => onProblem(t("account.stateProblem"))),
    [onProblem, t],
  );

  useEffect(() => {
    read();
    const timer = setInterval(read, STATE_REFRESH_MS);
    return () => clearInterval(timer);
  }, [read]);

  return { state, read };
}

/** The profile while signed in, kept fresh without hammering the server. */
function useProfile(signedIn: boolean, onProblem: (message: string | null) => void, t: Translate) {
  const [profile, setProfile] = useState<Account | null>(null);

  const refresh = useCallback(async () => {
    try {
      setProfile(await account());
      onProblem(null);
    } catch {
      onProblem(t("account.readProblem"));
    }
  }, [onProblem, t]);

  useEffect(() => {
    if (!signedIn) {
      setProfile(null);
      return;
    }
    void refresh();
    const timer = setInterval(() => void refresh(), ACCOUNT_REFRESH_MS);
    const onChanged = () => void refresh();
    window.addEventListener(ACCOUNT_CHANGED, onChanged);
    return () => {
      clearInterval(timer);
      window.removeEventListener(ACCOUNT_CHANGED, onChanged);
    };
  }, [signedIn, refresh]);

  return profile;
}

const IGNORE = () => {};

/** The plan of whoever is signed in, or `null` while it is not known. */
export function usePlan(): string | null {
  const t = useT();
  const { state } = useAuthState(IGNORE, t);
  return useProfile(state?.signedIn ?? false, IGNORE, t)?.plan ?? null;
}

/** How many words of their own the plan keeps in the dictionary, or `null` for no limit. */
export function useDictionaryLimit(): number | null {
  const t = useT();
  const { state } = useAuthState(IGNORE, t);
  return useProfile(state?.signedIn ?? false, IGNORE, t)?.dictionaryWords ?? null;
}

/** Nothing is left until the week or the month turns. */
function wordsOut(profile: Account): boolean {
  return profile.limitWords !== null && profile.usedWords >= profile.limitWords;
}

/** The week's words in the rail, where the reference keeps its one card. */
/** The owner's announcement and a request to update, above the usage card while they last. */
export function NoticeCard() {
  const t = useT();
  const { state } = useAuthState(IGNORE, t);
  const profile = useProfile(state?.signedIn ?? false, IGNORE, t);
  const { step, percent, update } = useUpdate();
  if (!profile || (!profile.announcement && !profile.updateRequired && profile.waitlistPosition === null)) return null;
  return (
    <section className={profile.announcement?.kind === "maintenance" || profile.updateRequired ? "promo notice warn" : "promo notice"} role="status">
      {profile.waitlistPosition !== null && (
        <>
          <h3>{t("notice.waitlistTitle")}</h3>
          <p>{t("notice.waitlist", { position: profile.waitlistPosition })}</p>
        </>
      )}
      {profile.announcement && <p>{profile.announcement.text}</p>}
      {profile.updateRequired && (
        <>
          <p>{t(step === "failed" ? "notice.updateFailed" : "notice.update")}</p>
          <button type="button" className="btn soft" disabled={step === "working"} onClick={() => void update()}>
            {step === "working" && percent !== null ? t("notice.updateLoading", { percent }) : t("notice.updateNow")}
          </button>
          {step === "failed" && (
            <button type="button" className="btn link" onClick={() => void openLegalPage("download")}>
              {t("notice.updateSite")}
            </button>
          )}
        </>
      )}
    </section>
  );
}

interface SignInButtonsProps {
  loginProblem: AuthState["loginProblem"];
  /** On a dark banner the second button has to stand out the other way round. */
  className?: string;
}

/** The two ways in, the same everywhere. */
export function SignInButtons({ loginProblem, className = "sign-in" }: SignInButtonsProps) {
  const t = useT();
  const [waiting, setWaiting] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => {
    if (loginProblem) setWaiting(false);
  }, [loginProblem]);

  const start = async (provider: Provider) => {
    setProblem(null);
    try {
      await signIn(provider);
      setWaiting(true);
    } catch {
      setProblem(t("account.browserProblem"));
    }
  };

  return (
    <div className={className}>
      <button type="button" className="btn solid" onClick={() => void start("google")}>
        {t("account.google")}
      </button>
      <button type="button" className="btn solid" onClick={() => void start("telegram")}>
        {t("account.telegram")}
      </button>
      {waiting && <p className="muted">{t("account.waiting")}</p>}
      {loginProblem && !waiting && <p className="inline-problem">{t(loginProblem === "cancelled" ? "account.cancelled" : "account.failed")}</p>}
      {problem && <p className="inline-problem">{problem}</p>}
    </div>
  );
}

/** Folded into a link under the plans, the way the reference keeps it out of the way. */
function PromoLink() {
  const t = useT();
  const [open, setOpen] = useState(false);
  if (open) {
    return (
      <div className="group promo-box">
        <PromoRow />
      </div>
    );
  }
  return (
    <button type="button" className="promo-link" onClick={() => setOpen(true)}>
      {t("billing.addPromo")}
      <Plus size={14} strokeWidth={1.6} />
    </button>
  );
}

/** Someone was given a paid plan as a code, and this is where it goes. */
function PromoRow() {
  const t = useT();
  const [code, setCode] = useState("");
  const [waiting, setWaiting] = useState(false);
  const [outcome, setOutcome] = useState<"done" | "invalid" | "problem" | null>(null);

  const apply = async () => {
    setWaiting(true);
    setOutcome(null);
    try {
      await redeemPromo(code.trim());
      setCode("");
      setOutcome("done");
      window.dispatchEvent(new Event(ACCOUNT_CHANGED));
    } catch (error) {
      setOutcome(error === "invalid" ? "invalid" : "problem");
    } finally {
      setWaiting(false);
    }
  };

  return (
    <form
      className="group-row promo-row"
      onSubmit={(event) => {
        event.preventDefault();
        if (code.trim() && !waiting) void apply();
      }}
    >
      <div>
        <h3>{t("promo.title")}</h3>
        {outcome === "done" && <p className="good-note">{t("promo.done")}</p>}
        {outcome === "invalid" && <p className="inline-problem">{t("promo.invalid")}</p>}
        {outcome === "problem" && <p className="inline-problem">{t("promo.problem")}</p>}
      </div>
      <div className="row-actions">
        <input type="text" className="field promo-field" aria-label={t("promo.title")} placeholder="YOZMA-XXXX-XXXX-XXXX-XXXX" maxLength={64} spellCheck={false} autoComplete="off" value={code} onChange={(event) => setCode(event.target.value)} />
        <button type="submit" className="btn soft" disabled={!code.trim() || waiting}>
          {t("promo.apply")}
        </button>
      </div>
    </form>
  );
}

/** The plan in words, with its end date when it has one. */
function planText(profile: Account, t: Translate, locale: Locale): string {
  if (profile.plan === "free") return t("account.planFree");
  const plan = t(profile.plan === "plus" ? "account.planPlus" : profile.plan === "custom" ? "account.planCustom" : "account.planPro");
  if (profile.planUntil === null) return plan;
  return t("account.planUntil", { plan, date: formatDate(profile.planUntil, locale) });
}

type PaidPlan = "plus" | "pro";


/**
 * Buying one plan. With RunPay on, one button: the browser shows its page, and the plan comes when
 * its webhook does. With only Payme and Click, their two pages; with neither, a Telegram chat.
 * Nothing is charged automatically, and Pro over Plus is asked about before anything opens.
 */
function BuyButton({ plan, profile }: { plan: PaidPlan; profile: Account }) {
  const t = useT();
  const [problem, setProblem] = useState<string | null>(null);
  const [confirming, setConfirming] = useState<Checkout | null>(null);
  const options = checkoutOptions(profile);

  const start = (checkout: Checkout) => {
    setProblem(null);
    setConfirming(null);
    openCheckout(plan, checkout).catch(() => setProblem(t(checkout === "telegram" ? "billing.chatProblem" : "pay.problem")));
  };
  const press = (checkout: Checkout) => {
    // Pro over Plus drops the days left on Plus: said here, before the browser opens.
    if (needsUpgradeConfirmation(profile.plan, plan)) setConfirming(checkout);
    else start(checkout);
  };

  return (
    <div className="plan-buy">
      {confirming ? (
        <>
          <p className="muted">{t("pay.upgrade")}</p>
          <div className="row-actions">
            <button type="button" className="btn solid" onClick={() => start(confirming)}>
              {t("pay.confirm")}
            </button>
            <button type="button" className="btn soft" onClick={() => setConfirming(null)}>
              {t("dialog.cancel")}
            </button>
          </div>
        </>
      ) : (
        <>
          <div className="row-actions">
            {options.map((option) => (
              <button key={option} type="button" className="btn solid" onClick={() => press(option)}>
                {option === "payme" ? "Payme" : option === "click" ? "Click" : t(buyLabel(profile.plan, plan))}
              </button>
            ))}
          </div>
        </>
      )}
      {options.includes("runpay") && <p className="muted">{t("pay.note")}</p>}
      {problem && <p className="inline-problem">{problem}</p>}
    </div>
  );
}

/**
 * The plan RunPay asks to pay for each month. Cancelling stops those reminders; the days already
 * paid for stay, so nothing is lost by pressing it. Asked once before it goes.
 */
function CancelSubscription({ profile }: { profile: Account }) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const [asking, setAsking] = useState(false);
  const [waiting, setWaiting] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const until = profile.planUntil ? formatDate(profile.planUntil, locale) : null;

  const cancel = async () => {
    setWaiting(true);
    setProblem(null);
    try {
      await cancelSubscription();
      setAsking(false);
      refreshProfiles();
    } catch {
      setProblem(t("billing.cancelProblem"));
    } finally {
      setWaiting(false);
    }
  };

  return (
    <div className="plan-buy">
      <p className="muted">{t("billing.renewing")}</p>
      {asking ? (
        <>
          <p className="muted">{until ? t("billing.cancelAsk", { date: until }) : t("billing.cancelAskNoDate")}</p>
          <div className="row-actions">
            <button type="button" className="btn solid danger" disabled={waiting} onClick={() => void cancel()}>
              {t("billing.cancelConfirm")}
            </button>
            <button type="button" className="btn soft" disabled={waiting} onClick={() => setAsking(false)}>
              {t("billing.cancelKeep")}
            </button>
          </div>
        </>
      ) : (
        <div className="row-actions">
          <button type="button" className="btn soft" onClick={() => setAsking(true)}>
            {t("billing.cancel")}
          </button>
        </div>
      )}
      {problem && <p className="inline-problem">{problem}</p>}
    </div>
  );
}

type Column = { id: "free" | PaidPlan; name: string; note: string; price: string; features: string };

/** The three plans side by side, then Custom, then the promo code: what the reference shows. */
function PlanTable({ profile }: { profile: Account }) {
  const t = useT();
  const buyable = payable(profile.plan);
  const columns: Column[] = [
    {
      id: "free",
      name: t("account.planFree"),
      note: t("billing.forFree"),
      price: t("billing.free"),
      features: t("billing.freeFeatures", { terms: formatNumber(PLAN_LIMITS.free.dictionaryTerms ?? 0) }),
    },
    {
      id: "plus",
      name: t("account.planPlus"),
      note: t("billing.forPlus"),
      price: t("billing.perMonth", { price: formatNumber(PLAN_PRICE_SOM.plus) }),
      features: t("billing.plusFeatures", { words: formatNumber(PLAN_WORDS.plus), meetings: PLAN_LIMITS.plus.kotibMeetings ?? 0 }),
    },
    {
      id: "pro",
      name: t("account.planPro"),
      note: t("billing.forPro"),
      price: t("billing.perMonth", { price: formatNumber(PLAN_PRICE_SOM.pro) }),
      features: t("billing.proFeatures", { words: formatNumber(PLAN_WORDS.pro) }),
    },
  ];

  return (
    <>
      <div className="plan-table">
        {columns.map((column) => {
          const current = profile.plan === column.id;
          const canBuy = column.id !== "free" && buyable.includes(column.id);
          return (
            <section key={column.id} className={current ? "plan-col current" : "plan-col"} aria-label={column.name}>
              <header>
                <span className="plan-note">{column.note}</span>
                <h3>{column.name}</h3>
                <span className="plan-price">{column.price}</span>
              </header>
              <ul>
                {column.features.split("|").map((feature) => (
                  <li key={feature}>
                    <Check size={14} strokeWidth={1.8} />
                    <span>{feature}</span>
                  </li>
                ))}
              </ul>
              <footer>
                {current && <span className="plan-current">{t("billing.current")}</span>}
                {column.id !== "free" && profile.renewingPlan === column.id ? (
                  <CancelSubscription profile={profile} />
                ) : (
                  column.id !== "free" && canBuy && <BuyButton plan={column.id} profile={profile} />
                )}
              </footer>
            </section>
          );
        })}
      </div>
      <div className="group plan-custom">
        <div className="group-row">
          <div>
            <h3>{t("billing.customTitle")}</h3>
            <p>{t("billing.customBody")}</p>
          </div>
          {profile.plan === "custom" ? (
            <span className="plan-current">{t("billing.current")}</span>
          ) : (
            <button type="button" className="btn wide" onClick={() => void openSalesChat().catch(() => {})}>
              {t("billing.contact")}
            </button>
          )}
        </div>
      </div>
      {profile.runpayEnabled && (profile.referralDiscountAvailable ?? 0) > 0 && (
        <p className="group-note">{t("billing.discountReady", { percent: profile.referralDiscountPercent ?? 30 })}</p>
      )}
      {!profile.paymentsEnabled && !profile.runpayEnabled && <p className="group-note">{t("billing.telegramNote")}</p>}
    </>
  );
}

/** The same plans as `PayRows`, bought through a Telegram chat while payments are closed. */
function SalesRows({ plans, profile }: { plans: readonly PaidPlan[]; profile: Account }) {
  const t = useT();
  return (
    <>
      {plans.map((plan) => (
        <div className="group-row" key={plan}>
          <div>
            <h3>{t("pay.plan", { plan: t(plan === "plus" ? "account.planPlus" : "account.planPro"), price: formatNumber(PLAN_PRICE_SOM[plan]), words: formatNumber(PLAN_WORDS[plan]) })}</h3>
            <p>{t("billing.telegramNote")}</p>
          </div>
          <BuyButton plan={plan} profile={profile} />
        </div>
      ))}
    </>
  );
}

/** Shown once the backend says to pay online, with whichever pages it offers. */
function PayRows({ plans, profile }: { plans: readonly PaidPlan[]; profile: Account }) {
  const t = useT();
  return (
    <>
      {plans.map((plan) => (
        <div className="group-row" key={plan}>
          <div>
            <h3>{t("pay.plan", { plan: t(plan === "plus" ? "account.planPlus" : "account.planPro"), price: formatNumber(PLAN_PRICE_SOM[plan]), words: formatNumber(PLAN_WORDS[plan]) })}</h3>
            {profile.plan === plan && <p>{t("pay.queued")}</p>}
          </div>
          {profile.renewingPlan === plan ? <CancelSubscription profile={profile} /> : <BuyButton plan={plan} profile={profile} />}
        </div>
      ))}
    </>
  );
}

/** Whether Kotib keeps anything on this computer that would stay when the account goes. */
function useHasMeetings(asked: boolean): boolean {
  const [has, setHas] = useState(false);
  useEffect(() => {
    if (!asked) return;
    let current = true;
    void Promise.all([meetingState(), meetings(), calendarState()]).then(
      ([state, rows, calendar]) => current && setHas(state.available && (rows.length > 0 || calendar.links.length > 0)),
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, [asked]);
  return has;
}

/** Two questions for whoever wants to answer them. They used to stand in the way of the first use. */
function AboutYou() {
  const t = useT();
  const [answers, setAnswers] = useState(keptAnswers);
  return (
    <>
      <h2 className="group-title">{t("about.section")}</h2>
      <div className="group">
        <div className="group-row stacked">
          <h3>{t("about.usesTitle")}</h3>
          <div className="chips" role="group" aria-label={t("about.usesTitle")}>
            {USES.map((use) => {
              const on = answers.uses.includes(use);
              return (
                <button
                  key={use}
                  type="button"
                  role="checkbox"
                  aria-checked={on}
                  className="chip"
                  onClick={() => setAnswers(answer({ uses: on ? answers.uses.filter((one) => one !== use) : [...answers.uses, use] }))}
                >
                  {t(`about.use.${use}`)}
                </button>
              );
            })}
          </div>
        </div>
        <div className="group-row stacked">
          <h3>{t("about.roleTitle")}</h3>
          <div className="chips" role="radiogroup" aria-label={t("about.roleTitle")}>
            {ROLES.map((role) => (
              <button key={role} type="button" role="radio" aria-checked={answers.role === role} className="chip" onClick={() => setAnswers(answer({ role }))}>
                {t(`about.role.${role}`)}
              </button>
            ))}
          </div>
        </div>
      </div>
    </>
  );
}

const TELEGRAM_LOOK_MS = 4000;
const TELEGRAM_LOOKS = 45;

/**
 * News from Yozma on Telegram. The bot opens in the browser and Start is pressed there, out of our
 * sight, so for a few minutes the account is read more often to notice it.
 */
function TelegramRow({ state }: { state: Account["telegram"] }) {
  const t = useT();
  const [looks, setLooks] = useState(0);
  const [problem, setProblem] = useState(false);
  const linked = state === "on" || state === "paused";

  useEffect(() => {
    if (looks === 0 || linked) return;
    const timer = setTimeout(() => {
      window.dispatchEvent(new Event(ACCOUNT_CHANGED));
      setLooks(looks - 1);
    }, TELEGRAM_LOOK_MS);
    return () => clearTimeout(timer);
  }, [looks, linked]);

  const act = async (work: () => Promise<void>, then?: () => void) => {
    setProblem(false);
    try {
      await work();
      then?.();
      window.dispatchEvent(new Event(ACCOUNT_CHANGED));
    } catch {
      setProblem(true);
    }
  };
  if (state === "none") return null;
  return (
    <div className="group-row">
      <div>
        <h3>{t("telegram.title")}</h3>
        <p>{t(state === "on" ? "telegram.linked" : state === "paused" ? "telegram.paused" : looks > 0 ? "telegram.waiting" : "telegram.hint")}</p>
        {problem && <p className="inline-problem">{t("telegram.problem")}</p>}
      </div>
      {linked ? (
        <div className="row-actions">
          <button type="button" className="btn" onClick={() => void act(telegramUnlink, () => setLooks(0))}>
            {t("telegram.unlink")}
          </button>
          <button type="button" className="toggle" role="switch" aria-checked={state === "on"} aria-label={t("telegram.title")} onClick={() => void act(() => telegramSwitch(state !== "on"))} />
        </div>
      ) : (
        <button type="button" className="btn wide" onClick={() => void act(telegramOpen, () => setLooks(TELEGRAM_LOOKS))}>
          {t("telegram.connect")}
        </button>
      )}
    </div>
  );
}

export function AccountPanel({ part = "account" }: { part?: "account" | "billing" }) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const [problem, setProblem] = useState<string | null>(null);
  const [confirming, setConfirming] = useState(false);
  const hasMeetings = useHasMeetings(confirming);
  const [withMeetings, setWithMeetings] = useState(false);
  const { state, read } = useAuthState(setProblem, t);
  const signedIn = state?.signedIn ?? false;
  const profile = useProfile(signedIn, setProblem, t);

  if (!state?.available) return null;

  const leave = async () => {
    try {
      await signOut();
      read();
    } catch {
      setProblem(t("account.signOutProblem"));
    }
  };

  const removeAccount = async () => {
    try {
      await deleteAccount(hasMeetings && withMeetings);
      setProblem(null);
    } catch (error) {
      // The account itself is gone then.
      if (error !== "meetings") return setProblem(t("account.deleteProblem"));
      setProblem(t("account.deleteMeetingsProblem"));
    }
    setConfirming(false);
    read();
  };

  if (!signedIn) {
    return (
      <>
        {problem && (
          <p className="problem" role="alert">
            {problem}
          </p>
        )}
        <div className="group">
          <div className="group-row">
            <div>
              <h3>{t("account.signInTitle")}</h3>
              <p>{t("account.noPassword")}</p>
            </div>
          </div>
          <div className="group-row">
            <SignInButtons loginProblem={state.loginProblem} className="sign-row" />
          </div>
        </div>
      </>
    );
  }

  return (
    <>
      {problem && (
        <p className="problem" role="alert">
          {problem}
        </p>
      )}
      {profile && !profile.allowed && (
        <p className="problem" role="alert">
          {t("account.restricted")}
        </p>
      )}
      {part === "billing" ? (
        profile && (
          <>
            <div className="group">
              <div className="group-row">
                <div>
                  <h3>{t("usage.title")}</h3>
                  <p>{formatQuota(profile.usedWords, profile.limitWords, profile.period, t)}</p>
                </div>
                <span className="plan-name">{planText(profile, t, locale)}</span>
              </div>
            </div>
            <PlanTable profile={profile} />
            <PromoLink />
          </>
        )
      ) : (
      <div className="group">
        <div className="group-row">
          <div>
            <h3>{profile?.displayName ?? profile?.email ?? t("account.fallbackName")}</h3>
            {profile?.email && profile.displayName && <p>{profile.email}</p>}
          </div>
          <button type="button" className="btn wide" onClick={() => void leave()}>
            {t("account.signOut")}
          </button>
        </div>
        {profile && <TelegramRow state={profile.telegram} />}
        <div className="group-row">
          <div>
            <h3>{t("account.delete")}</h3>
            {confirming && <p>{t("account.deleteWarning")}</p>}
            {confirming && hasMeetings && (
              <label className="with-meetings">
                <input type="checkbox" checked={withMeetings} onChange={(event) => setWithMeetings(event.target.checked)} />
                <span>
                  {t("account.deleteMeetings")}
                  <small>{t("account.deleteMeetingsHint")}</small>
                </span>
              </label>
            )}
          </div>
          {confirming ? (
            <div className="row-actions">
              <button type="button" className="btn" onClick={() => setConfirming(false)}>
                {t("account.deleteNo")}
              </button>
              <button type="button" className="btn danger" onClick={() => void removeAccount()}>
                {t("account.deleteYes")}
              </button>
            </div>
          ) : (
            <button type="button" className="btn wide" onClick={() => {
                setWithMeetings(false);
                setConfirming(true);
              }}
            >
              {t("account.deleteAsk")}
            </button>
          )}
        </div>
      </div>
      )}
      {/* Whoever came through the older setup has answered these, and only the server knows what. */}
      {part === "account" && setupAt() !== null && <AboutYou />}
    </>
  );
}

/**
 * When the words ran out: when they come back, and the plans that go further. Opened by the bar's
 * button and by the card in the rail. Free is offered both plans, Plus is offered Pro, and Pro
 * only waits, since paying for Pro again would add its month after this one.
 */
export function PlansDialog({ onClose }: { onClose: () => void }) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const { state } = useAuthState(IGNORE, t);
  const profile = useProfile(state?.signedIn ?? false, IGNORE, t);
  if (!profile) return null;

  const limit = formatNumber(profile.limitWords ?? 0);
  const title = !wordsOut(profile) ? t("plans.title") : t(profile.period === "week" ? "plans.weekOut" : "plans.monthOut", { limit });
  const date = formatDate(profile.resetsAt, locale);
  const offers: PaidPlan[] = profile.plan === "free" ? ["plus", "pro"] : profile.plan === "plus" ? ["pro"] : [];
  const offer = profile.plan === "free" ? t("plans.freeOffer") : profile.plan === "plus" ? t("plans.plusOffer", { words: formatNumber(PLAN_WORDS.pro) }) : t("plans.proOffer", { email: CONTACT_EMAIL });

  return (
    <div className="scrim" role="dialog" aria-modal="true" aria-label={title} onClick={(event) => event.target === event.currentTarget && onClose()}>
      <div className="dialog plans-dialog">
        <h2>{title}</h2>
        <p>{t("plans.renews", { date })}</p>
        <p>{offer}</p>
        {offers.length > 0 && (
          <div className="group">
            {profile.paymentsEnabled || profile.runpayEnabled ? <PayRows plans={offers} profile={profile} /> : <SalesRows plans={offers} profile={profile} />}
            {!profile.paymentsEnabled && <PromoRow />}
          </div>
        )}
        <div className="dialog-actions">
          <button type="button" className="btn solid" onClick={onClose}>
            {t("plans.close")}
          </button>
        </div>
      </div>
    </div>
  );
}
