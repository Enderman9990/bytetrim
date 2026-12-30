import { ArrowsLeftRight, CheckCircle, FilePlus, FolderOpen, Trash, WarningCircle, X } from "@phosphor-icons/react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useEffect, useRef, useState } from "react";
import { draggableFile } from "../drag";
import { remember } from "../recent";
import { useStored } from "../storage";

interface Capabilities {
  targets: { id: string; label: string; group: string }[];
  videoEncoders: string[];
  audioEncoders: string[];
}

export interface ConvertItem {
  path: string;
  status: "ready" | "working" | "done" | "failed";
  percent: number;
  output?: { outputPath: string; sizeLabel: string };
  error?: string;
}

const GROUPS = ["Video", "Audio", "Image", "Animation"];
const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

export function Convert(props: {
  items: ConvertItem[];
  setItems: (change: (list: ConvertItem[]) => ConvertItem[]) => void;
  customPath: string | null;
  outputDir: string | null;
  onFiles: (paths: string[]) => void;
}) {
  const { items, setItems, customPath, outputDir } = props;
  const [target, setTarget] = useStored("bytetrim.convertTo", "mp4");
  const [quality, setQuality] = useStored("bytetrim.convertQuality", "balanced");
  const [videoCodec, setVideoCodec] = useState("");
  const [audioCodec, setAudioCodec] = useState("");
  const [capabilities, setCapabilities] = useState<Capabilities | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [running, setRunning] = useState(false);
  const current = useRef<string | null>(null);
  const cancelled = useRef(false);

  useEffect(() => {
    invoke<Capabilities>("convert_capabilities", { customPath })
      .then((c) => (setCapabilities(c), setError(null)))
      .catch((e) => setError(String(e)));
  }, [customPath]);

  useEffect(() => {
    const listening = listen<{ id: string; percent: number }>("convert-progress", ({ payload }) => {
      if (payload.id === current.current) {
        setItems((list) => list.map((i) => (i.status === "working" ? { ...i, percent: payload.percent } : i)));
      }
    });
    return () => {
      listening.then((off) => off());
    };
  }, [setItems]);

  const patch = (path: string, change: Partial<ConvertItem>) =>
    setItems((list) => list.map((i) => (i.path === path ? { ...i, ...change } : i)));

  const start = async () => {
    cancelled.current = false;
    setRunning(true);
    for (const item of items) {
      if (cancelled.current) break;
      current.current = `convert-${crypto.randomUUID()}`;
      patch(item.path, { status: "working", percent: 0, error: undefined, output: undefined });
      try {
        const output = await invoke<NonNullable<ConvertItem["output"]>>("convert_file", {
          id: current.current,
          path: item.path,
          options: { target, videoCodec, audioCodec, quality, outputDir },
          customPath,
        });
        patch(item.path, { status: "done", percent: 100, output });
        remember(output.outputPath, output.sizeLabel);
      } catch (e) {
        const message = String(e);
        patch(item.path, message === "Cancelled" ? { status: "ready" } : { status: "failed", error: message });
      }
    }
    current.current = null;
    setRunning(false);
  };
  const cancel = () => {
    cancelled.current = true;
    if (current.current) invoke("cancel_job", { id: current.current });
  };
  const pick = async () => {
    const picked = await open({ multiple: true });
    if (picked) props.onFiles(picked);
  };

  const chosen = capabilities?.targets.find((t) => t.id === target);
  const other = chosen?.group === "Other";
  const codecs = (label: string, value: string, set: (v: string) => void, list: string[]) => (
    <label className="flex min-w-0 flex-1 flex-col gap-1">
      <span className="text-[11px] font-semibold text-muted">{label}</span>
      <select className="field" value={value} onChange={(e) => set(e.target.value)} disabled={running}>
        <option value="">Auto</option>
        <option value="copy">Copy (no re-encode)</option>
        {list.map((name) => (
          <option key={name}>{name}</option>
        ))}
      </select>
    </label>
  );

  return (
    <>
      <main className="flex min-h-0 flex-1 flex-col p-3">
        {items.length === 0 ? (
          <div className="flex flex-1 animate-fade flex-col items-center justify-center gap-3 rounded-xl border border-dashed border-muted/60">
            <ArrowsLeftRight size={40} className="text-muted" />
            <p className="font-display text-xl font-semibold tracking-tight">Drop files to convert</p>
            <p className="text-muted">Video, audio and pictures: anything FFmpeg can read.</p>
            <button className="btn" onClick={pick}>
              <FilePlus size={14} /> Choose files
            </button>
            {error && <p className="max-w-md text-center">{error}</p>}
          </div>
        ) : (
          <div className="flex min-h-0 flex-1 animate-fade flex-col overflow-hidden rounded-xl border border-line bg-card shadow-sm">
            <div className="flex h-9 shrink-0 items-center gap-1 border-b border-line pr-2 pl-3">
              <span className="mr-auto text-[11px] font-semibold text-muted">
                {items.length} {items.length === 1 ? "file" : "files"}
                {error && ` · ${error}`}
              </span>
              <button className="icon-btn" aria-label="Add files to convert" title="Add files" onClick={pick}>
                <FilePlus size={15} />
              </button>
              {!running && (
                <button className="icon-btn" aria-label="Clear conversion list" title="Clear list" onClick={() => setItems(() => [])}>
                  <Trash size={15} />
                </button>
              )}
            </div>
            <ul className="min-h-0 flex-1 overflow-y-auto">
              {items.map((i) => (
                <li key={i.path} className="relative flex animate-rise items-center gap-3 border-b border-line px-3 py-2 last:border-b-0">
                  {i.status === "done" && <CheckCircle size={18} weight="bold" className="shrink-0 animate-pop" />}
                  {i.status === "failed" && <WarningCircle size={18} weight="bold" className="shrink-0 text-accent" />}
                  <div className={`min-w-0 flex-1 ${i.output ? "cursor-grab" : ""}`} {...draggableFile(i.output?.outputPath)}>
                    <div className="truncate font-medium" title={i.path}>{fileName(i.path)}</div>
                    <div className="truncate text-[11px] text-muted" title={i.error ?? i.output?.outputPath}>
                      {i.error ?? (i.output ? `${fileName(i.output.outputPath)} · ${i.output.sizeLabel}` : i.status === "working" ? `${Math.floor(i.percent)}%` : "Ready")}
                    </div>
                  </div>
                  {i.output && (
                    <button className="icon-btn" aria-label="Show converted file" title="Reveal in Folder" onClick={() => revealItemInDir(i.output!.outputPath).catch(console.error)}>
                      <FolderOpen size={16} />
                    </button>
                  )}
                  {!running && (
                    <button className="icon-btn" aria-label="Remove" onClick={() => setItems((list) => list.filter((x) => x.path !== i.path))}>
                      <X size={14} />
                    </button>
                  )}
                  {i.status === "working" && (
                    <div className="sheen absolute bottom-0 left-0 h-0.5 overflow-hidden bg-accent transition-[width]" style={{ width: `${Math.max(i.percent, 2)}%` }} />
                  )}
                </li>
              ))}
            </ul>
          </div>
        )}
      </main>
      <footer className="flex shrink-0 items-end gap-2 border-t border-line bg-card px-3 py-2">
        <label className="flex w-52 flex-col gap-1">
          <span className="text-[11px] font-semibold text-muted">Convert to</span>
          <select className="field" aria-label="Convert to" value={target} disabled={running || !capabilities} onChange={(e) => (setTarget(e.target.value), setVideoCodec(""), setAudioCodec(""))}>
            {[...GROUPS, "Other"].map((group) => (
              <optgroup key={group} label={group === "Other" ? "Every other FFmpeg format" : group}>
                {capabilities?.targets.filter((t) => t.group === group).map((t) => (
                  <option key={t.id} value={t.id}>{t.label}</option>
                ))}
              </optgroup>
            ))}
          </select>
        </label>
        <label className="flex w-28 flex-col gap-1">
          <span className="text-[11px] font-semibold text-muted">Quality</span>
          <select className="field" aria-label="Quality" value={quality} disabled={running} onChange={(e) => setQuality(e.target.value)}>
            <option value="high">High</option>
            <option value="balanced">Balanced</option>
            <option value="small">Small file</option>
          </select>
        </label>
        {(chosen?.group === "Video" || other) && codecs("Video codec", videoCodec, setVideoCodec, capabilities?.videoEncoders ?? [])}
        {(chosen?.group === "Video" || chosen?.group === "Audio" || other) && codecs("Audio codec", audioCodec, setAudioCodec, capabilities?.audioEncoders ?? [])}
        <button className="btn btn-primary ml-auto w-28" disabled={!running && (!items.length || !chosen)} onClick={running ? cancel : start}>
          {running ? "Cancel" : "Convert"}
        </button>
      </footer>
    </>
  );
}
