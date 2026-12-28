import { useCallback, useContext, useEffect, useState } from "react";
import { type AssistantId, type Assistants, assistantConnect, assistants, copyText } from "./api";
import { dayKey, formatDay, formatTimeOfDay } from "./format";
import { LocaleContext, useT } from "./i18n";
import { ToggleRow } from "./SettingsPage";

const NAMES: Record<AssistantId, string> = { "claude-code": "Claude Code", codex: "Codex", claude: "Claude" };

/** Lets the person's own AI assistants read the summaries of their meetings, and tells those assistants about Yozma. */
export function AssistantRows({ on, onChange }: { on: boolean; onChange: (on: boolean) => void }) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const [state, setState] = useState<Assistants | null>(null);
  const [busy, setBusy] = useState<AssistantId | null>(null);
  const [told, setTold] = useState<AssistantId | null>(null);
  const [failed, setFailed] = useState(false);
  const [copied, setCopied] = useState(false);
  const read = useCallback(() => assistants().then(setState, () => setState(null)), []);
  useEffect(() => {
    if (on) void read();
  }, [on, read]);

  const connect = async (id: AssistantId, wanted: boolean) => {
    setBusy(id);
    setFailed(false);
    setTold(null);
    try {
      await assistantConnect(id, wanted);
      if (wanted) setTold(id);
    } catch {
      setFailed(true);
    }
    await read();
    setBusy(null);
  };
  const copy = () =>
    void copyText(state?.snippet ?? "").then(() => {
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    });
  const last = state?.last;
  return (
    <>
      <ToggleRow label="kotib.mcp" hint="kotib.mcpHint" on={on} onChange={onChange} />
      {on && state && (
        <div className="group-row stacked assistants">
          <ul>
            {state.here.map(({ id, connected }) => (
              <li key={id}>
                <span>{NAMES[id]}</span>
                <small>{t(connected ? "kotib.mcpConnected" : "kotib.mcpFound")}</small>
                <button type="button" className={connected ? "btn soft" : "btn solid"} disabled={busy !== null} onClick={() => void connect(id, !connected)}>
                  {t(busy === id ? "kotib.mcpConnecting" : connected ? "kotib.mcpDisconnect" : "kotib.mcpConnect")}
                </button>
              </li>
            ))}
            <li>
              <span>{t("kotib.mcpOther")}</span>
              <small>{t("kotib.mcpOtherHint")}</small>
              <button type="button" className="btn soft" onClick={copy}>
                {t(copied ? "files.copied" : "files.copy")}
              </button>
            </li>
          </ul>
          {told && <p role="status">{t("kotib.mcpTold", { name: NAMES[told] })}</p>}
          {failed && (
            <p className="inline-problem" role="alert">
              {t("kotib.mcpFailed")}
            </p>
          )}
          {last && (
            <p className="muted">
              {t("kotib.mcpLast", { name: last.client, when: `${formatDay(dayKey(last.at, new Date()), locale, t)}, ${formatTimeOfDay(last.at)}` })}
            </p>
          )}
        </div>
      )}
    </>
  );
}
