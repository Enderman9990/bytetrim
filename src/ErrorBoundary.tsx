// A screen error shows this instead of a blank window.
import { ArrowClockwise, Trash, WarningCircle } from "@phosphor-icons/react";
import { invoke } from "@tauri-apps/api/core";
import { Component, type ReactNode } from "react";

const reload = () => location.reload();

async function reset() {
  Object.keys(localStorage)
    .filter((key) => key.startsWith("bytetrim."))
    .forEach((key) => localStorage.removeItem(key));
  await invoke("save_settings", { json: "{}" }).catch(console.warn);
  reload();
}

export class ErrorBoundary extends Component<{ children: ReactNode }, { error: string | null }> {
  state = { error: null as string | null };

  static getDerivedStateFromError(error: unknown) {
    return { error: String(error) };
  }

  componentDidCatch() {
    // The backend can still update the app out of a broken release.
    invoke("ui_broken").catch(console.warn);
  }

  render() {
    if (this.state.error === null) return this.props.children;
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3 p-6 text-center">
        <WarningCircle size={40} weight="bold" className="text-accent" />
        <h1 className="font-display text-xl font-semibold">ByteTrim hit a problem</h1>
        <p className="max-w-md font-mono text-xs break-all text-muted select-text">{this.state.error}</p>
        <p className="max-w-md text-muted">If a newer version is out, it installs itself and ByteTrim restarts.</p>
        <div className="flex gap-2">
          <button className="btn btn-primary" onClick={reload}>
            <ArrowClockwise size={14} weight="bold" /> Try again
          </button>
          <button className="btn" onClick={reset}>
            <Trash size={14} /> Reset settings
          </button>
        </div>
      </div>
    );
  }
}
