import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";

const PREFIX = "bytetrim.";
let timer: ReturnType<typeof setTimeout> | undefined;

/** The file on disk is the source of truth; load it before the first render. */
export async function restoreSettings() {
  try {
    const saved: Record<string, string> = JSON.parse(await invoke<string>("load_settings"));
    for (const [key, value] of Object.entries(saved)) localStorage.setItem(key, value);
  } catch (e) {
    console.warn("Could not load settings", e);
  }
}

export function saveSettings(delay = 250) {
  clearTimeout(timer);
  // Sliders change many times a second; write once they settle.
  timer = setTimeout(() => {
    const entries = Object.entries(localStorage).filter(([key]) => key.startsWith(PREFIX));
    invoke("save_settings", { json: JSON.stringify(Object.fromEntries(entries)) }).catch(console.warn);
  }, delay);
}

/** Persisted state; unknown or corrupt values fall back. */
export function useStored<T>(key: string, fallback: T) {
  const [value, setValue] = useState<T>(() => {
    try {
      const raw = localStorage.getItem(key);
      if (raw === null) return fallback;
      const parsed = JSON.parse(raw);
      // A saved list must stay a list: spreading it into an object breaks it.
      if (Array.isArray(fallback)) return (Array.isArray(parsed) ? parsed : fallback) as T;
      // Settings added by a newer version keep their defaults.
      return fallback !== null && typeof fallback === "object" ? { ...fallback, ...parsed } : parsed;
    } catch {
      return fallback;
    }
  });
  useEffect(() => {
    localStorage.setItem(key, JSON.stringify(value));
    saveSettings();
  }, [key, value]);
  return [value, setValue] as const;
}
