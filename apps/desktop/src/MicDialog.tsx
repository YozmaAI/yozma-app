import { useEffect, useState } from "react";
import { type MicDevice, type SettingKey, type Settings, micDevices, micLevel, micTestStart, micTestStop } from "./api";
import { useT } from "./i18n";

interface MicDialogProps {
  current: Settings;
  onChoose: (key: SettingKey, value: string) => void;
  onClose: () => void;
}

/** A chosen device answers right away on the meter, so a dead one shows before it matters. */
export function MicDialog({ current, onChoose, onClose }: MicDialogProps) {
  const t = useT();
  const [devices, setDevices] = useState<MicDevice[]>([]);
  const [level, setLevel] = useState(0);

  useEffect(() => {
    micDevices()
      .then(setDevices)
      .catch(() => setDevices([]));
  }, []);

  useEffect(() => {
    void micTestStart();
    const timer = setInterval(() => {
      void micLevel().then((reading) => setLevel(reading.level));
    }, 100);
    return () => {
      clearInterval(timer);
      void micTestStop();
    };
    // The device is read when the test starts, so a new choice has to start it over.
  }, [current.mic_device]);

  const row = (id: string, name: string, hint?: string) => {
    const chosen = current.mic_device === id;
    return (
      <button key={id} type="button" role="radio" aria-checked={chosen} className={chosen ? "choice-item chosen" : "choice-item"} onClick={() => onChoose("mic_device", id)}>
        <span>
          {name}
          {hint && <small>{hint}</small>}
        </span>
        {chosen && (
          <span className="mini-meter" aria-hidden="true">
            <span style={{ height: `${Math.round(level * 100)}%` }} />
          </span>
        )}
      </button>
    );
  };

  return (
    <div className="scrim" role="dialog" aria-modal="true" aria-label={t("mic.title")} onClick={(event) => event.target === event.currentTarget && onClose()}>
      <div className="dialog">
        <h2>{t("mic.title")}</h2>
        <div className="choice-list" role="radiogroup" aria-label={t("mic.title")}>
          {row("", t("settings.micAuto"), t("mic.autoHint"))}
          {devices.map((device) => row(device.id, device.name))}
        </div>
        <div className="dialog-actions">
          <button type="button" className="btn solid" onClick={onClose}>
            {t("dialog.done")}
          </button>
        </div>
      </div>
    </div>
  );
}
