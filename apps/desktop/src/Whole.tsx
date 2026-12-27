import { Component, type ReactNode } from "react";
import { pageFailed } from "./api";
import { placeOfError } from "./faults";
import { LOCALES, type Locale, translator } from "./i18n";

const isLocale = (lang: string): lang is Locale => (LOCALES as readonly string[]).includes(lang);

/** A page that breaks would take the whole window with it and leave it empty. This stands there instead. */
export class Whole extends Component<{ children: ReactNode }, { broken: boolean }> {
  override state = { broken: false };

  static getDerivedStateFromError() {
    return { broken: true };
  }

  override componentDidCatch(error: unknown) {
    void pageFailed((error instanceof Error && placeOfError(error.stack)) || "render").catch(() => {});
  }

  override render() {
    if (!this.state.broken) return this.props.children;
    const lang = document.documentElement.lang;
    const t = translator(isLocale(lang) ? lang : "uz-Latn");
    return (
      <main className="broken" data-tauri-drag-region>
        <h1>{t("broken.title")}</h1>
        <p>{t("broken.body")}</p>
        <button type="button" className="btn solid" onClick={() => location.reload()}>
          {t("broken.again")}
        </button>
      </main>
    );
  }
}
