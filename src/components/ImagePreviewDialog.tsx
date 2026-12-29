import { Eye, X } from "@phosphor-icons/react";
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import type { Item, Options } from "../types";

interface Result {
  before: string;
  after: string;
  sizeLabel: string;
  note: string | null;
}

export function ImagePreviewDialog(props: { item: Item; options: Options; onClose: () => void }) {
  const { item, options } = props;
  const [result, setResult] = useState<Result | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [split, setSplit] = useState(50);

  useEffect(() => {
    let stale = false;
    invoke<Result>("image_preview", { path: item.info.path, options })
      .then((r) => !stale && setResult(r))
      .catch((e) => !stale && setError(String(e)));
    return () => {
      stale = true;
      invoke("close_preview");
    };
  }, [item, options]);

  return (
    <div className="fixed inset-0 z-20 flex animate-fade items-center justify-center bg-black/50" onKeyDown={(e) => e.key === "Escape" && props.onClose()}>
      <div role="dialog" aria-modal="true" aria-label="Image preview" className="flex max-h-[94%] w-[640px] max-w-[94%] animate-pop flex-col gap-3 rounded-xl border border-line bg-card p-4 shadow-lg">
        <div className="flex items-center gap-2">
          <Eye size={16} weight="bold" />
          <h2 className="min-w-0 flex-1 truncate font-display font-semibold">Before and after · {item.info.name}</h2>
          <button className="icon-btn" aria-label="Close preview" autoFocus onClick={props.onClose}>
            <X size={14} />
          </button>
        </div>
        {error ? (
          <p className="rounded-md border border-line bg-canvas p-3 select-text">{error}</p>
        ) : !result ? (
          <div className="flex h-72 items-center justify-center text-muted" role="status">Compressing…</div>
        ) : (
          <>
            <div className="relative h-72 overflow-hidden rounded-lg bg-black">
              <img src={result.after} alt="Compressed" className="absolute inset-0 size-full object-contain" />
              <img src={result.before} alt="Original" className="absolute inset-0 size-full bg-black object-contain" style={{ clipPath: `inset(0 ${100 - split}% 0 0)` }} />
              <div className="pointer-events-none absolute inset-y-0 w-0.5 bg-accent" style={{ left: `${split}%` }} />
              <span className="absolute top-2 left-2 rounded bg-black/60 px-1.5 text-[11px] text-white">Original</span>
              <span className="absolute top-2 right-2 rounded bg-black/60 px-1.5 text-[11px] text-white">Compressed</span>
              <input type="range" min={0} max={100} value={split} aria-label="Compare original and compressed" onChange={(e) => setSplit(Number(e.target.value))} className="absolute inset-0 size-full cursor-ew-resize opacity-0" />
            </div>
            <div className="flex items-baseline justify-between gap-3">
              <span className="text-muted">{result.note ?? "Drag across the picture to compare."}</span>
              <span className="font-mono font-semibold whitespace-nowrap">
                {item.info.sizeLabel} → {result.sizeLabel}
              </span>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
