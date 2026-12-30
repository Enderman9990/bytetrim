// The last files ByteTrim made, kept between runs.
import { useSyncExternalStore } from "react";
import { saveSettings } from "./storage";

export type Recent = { path: string; size: string; at: number };

const KEY = "bytetrim.recent";
const MAX = 30;
const listeners = new Set<() => void>();

const read = () => localStorage.getItem(KEY) ?? "[]";

function write(list: Recent[]) {
  localStorage.setItem(KEY, JSON.stringify(list));
  // At once: the right-click popup closes itself as soon as it is done.
  saveSettings(0);
  listeners.forEach((changed) => changed());
}

function parse(raw: string): Recent[] {
  try {
    const list = JSON.parse(raw);
    return Array.isArray(list) ? list.filter((r) => typeof r?.path === "string") : [];
  } catch {
    return [];
  }
}

export const remember = (path: string, size = "") =>
  write([{ path, size, at: Date.now() }, ...parse(read()).filter((r) => r.path !== path)].slice(0, MAX));

export const forgetAll = () => write([]);

function subscribe(changed: () => void) {
  listeners.add(changed);
  // The popup is another window; this hears what it adds.
  window.addEventListener("storage", changed);
  return () => {
    listeners.delete(changed);
    window.removeEventListener("storage", changed);
  };
}

export const useRecent = () => parse(useSyncExternalStore(subscribe, read));
