import { ArrowSquareOut, Eye, X } from "@phosphor-icons/react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef, useState } from "react";
import { parseTime, type Item, type Options } from "../types";

interface Preview {
  id: number;
  mime: string;
  start: number;
  length: number;
  total: number;
  estimatedSizeLabel: string;
  format: string;
  note: string | null;
}

type Side = "before" | "after";
const clock = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;

export function PreviewDialog(props: {
  item: Item;
  options: Options;
  customPath: string | null;
  onClose: () => void;
}) {
  const { item, options, customPath } = props;
  const [at, setAt] = useState<number | null>(null);
  const [preview, setPreview] = useState<Preview | null>(null);
  const [urls, setUrls] = useState<Record<Side, string> | null>(null);
  const [side, setSide] = useState<Side>("after");
  const [percent, setPercent] = useState(0);
  const [stage, setStage] = useState("Starting");
  const [error, setError] = useState<string | null>(null);
  const [unplayable, setUnplayable] = useState(false);
  const video = useRef<HTMLVideoElement>(null);
  const time = useRef(0);
  const clipStart = parseTime(item.clip?.from ?? "") ?? 0;

  useEffect(() => {
    const id = `preview-${crypto.randomUUID()}`;
    let stale = false;
    const made: string[] = [];
    setUrls(null);
    setError(null);
    setUnplayable(false);
    setPercent(0);
    const listening = listen<{ id: string; percent: number; stage: string }>("preview-progress", ({ payload }) => {
      if (payload.id !== id) return;
      setPercent(payload.percent);
      setStage(payload.stage);
    });
    listening.then(async () => {
      try {
        if (stale) return;
        const result = await invoke<Preview>("preview_file", {
          id,
          path: item.info.path,
          options: {
            ...options,
            clipStart: parseTime(item.clip?.from ?? ""),
            clipEnd: parseTime(item.clip?.to ?? ""),
          },
          customPath,
          start: at,
        });
        const [before, after] = await Promise.all(
          (["before", "after"] as const).map(async (which) => {
            const bytes = await invoke<ArrayBuffer>("preview_video", { preview: result.id, which });
            const url = URL.createObjectURL(new Blob([bytes], { type: result.mime }));
            made.push(url);
            return url;
          }),
        );
        if (stale) return;
        time.current = 0;
        setPreview(result);
        setUrls({ before, after });
      } catch (e) {
        if (!stale) setError(String(e));
      }
    });
    return () => {
      stale = true;
      invoke("cancel_job", { id });
      listening.then((off) => off());
      made.forEach(URL.revokeObjectURL);
    };
  }, [item, options, customPath, at]);

  const close = () => {
    invoke("close_preview");
    props.onClose();
  };
  const show = (next: Side) => {
    time.current = video.current?.currentTime ?? 0;
    setSide(next);
  };

  return (
    <div
      className="fixed inset-0 z-20 flex animate-fade items-center justify-center bg-black/50"
      onKeyDown={(e) => e.key === "Escape" && close()}
    >
      <div role="dialog" aria-modal="true" aria-label="Preview" className="flex max-h-[94%] w-[640px] max-w-[94%] animate-pop flex-col gap-3 rounded-xl border border-line bg-card p-4 shadow-lg">
        <div className="flex items-center gap-2">
          <Eye size={16} weight="bold" />
          <h2 className="min-w-0 flex-1 truncate font-display font-semibold">5-second preview · {item.info.name}</h2>
          <button className="icon-btn" aria-label="Close preview" autoFocus onClick={close}>
            <X size={14} />
          </button>
        </div>

        {error ? (
          <p className="rounded-md border border-line bg-canvas p-3 select-text">{error}</p>
        ) : !urls || !preview ? (
          <div className="flex h-72 flex-col items-center justify-center gap-3">
            <span className="text-muted" role="status">{stage}…</span>
            <div role="progressbar" aria-valuenow={Math.floor(percent)} aria-valuemin={0} aria-valuemax={100} className="h-1.5 w-64 overflow-hidden rounded-full bg-line">
              <div className="sheen relative h-full overflow-hidden rounded-full bg-accent transition-[width]" style={{ width: `${percent}%` }} />
            </div>
          </div>
        ) : (
          <>
            <div className="relative flex h-72 min-h-0 items-center justify-center overflow-hidden rounded-lg bg-black">
              {unplayable ? (
                <button className="btn" onClick={() => invoke("open_preview", { preview: preview.id, which: side })}>
                  <ArrowSquareOut size={14} />
                  Open in your video player
                </button>
              ) : (
                <video
                  ref={video}
                  key={side}
                  src={urls[side]}
                  className="h-full w-full object-contain"
                  autoPlay
                  loop
                  muted
                  controls
                  onLoadedMetadata={(e) => (e.currentTarget.currentTime = time.current)}
                  onError={() => setUnplayable(true)}
                />
              )}
            </div>
            <div className="flex items-center gap-2">
              {(["before", "after"] as const).map((which) => (
                <button key={which} className={`btn ${side === which ? "btn-preset" : ""}`} aria-pressed={side === which} onClick={() => show(which)}>
                  {which === "before" ? "Original" : "Compressed"}
                </button>
              ))}
              <span className="ml-auto text-right">
                <span className="font-mono font-semibold">about {preview.estimatedSizeLabel}</span>
                <span className="text-muted"> for the whole file · {preview.format}</span>
              </span>
            </div>
            {preview.note && <p className="text-muted">{preview.note}</p>}
          </>
        )}

        {preview && preview.total > preview.length + 0.5 && (
          <label className="flex items-center gap-2 text-[11px] text-muted">
            <span className="w-16 font-mono">From {clock(preview.start)}</span>
            <input
              key={preview.id}
              type="range"
              className="flex-1"
              aria-label="Where the preview starts"
              min={0}
              max={preview.total - preview.length}
              step={0.5}
              defaultValue={preview.start - clipStart}
              onPointerUp={(e) => setAt(Number(e.currentTarget.value))}
              onKeyUp={(e) => e.key.startsWith("Arrow") && setAt(Number(e.currentTarget.value))}
            />
          </label>
        )}
      </div>
    </div>
  );
}
