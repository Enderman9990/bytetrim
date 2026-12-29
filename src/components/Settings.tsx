import { X } from "@phosphor-icons/react";
import { open } from "@tauri-apps/plugin-dialog";
import { useEffect } from "react";
import type { FfmpegStatus } from "../types";
import { Switch } from "./Switch";

export function Settings(props: {
  status: FfmpegStatus | null;
  customPath: string | null;
  onPath: (path: string | null) => void;
  onClose: () => void;
  contextMenu: boolean;
  onContextMenu: (on: boolean) => void;
  silent: boolean;
  onSilent: (on: boolean) => void;
}) {
  const { status, customPath, onClose } = props;

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const browse = async () => {
    const path = await open({ multiple: false, title: "Select the ffmpeg binary" });
    if (typeof path === "string") props.onPath(path);
  };

  return (
    <div className="fixed inset-0 z-10 flex animate-fade items-center justify-center bg-black/40" onClick={onClose}>
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Settings"
        className="w-[440px] animate-pop rounded-xl border border-line bg-card p-4 shadow-lg"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="mb-3 flex items-center justify-between">
          <h2 className="font-display font-semibold">Settings</h2>
          <button className="icon-btn" aria-label="Close" onClick={onClose}>
            <X size={14} />
          </button>
        </div>
        <div className="mb-3 flex flex-col border-b border-line pb-3">
          <Switch label="Right-click “Compress with ByteTrim”" checked={props.contextMenu} onChange={props.onContextMenu} />
          <Switch label="Right-click runs silently (notification only)" checked={props.silent} disabled={!props.contextMenu} onChange={props.onSilent} />
        </div>
        <h3 className="mb-2 font-semibold">FFmpeg</h3>
        <dl className="mb-3 grid grid-cols-[60px_1fr] gap-y-1 font-mono text-xs select-text">
          <dt className="text-muted">ffmpeg</dt>
          <dd className="break-all">{status?.ffmpeg ?? "—"}</dd>
          <dt className="text-muted">ffprobe</dt>
          <dd className="break-all">{status?.ffprobe ?? "—"}</dd>
          <dt className="text-muted">version</dt>
          <dd className="break-all">{status?.version ?? "—"}</dd>
        </dl>
        {status && !status.found && (
          <p className="mb-3 rounded-md border border-line bg-canvas p-2">
            {status.error} Images and PDFs work without it.
          </p>
        )}
        <div className="flex justify-end gap-2">
          <button className="btn" disabled={!customPath} onClick={() => props.onPath(null)}>
            Auto-detect
          </button>
          <button className="btn btn-primary" onClick={browse}>
            Choose ffmpeg…
          </button>
        </div>
      </div>
    </div>
  );
}
