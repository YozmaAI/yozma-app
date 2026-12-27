import { useCallback, useEffect, useState } from "react";
import { UPDATE_PROGRESS, updateCheck, updateInstall, updateProgress } from "./api";
import { useAppEvent } from "./app-event";

export type UpdateStep = "idle" | "working" | "latest" | "found" | "failed";

/** Asking for a new version. On a slow line it takes minutes, so how much has come is always at hand. */
export function useUpdate() {
  const [step, setStep] = useState<UpdateStep>("idle");
  const [percent, setPercent] = useState<number | null>(null);

  // One may be on its way already: Yozma looks for updates by itself too.
  useEffect(() => {
    void updateProgress().then(setPercent, () => {});
  }, []);
  useAppEvent<number | null>(UPDATE_PROGRESS, setPercent);

  const run = useCallback(async (installAtOnce: boolean) => {
    setStep("working");
    try {
      const version = await updateCheck();
      setStep(version ? "found" : "latest");
      if (version && installAtOnce) await updateInstall();
    } catch {
      setStep("failed");
    }
  }, []);

  return { step, percent, look: useCallback(() => run(false), [run]), update: useCallback(() => run(true), [run]) };
}
