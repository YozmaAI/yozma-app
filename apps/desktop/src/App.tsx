import { BarChart3, BookOpen, CircleHelp, CircleUser, Download, FileAudio, Gift, Mic, Moon, NotebookText, NotebookPen, PanelLeft, Scissors, Settings as SettingsIcon, Sun, Wand2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { Art } from "./Art";
import { DictationPage, FirstUseSheet } from "./DictationPage";
import { DictionaryPage } from "./DictionaryPage";
import { LearnedNotice } from "./LearnedNotice";
import { type InsightsTab, InsightsPage } from "./InsightsPage";
import { type Section, SettingsSheet } from "./SettingsPage";
import { Setup } from "./Setup";
import { NotesPage } from "./NotesPage";
import { FilesPage } from "./FilesPage";
import { introSeen } from "./KotibIntro";
import { KotibPage } from "./KotibPage";
import { SnippetsPage } from "./SnippetsPage";
import { TransformsPage } from "./TransformsPage";
import { NoticeCard, PlansDialog } from "./AccountPanel";
import { WindowButtons } from "./WindowButtons";
import { HelpDialog } from "./HelpDialog";
import { InviteDialog } from "./InviteDialog";
import { factsFrom, inviteMayOpen, rememberBegun, rememberSetup, setupAt, setupBegun, showsSetup } from "./later";
import { ensureInviteSnippet, inviteDue, lastInviteShown, loadReferral, rememberInviteShown } from "./invite";
import { LEGAL_VERSION } from "../../../packages/shared/src/plans";
import { HELP_CHANGED, MEETINGS_CHANGED, PAGE_ASKED, type Referral, type SettingKey, type Settings, finishSetup, helpState, meetingState, recentSessions, recordConsent, setSetting, settings, takeOpenedMeeting, takePageRequest, takePlansRequest, takeRemindedNote, updateInstall, updateReady, used } from "./api";
import { applyTheme } from "./theme";
import { LocaleContext, type MessageKey, translator } from "./i18n";
import { useLibraryChanges } from "./library-events";
import { type IncomingFile, nextIncoming } from "./files";
import { useIncomingFiles } from "./opened-files";
import { useAppEvent } from "./app-event";
import { placeOf } from "./news";

type Page = "dictation" | "insights" | "dictionary" | "snippets" | "notes" | "files" | "kotib" | "transforms";

const PAGES: { id: Page; label: MessageKey; Icon: typeof Mic }[] = [
  { id: "dictation", label: "nav.dictation", Icon: Mic },
  { id: "insights", label: "nav.insights", Icon: BarChart3 },
  { id: "dictionary", label: "nav.dictionary", Icon: BookOpen },
  { id: "snippets", label: "nav.snippets", Icon: Scissors },
  { id: "notes", label: "nav.notes", Icon: NotebookPen },
  { id: "files", label: "nav.files", Icon: FileAudio },
  { id: "kotib", label: "nav.kotib", Icon: NotebookText },
  { id: "transforms", label: "nav.transforms", Icon: Wand2 },
];

const UPDATE_LOOK_MS = 60_000;
const SIDE_CLOSED_KEY = "yozma.side-closed";

/** Only a convenience: when the browser's storage is gone the rail simply starts open. */
function rememberedSideOpen(): boolean {
  try {
    return localStorage.getItem(SIDE_CLOSED_KEY) === null;
  } catch {
    return true;
  }
}

function rememberSideOpen(open: boolean) {
  try {
    if (open) localStorage.removeItem(SIDE_CLOSED_KEY);
    else localStorage.setItem(SIDE_CLOSED_KEY, "1");
  } catch {
    // It opens again next time, nothing more.
  }
}

function isDark(theme: Settings["theme"]): boolean {
  return theme === "dark" || (theme === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
}

export function App() {
  const [current, setCurrent] = useState<Settings | null>(null);
  // Kept as a key, so it is said in whichever language is chosen by the time it shows.
  const [problem, setProblem] = useState<MessageKey | null>(null);
  // `?page=settings` opens the sheet directly when looking at it in a browser. Never in a build.
  const [sheet, setSheet] = useState<Section | null>(() => {
    if (!import.meta.env.DEV) return null;
    const query = new URLSearchParams(location.search);
    return query.get("page") === "settings" ? ((query.get("section") as Section | null) ?? "general") : null;
  });
  // `?page=dictionary` opens a page directly when looking at it in a browser. Never in a build.
  const [page, setPage] = useState<Page>(() => {
    if (!import.meta.env.DEV) return "dictation";
    const wanted = new URLSearchParams(location.search).get("page");
    return PAGES.find((item) => item.id === wanted)?.id ?? "dictation";
  });
  const [insightsTab, setInsightsTab] = useState<InsightsTab>(() =>
    import.meta.env.DEV && new URLSearchParams(location.search).get("tab") === "voice" ? "voice" : "usage",
  );
  const [firstUse, setFirstUse] = useState(() => import.meta.env.DEV && new URLSearchParams(location.search).has("firstuse"));
  const [sideOpen, setSideOpen] = useState(rememberedSideOpen);
  const [updateVersion, setUpdateVersion] = useState<string | null>(null);
  const [plansOpen, setPlansOpen] = useState(false);
  const [invite, setInvite] = useState<Referral | null>(null);
  const [inviteOpen, setInviteOpen] = useState(false);
  const [help, setHelp] = useState({ open: false, unread: 0 });
  const [helpOpen, setHelpOpen] = useState(false);
  const lookAtHelp = useCallback(() => void helpState().then(setHelp, () => {}), []);
  useEffect(lookAtHelp, [lookAtHelp]);
  useAppEvent(HELP_CHANGED, lookAtHelp);
  // A voice message opened with Yozma or dropped on the window, for the Files page to take.
  const [incoming, setIncoming] = useState<IncomingFile | null>(null);

  // Kotib is opened account by account, and has no page for anyone else.
  const [kotib, setKotib] = useState(false);
  const [introduced, setIntroduced] = useState(introSeen);
  // The microphone is on for as long as a meeting is recorded: every page says so.
  const [meetingOn, setMeetingOn] = useState(false);
  const lookAtMeetings = useCallback(() => {
    void meetingState().then((state) => {
      setKotib(state.available);
      setMeetingOn(state.recording !== null);
    }, () => {});
  }, []);
  useEffect(lookAtMeetings, [lookAtMeetings]);
  useAppEvent(MEETINGS_CHANGED, lookAtMeetings);
  const [begun, setBegun] = useState(setupBegun);
  const settingUp = current !== null && showsSetup(current.onboarded, begun);
  useEffect(() => {
    if (!settingUp) return;
    rememberBegun(true);
    setBegun(true);
  }, [settingUp]);
  const endSetup = useCallback(() => {
    rememberBegun(false);
    setBegun(false);
  }, []);

  const locale = current?.locale ?? "uz-Latn";
  const t = translator(locale);

  useEffect(() => {
    const look = () => void updateReady().then(setUpdateVersion, () => setUpdateVersion(null));
    look();
    const timer = setInterval(look, UPDATE_LOOK_MS);
    return () => clearInterval(timer);
  }, []);

  useEffect(() => {
    settings()
      .then(setCurrent)
      .catch(() => setProblem("problem.settings"));
  }, []);

  // Settings changed on another device arrive while the Hub is open.
  const rereadSettings = useCallback(() => void settings().then(setCurrent, () => {}), []);
  useLibraryChanges(rereadSettings);

  // The bar's "plans" button opens the Hub, or brings it to the front, and asks for this.
  useEffect(() => {
    const look = () => void takePlansRequest().then((asked) => asked && setPlansOpen(true), () => {});
    look();
    window.addEventListener("focus", look);
    return () => window.removeEventListener("focus", look);
  }, []);

  // A click on a reminder brings the Hub, or opens it: the reminder's note opens on the Notes page.
  const [reminded, setReminded] = useState<number | null>(null);
  useEffect(() => {
    const look = () =>
      void takeRemindedNote().then((id) => {
        if (id === null) return;
        setSheet(null);
        setPage("notes");
        setReminded(id);
      }, () => {});
    look();
    window.addEventListener("focus", look);
    return () => window.removeEventListener("focus", look);
  }, []);
  const revealed = useCallback(() => setReminded(null), []);

  // The call card brings the Hub, or opens it: its meeting opens on the Kotib page.
  const [openedMeeting, setOpenedMeeting] = useState<number | null>(null);
  useEffect(() => {
    const look = () =>
      void takeOpenedMeeting().then((id) => {
        if (id === null) return;
        setSheet(null);
        setPage("kotib");
        setOpenedMeeting(id);
      }, () => {});
    look();
    window.addEventListener("focus", look);
    return () => window.removeEventListener("focus", look);
  }, []);
  const openInvite = useCallback(() => {
    setInviteOpen(true);
    void loadReferral().then((info) => info && setInvite(info));
  }, []);

  // A button of the gift or the news brings the Hub, or opens it, on a page.
  const takePage = useCallback(
    () =>
      void takePageRequest().then((name) => {
        const place = name === null ? null : placeOf(name);
        if (!place) return;
        setSheet("sheet" in place ? place.sheet : null);
        if ("page" in place) setPage(place.page);
        else if (!("dialog" in place)) return;
        else if (place.dialog === "plans") setPlansOpen(true);
        else if (place.dialog === "help") setHelpOpen(true);
        else openInvite();
      }, () => {}),
    [openInvite],
  );
  useEffect(() => {
    takePage();
    window.addEventListener("focus", takePage);
    return () => window.removeEventListener("focus", takePage);
  }, [takePage]);
  useAppEvent(PAGE_ASKED, takePage);
  const meetingOpened = useCallback(() => setOpenedMeeting(null), []);

  // Once set up and signed in: the invite phrase joins the snippets, and the invite window opens
  // by itself, once Yozma has been of some use, and then at most once a week.
  const onboarded = current !== null && !settingUp;
  useEffect(() => {
    if (!onboarded) return;
    let gone = false;
    void Promise.all([loadReferral(), recentSessions().catch(() => [])]).then(([info, sessions]) => {
      if (gone || !info) return;
      setInvite(info);
      void ensureInviteSnippet(info).catch(() => {});
      const now = Date.now();
      if (inviteMayOpen(factsFrom(sessions).dictations, setupAt(), now) && inviteDue(info, lastInviteShown(), now)) {
        rememberInviteShown(now);
        setInviteOpen(true);
      }
    });
    return () => {
      gone = true;
    };
  }, [onboarded]);

  // How often each page is looked at, as a number: which parts are of use, and which are never found.
  const shownPage = !onboarded ? null : plansOpen ? "plans" : inviteOpen && invite ? "invite" : helpOpen ? "help" : sheet ? "settings" : page;
  useEffect(() => {
    if (shownPage) used(`page.${shownPage}`);
  }, [shownPage]);

  const showFile = useCallback((path: string) => {
    setSheet(null);
    setPage("files");
    setIncoming((old) => nextIncoming(old, path));
  }, []);
  useIncomingFiles(onboarded, page === "files", showFile);

  useEffect(() => {
    if (!current) return;
    applyTheme(current.theme);
    document.documentElement.lang = current.locale;
  }, [current]);

  const choose = useCallback(async (key: SettingKey, value: string) => {
    try {
      await setSetting(key, value);
      setCurrent(await settings());
      setProblem(null);
    } catch {
      setProblem("problem.save");
    }
  }, []);

  const finish = useCallback(async () => {
    try {
      await finishSetup();
      rememberSetup(Date.now());
      // Written down where it can be shown later. Not getting through does not stop anyone.
      void recordConsent(LEGAL_VERSION).catch(() => {});
      setCurrent(await settings());
      endSetup();
      setProblem(null);
      return true;
    } catch {
      return false;
    }
  }, [endSetup]);

  // The account went through it elsewhere, and the app has that written down by now.
  const skipSetup = useCallback(
    () =>
      void settings().then((now) => {
        setCurrent(now);
        if (now.onboarded) endSetup();
      }, () => {}),
    [endSetup],
  );

  if (!current) {
    return problem ? (
      <p className="problem" role="alert">
        {t(problem)}
      </p>
    ) : null;
  }

  if (settingUp) {
    return (
      <LocaleContext.Provider value={locale}>
        <Setup current={current} onChoose={(key, value) => void choose(key, value)} onFinish={finish} onSkip={skipSetup} />
      </LocaleContext.Provider>
    );
  }

  const dark = isDark(current.theme);
  // With the words gone, an icon says what it is when the pointer rests on it.
  const closedHint = (label: MessageKey) => (sideOpen ? undefined : t(label));
  const toggleSide = () => {
    rememberSideOpen(!sideOpen);
    setSideOpen(!sideOpen);
  };

  return (
    <LocaleContext.Provider value={locale}>
      <div className="app">
        <header className="titlebar" data-tauri-drag-region>
          <div className="titlebar-group">
            <button type="button" className="icon-btn" aria-label={t("title.sidebar")} aria-pressed={sideOpen} onClick={toggleSide}>
              <PanelLeft size={15} strokeWidth={1.6} />
            </button>
            <button type="button" className="icon-btn" aria-label={t("title.account")} onClick={() => setSheet("account")}>
              <CircleUser size={15} strokeWidth={1.6} />
            </button>
          </div>
          <div className="titlebar-group">
            <button type="button" className="icon-btn" aria-label={t("title.theme")} onClick={() => void choose("theme", dark ? "light" : "dark")}>
              {dark ? <Sun size={15} strokeWidth={1.6} /> : <Moon size={15} strokeWidth={1.6} />}
            </button>
            <WindowButtons />
          </div>
        </header>
        <div className="shell">
          <nav className={sideOpen ? "side" : "side closed"} aria-label="Yozma">
            <div className="brand">
              <Art name="logo.png" />
              <span className="side-label">Yozma</span>
            </div>
            <div className="nav">
              {PAGES.filter(({ id }) => id !== "kotib" || kotib).map(({ id, label, Icon }) => (
                <button
                  key={id}
                  type="button"
                  className={!sheet && page === id ? "nav-item chosen" : "nav-item"}
                  aria-current={!sheet && page === id ? "page" : undefined}
                  title={closedHint(label)}
                  onClick={() => {
                    setSheet(null);
                    setPage(id);
                  }}
                >
                  <Icon size={15} strokeWidth={1.6} />
                  <span className="side-label">{t(label)}</span>
                  {id === "kotib" && meetingOn && <span className="live-dot" role="img" aria-label={t("kotib.recording")} />}
                  {id === "kotib" && !meetingOn && !introduced && <span className="nav-new side-label">{t("kotibIntro.new")}</span>}
                </button>
              ))}
            </div>
            <div className="side-rest" />
            <NoticeCard />
            <div className="foot">
              {updateVersion && (
                <button type="button" className="nav-item update-row" title={closedHint("update.install") ?? updateVersion} onClick={() => void updateInstall()}>
                  <Download size={15} strokeWidth={1.6} />
                  <span className="side-label">{t("update.install")}</span>
                </button>
              )}
              {invite && (
                <button type="button" className="nav-item invite-row" title={closedHint("invite.nav")} onClick={openInvite}>
                  <Gift size={15} strokeWidth={1.6} />
                  <span className="side-label">{t("invite.nav")}</span>
                </button>
              )}
              {help.open && (
                <button type="button" className={helpOpen ? "nav-item chosen" : "nav-item"} title={closedHint("help.nav")} data-action="help" onClick={() => setHelpOpen(true)}>
                  <CircleHelp size={15} strokeWidth={1.6} />
                  <span className="side-label">{t("help.nav")}</span>
                  {help.unread > 0 && <span className="live-dot still" role="img" aria-label={t("help.unread")} />}
                </button>
              )}
              <button type="button" className={sheet ? "nav-item chosen" : "nav-item"} title={closedHint("nav.settings")} onClick={() => setSheet("general")}>
                <SettingsIcon size={15} strokeWidth={1.6} />
                <span className="side-label">{t("nav.settings")}</span>
              </button>
            </div>
          </nav>
          <main className="page">
            {problem && (
              <p className="problem" role="alert">
                {t(problem)}
              </p>
            )}
            {page === "dictation" && (
              <DictationPage
                current={current}
                onSettings={rereadSettings}
                onFirstUse={() => setFirstUse(true)}
                onOpenVoice={() => {
                  setInsightsTab("voice");
                  setPage("insights");
                }}
                kotibNew={kotib && !introduced}
                onKotib={() => setPage("kotib")}
              />
            )}
            {page === "insights" && <InsightsPage tab={insightsTab} onTab={setInsightsTab} />}
            {page === "dictionary" && (
              <DictionaryPage
                onPlans={() => setPlansOpen(true)}
                learning={current.dictionary_learning === "on"}
                onLearning={(on) => void choose("dictionary_learning", on ? "on" : "off")}
              />
            )}
            {page === "snippets" && <SnippetsPage />}
            {page === "notes" && <NotesPage hotkey={current.hotkey} reveal={reminded} onRevealed={revealed} />}
            {page === "files" && <FilesPage onPlans={() => setPlansOpen(true)} incoming={incoming} />}
            {page === "kotib" && (
              <KotibPage
                detect={current.kotib_detect === "on"}
                onDetect={(on) => void choose("kotib_detect", on ? "on" : "off")}
                auto={current.kotib_summary === "on"}
                onAuto={(on) => void choose("kotib_summary", on ? "on" : "off")}
                length={current.kotib_length}
                onLength={(length) => void choose("kotib_length", length)}
                wishes={current.kotib_wishes}
                onWishes={(wishes) => void choose("kotib_wishes", wishes)}
                mcp={current.kotib_mcp === "on"}
                onMcp={(on) => void choose("kotib_mcp", on ? "on" : "off")}
                naming={current.kotib_title === "on"}
                onNaming={(on) => void choose("kotib_title", on ? "on" : "off")}
                remind={current.kotib_remind === "on"}
                onRemind={(on) => void choose("kotib_remind", on ? "on" : "off")}
                opened={openedMeeting}
                onOpened={meetingOpened}
                onIntroduced={() => setIntroduced(true)}
                onPlans={() => setPlansOpen(true)}
                onSync={() => setSheet("privacy")}
              />
            )}
            {page === "transforms" && <TransformsPage current={current} onChoose={(key, value) => void choose(key, value)} />}
            <LearnedNotice />
          </main>
        </div>
        {sheet && <SettingsSheet section={sheet} onSection={setSheet} current={current} onChoose={(key, value) => void choose(key, value)} onClose={() => setSheet(null)} />}
        {firstUse && (
          <FirstUseSheet
            hotkey={current.hotkey}
            onClose={() => setFirstUse(false)}
            onOpenNotes={() => {
              setFirstUse(false);
              setPage("notes");
            }}
          />
        )}
        {helpOpen && !plansOpen && <HelpDialog onClose={() => setHelpOpen(false)} />}
        {plansOpen && <PlansDialog onClose={() => setPlansOpen(false)} />}
        {inviteOpen && invite && !plansOpen && <InviteDialog info={invite} onChanged={setInvite} onClose={() => setInviteOpen(false)} />}
      </div>
    </LocaleContext.Provider>
  );
}
