import { Fingerprint, Hand, Mic, Minus, Plus, Search } from "lucide-react";
import { useEffect, useState } from "react";
import { Art } from "./Art";
import { type MessageKey, useT } from "./i18n";

/** What the system's own window will ask, played in a loop beside the button that opens it. */
export type Demo = "macSwitch" | "macList" | "macMic" | "windowsMic";

/** Where the pointer goes, in percent of the picture, what is on it then, and for how long. */
interface Scene {
  at: [number, number];
  shows: string;
  /** The line under the picture, of those the guide has. */
  line: number;
  ms: number;
}

const SCENES: Record<Demo, Scene[]> = {
  macSwitch: [
    { at: [62, 78], shows: "off", line: 0, ms: 900 },
    { at: [92, 47], shows: "off", line: 0, ms: 1000 },
    { at: [92, 47], shows: "ask", line: 0, ms: 700 },
    { at: [56, 67], shows: "ask", line: 0, ms: 1500 },
    { at: [70, 72], shows: "on", line: 0, ms: 2000 },
  ],
  macList: [
    { at: [70, 70], shows: "empty", line: 0, ms: 900 },
    { at: [41, 50], shows: "empty", line: 0, ms: 1700 },
    { at: [54, 71], shows: "pick", line: 1, ms: 2600 },
    { at: [50, 46], shows: "scope", line: 2, ms: 2600 },
    { at: [84, 29], shows: "warn", line: 3, ms: 700 },
    { at: [84, 38], shows: "warn", line: 3, ms: 600 },
    { at: [84, 47], shows: "warn", line: 3, ms: 600 },
    { at: [84, 56], shows: "warn", line: 3, ms: 600 },
    { at: [84, 65], shows: "warn", line: 3, ms: 900 },
    { at: [66, 76], shows: "warn", line: 4, ms: 2300 },
    { at: [62, 67], shows: "password", line: 5, ms: 2600 },
    { at: [74, 74], shows: "given", line: 5, ms: 2000 },
  ],
  macMic: [
    { at: [30, 88], shows: "ask", line: 0, ms: 1000 },
    { at: [63, 69], shows: "ask", line: 0, ms: 1500 },
    { at: [63, 69], shows: "given", line: 0, ms: 1500 },
  ],
  windowsMic: [
    { at: [60, 84], shows: "none", line: 0, ms: 900 },
    { at: [90, 38], shows: "none", line: 0, ms: 1000 },
    { at: [90, 38], shows: "one", line: 0, ms: 600 },
    { at: [90, 66], shows: "one", line: 0, ms: 1000 },
    { at: [90, 66], shows: "both", line: 0, ms: 1900 },
  ],
};

export const LIST_STEPS: MessageKey[] = ["typing.step1", "typing.step2", "typing.step3", "typing.step4", "typing.step5", "typing.step6"];
const LINES: Record<Demo, MessageKey[]> = { macSwitch: ["access.demoSwitch"], macList: LIST_STEPS, macMic: ["access.demoAsk"], windowsMic: ["access.demoWindows"] };

const SIDE = ["General", "Appearance", "Privacy & Security", "Desktop & Dock", "Displays", "Battery"];

function MacWindow({ title, note, children }: { title: string; note: string; children: React.ReactNode }) {
  return (
    <div className="mock mac">
      <aside>
        <span className="lights">
          <i />
          <i />
          <i />
        </span>
        <span className="mock-search">
          <Search size={8} strokeWidth={2} /> Search
        </span>
        {SIDE.map((name) => (
          <span key={name} className={name === "Privacy & Security" ? "on" : undefined}>
            <i />
            {name}
          </span>
        ))}
      </aside>
      <section>
        <h4>{title}</h4>
        <p>{note}</p>
        {children}
      </section>
    </div>
  );
}

const Yozma = () => (
  <>
    <Art name="logo.png" />
    <b>Yozma</b>
  </>
);

function Picture({ demo, shows, step }: { demo: Demo; shows: string; step: number }) {
  if (demo === "macSwitch") {
    return (
      <MacWindow title="Accessibility" note="Allow the applications below to control your computer.">
        <ul className="mock-list">
          <li>
            <i className="app" />
            <b>Terminal</b>
            <u className="on" />
          </li>
          <li>
            <Yozma />
            <u className={shows === "on" ? "on" : undefined} />
          </li>
        </ul>
        {shows === "ask" && (
          <div className="mock-sheet small">
            <Fingerprint size={24} strokeWidth={1.6} />
            <b>Privacy &amp; Security</b>
            <p>Touch ID or enter your password to allow this.</p>
            <span className="go">Use Password…</span>
          </div>
        )}
      </MacWindow>
    );
  }
  if (demo === "macList") {
    return (
      <MacWindow title="System & App Protection Override" note="Apps here can control other apps.">
        <ul className="mock-list">
          {shows === "given" ? (
            <li>
              <Yozma />
              <small>All apps</small>
            </li>
          ) : (
            <li className="none">No apps</li>
          )}
          <li className="tools">
            <Plus size={11} strokeWidth={2.2} />
            <Minus size={11} strokeWidth={2.2} />
          </li>
        </ul>
        {shows === "pick" && (
          <div className="mock-menu">
            <small>Recently Requested</small>
            <span className="on">
              <Yozma />
            </span>
            <span>Choose App…</span>
          </div>
        )}
        {shows === "scope" && (
          <div className="mock-sheet">
            <b>Choose Apps for “Yozma” to Control</b>
            <span className="go">Override System Protections</span>
            <span>Choose Apps</span>
            <span>Cancel</span>
          </div>
        )}
        {shows === "warn" && (
          <div className="mock-sheet tall">
            {[0, 1, 2, 3, 4].map((row) => (
              <span key={row} className="warn">
                <i />
                <u className={step > row ? "on" : undefined}>OK</u>
              </span>
            ))}
            <span className={step >= 5 ? "go" : "go off"}>Allow System &amp; App Protection Override</span>
          </div>
        )}
        {shows === "password" && (
          <div className="mock-sheet small">
            <Fingerprint size={24} strokeWidth={1.6} />
            <b>Privacy &amp; Security</b>
            <span className="dots">••••••••</span>
            <span className="go">Modify Settings</span>
          </div>
        )}
      </MacWindow>
    );
  }
  if (demo === "macMic") {
    return (
      <div className={shows === "given" ? "mock mac-ask given" : "mock mac-ask"}>
        <span className="mac-ask-icon">
          <Mic size={22} strokeWidth={1.8} />
          <i>
            <Hand size={9} strokeWidth={2.4} />
          </i>
        </span>
        <b>“Yozma” would like to access the Microphone.</b>
        <div>
          <span>Don’t Allow</span>
          <span className="go">Allow</span>
        </div>
      </div>
    );
  }
  return (
    <div className="mock windows">
      <h4>Microphone</h4>
      <div className="mock-row">
        <Mic size={14} strokeWidth={1.7} />
        <b>Microphone access</b>
        <u className={shows === "none" ? undefined : "on"} />
      </div>
      <div className="mock-row">
        <Mic size={14} strokeWidth={1.7} />
        <b>Let desktop apps access your microphone</b>
        <u className={shows === "both" ? "on" : undefined} />
      </div>
    </div>
  );
}

export function AccessDemo({ demo }: { demo: Demo }) {
  const t = useT();
  const [index, setIndex] = useState(0);
  const scenes = SCENES[demo];
  const scene = scenes[index % scenes.length]!;
  useEffect(() => setIndex(0), [demo]);
  useEffect(() => {
    const timer = setTimeout(() => setIndex((now) => (now + 1) % scenes.length), scene.ms);
    return () => clearTimeout(timer);
  }, [index, scenes, scene.ms]);

  const same = scenes.slice(0, index).filter((one) => one.shows === scene.shows).length;
  const lines = LINES[demo];
  return (
    <div className="access-demo">
      <div className="demo-stage" aria-hidden="true">
        <Picture demo={demo} shows={scene.shows} step={same + 1} />
        <svg className="demo-pointer" style={{ left: `${scene.at[0]}%`, top: `${scene.at[1]}%` }} viewBox="0 0 22 26" width="21" height="25">
          <path d="M2 2 L2 20 L7 15.6 L10.4 23.4 L14 21.8 L10.7 14.2 L17.4 13.8 Z" fill="#111111" stroke="#fdfbf7" strokeWidth="1.8" strokeLinejoin="round" />
        </svg>
      </div>
      {/* All the lines are there for whoever cannot see the pictures; the eye gets the one that is played. */}
      <ol className={lines.length > 1 ? "demo-lines" : "demo-lines one"}>
        {lines.map((key, line) => (
          <li key={key} className={line === scene.line ? "now" : undefined}>
            {t(key)}
          </li>
        ))}
      </ol>
    </div>
  );
}
