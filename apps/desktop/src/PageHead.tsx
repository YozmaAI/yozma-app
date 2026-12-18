import type { ReactNode } from "react";

/** The title row of a narrow page: the name on the left, what can be done about it on the right. */
export function PageHead({ title, badge, children }: { title: string; badge?: string; children?: ReactNode }) {
  return (
    <header className="page-head">
      <h1>
        {title}
        {badge && <span className="badge">{badge}</span>}
      </h1>
      {children && <div className="page-actions">{children}</div>}
    </header>
  );
}

interface TabsProps<T extends string> {
  tabs: { id: T; label: string; badge?: string }[];
  current: T;
  onChange: (id: T) => void;
  label: string;
  /** To the right of the tabs, on the same line. */
  extra?: ReactNode;
}

export function Tabs<T extends string>({ tabs, current, onChange, label, extra }: TabsProps<T>) {
  return (
    <div className="tabs">
      <div role="tablist" aria-label={label} className="tabs-list">
        {tabs.map((tab) => (
          <button key={tab.id} type="button" role="tab" aria-selected={current === tab.id} className={current === tab.id ? "tab chosen" : "tab"} onClick={() => onChange(tab.id)}>
            {tab.label}
            {tab.badge && <span className="badge soft">{tab.badge}</span>}
          </button>
        ))}
      </div>
      {extra && <div className="tabs-extra">{extra}</div>}
    </div>
  );
}
