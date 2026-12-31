// The saved settings, shared by Home and Settings.

import { useEffect, useSyncExternalStore } from "react";
import { api, type Settings } from "./api";
import { createStore, toastError } from "./store";

const store = createStore<Settings | null>(null);

export function useSettings(): Settings | null {
  const s = useSyncExternalStore(store.subscribe, store.get);
  useEffect(() => void api.getSettings().then(store.set).catch(toastError), []);
  return s;
}

/** True once saved; a failure is shown and the old settings stay. */
export async function saveSettings(patch: Partial<Settings>): Promise<boolean> {
  try {
    // From the computer's copy: another part of the app may have saved since.
    store.set(await api.saveSettings({ ...(await api.getSettings()), ...patch }));
    return true;
  } catch (e) {
    toastError(e);
    return false;
  }
}
