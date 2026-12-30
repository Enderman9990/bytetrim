import { Check, FolderOpen, Gif, Scissors, X } from "@phosphor-icons/react";
import { invoke } from "@tauri-apps/api/core";
import { remember } from "../recent";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useEffect, useRef, useState } from "react";
import { parseTime, type Item, type Options } from "../types";

const clock = (s: number) => {
  const tenths = Math.round(s * 10);
  const seconds = (tenths % 600) / 10;
  return `${Math.floor(tenths / 600)}:${seconds < 10 ? "0" : ""}${seconds.toFixed(1)}`;
};

/** Drag both ends over a strip of frames instead of typing times. */
export function Timeline(props: {
  item: Item;
  customPath: string | null;
  options: Options;
  onApply: (clip: { from: string; to: string }) => void;
  onClose: () => void;
}) {
  const { item, customPath } = props;
  const total = item.info.duration ?? 0;
  const [from, setFrom] = useState(() => Math.min(parseTime(item.clip?.from ?? "") ?? 0, total));
  const [to, setTo] = useState(() => Math.min(parseTime(item.clip?.to ?? "") ?? total, total));
  const [frames, setFrames] = useState<string[]>([]);
  const video = item.info.kind === "video";
  const gap = Math.min(0.5, total);
  const [making, setMaking] = useState(false);
  const [gif, setGif] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const job = useRef<string | null>(null);
  const close = () => {
    if (job.current) invoke("cancel_job", { id: job.current });
    props.onClose();
  };
  const saveGif = async () => {
    job.current = `gif-${crypto.randomUUID()}`;
    setMaking(true);
    setGif(null);
    setError(null);
    try {
      const saved = await invoke<{ outputPath: string; sizeLabel: string }>("edit_video", {
        id: job.current,
        path: item.info.path,
        options: { tool: "gif", clipStart: from, clipEnd: to, stripMetadata: props.options.stripMetadata, outputDir: props.options.outputDir },
        customPath,
      });
      setGif(saved.outputPath);
      remember(saved.outputPath, saved.sizeLabel);
    } catch (e) {
      if (String(e) !== "Cancelled") setError(String(e));
    }
    job.current = null;
    setMaking(false);
  };

  useEffect(() => {
    if (!video) return;
    let stale = false;
    invoke<string[]>("thumbnails", { path: item.info.path, duration: total, customPath })
      .then((f) => !stale && setFrames(f))
      .catch(console.warn);
    return () => {
      stale = true;
    };
  }, [item, total, customPath, video]);

  const percent = (s: number) => (total ? (s / total) * 100 : 0);
  const apply = () => {
    props.onApply({ from: from > 0.05 ? clock(from) : "", to: to < total - 0.05 ? clock(to) : "" });
    props.onClose();
  };
  const handle = (label: string, value: number, set: (v: number) => void) => (
    <label className="flex items-center gap-2">
      <span className="w-8 text-[11px] font-semibold text-muted">{label}</span>
      <input type="range" className="flex-1" aria-label={label} min={0} max={total} step={0.1} value={value} onChange={(e) => set(Number(e.target.value))} />
      <span className="w-14 text-right font-mono text-xs tabular-nums">{clock(value)}</span>
    </label>
  );

  return (
    <div className="fixed inset-0 z-20 flex animate-fade items-center justify-center bg-black/50" onKeyDown={(e) => e.key === "Escape" && close()}>
      <div role="dialog" aria-modal="true" aria-label="Cut timeline" className="flex w-[640px] max-w-[94%] animate-pop flex-col gap-3 rounded-xl border border-line bg-card p-4 shadow-lg">
        <div className="flex items-center gap-2">
          <Scissors size={16} weight="bold" />
          <h2 className="min-w-0 flex-1 truncate font-display font-semibold">Keep a part · {item.info.name}</h2>
          <button className="icon-btn" aria-label="Close" autoFocus onClick={close}>
            <X size={14} />
          </button>
        </div>
        <div className="relative flex h-16 overflow-hidden rounded-lg border border-line bg-canvas">
          {frames.map((src, i) => (
            <img key={i} src={src} alt="" className="h-full min-w-0 flex-1 animate-fade object-cover" />
          ))}
          {video && !frames.length && <span className="m-auto text-muted">Loading frames…</span>}
          {!video && <span className="m-auto text-muted">{clock(total)} of audio</span>}
          <div className="absolute inset-y-0 left-0 bg-black/70" style={{ width: `${percent(from)}%` }} />
          <div className="absolute inset-y-0 right-0 bg-black/70" style={{ width: `${100 - percent(to)}%` }} />
          <div className="pointer-events-none absolute inset-y-0 rounded-md border-2 border-accent" style={{ left: `${percent(from)}%`, right: `${100 - percent(to)}%` }} />
        </div>
        {handle("From", from, (v) => setFrom(Math.max(0, Math.min(v, to - gap))))}
        {handle("To", to, (v) => setTo(Math.min(total, Math.max(v, from + gap))))}
        {error && <p className="rounded-md border border-line bg-canvas p-2 select-text">{error}</p>}
        {gif && (
          <button className="btn animate-rise" onClick={() => revealItemInDir(gif).catch(console.error)}>
            <FolderOpen size={14} /> Saved {gif.split(/[\\/]/).pop()} · Show in folder
          </button>
        )}
        <div className="flex items-center gap-2">
          <span className="mr-auto text-muted">Keeping {clock(to - from)}</span>
          {video && (
            <button className="btn" disabled={making} onClick={saveGif}>
              <Gif size={14} /> {making ? "Making GIF…" : "Save as GIF"}
            </button>
          )}
          <button className="btn" onClick={() => (setFrom(0), setTo(total))}>Whole file</button>
          <button className="btn btn-primary" onClick={apply}>
            <Check size={14} weight="bold" /> Apply
          </button>
        </div>
      </div>
    </div>
  );
}
