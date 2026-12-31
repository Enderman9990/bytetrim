import {
  CheckCircle,
  Copy,
  FilmStrip,
  Eye,
  FileAudio,
  FileImage,
  FilePdf,
  FileVideo,
  FolderOpen,
  MapPin,
  Scissors,
  Warning,
  Wrench,
  X,
} from "@phosphor-icons/react";
import { invoke } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useEffect, useState } from "react";
import { draggableFile } from "../drag";
import { parseTime, type Estimate, type Item } from "../types";

const ICONS = { video: FileVideo, audio: FileAudio, image: FileImage, pdf: FilePdf };

function details(item: Item): string {
  const { width, height, duration, pages } = item.info;
  const parts: string[] = [];
  if (width && height) parts.push(`${width}×${height}`);
  if (duration) {
    const s = Math.round(duration);
    parts.push(`${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`);
  }
  if (pages) parts.push(`${pages} ${pages === 1 ? "page" : "pages"}`);
  return parts.join(" · ");
}

/** Counts from zero to `target` once, then stops requesting frames. */
function useCountUp(target: number | undefined) {
  const [value, setValue] = useState(0);
  useEffect(() => {
    if (target === undefined) return setValue(0);
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) return setValue(target);
    let frame = 0;
    // Timed from the first frame: a frame's timestamp can precede performance.now().
    let start: number | undefined;
    const step = (now: number) => {
      start ??= now;
      const t = Math.min((now - start) / 500, 1);
      setValue(target * (1 - (1 - t) ** 3));
      if (t < 1) frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [target]);
  return value;
}

type Clip = Item["clip"];

function ClipInput({ label, value, placeholder, onChange }: { label: string; value: string; placeholder: string; onChange: (v: string) => void }) {
  const bad = value.trim() !== "" && parseTime(value) === null;
  return (
    <label className="flex shrink-0 items-center gap-1 text-[11px] whitespace-nowrap text-muted">
      {label}
      <input
        className={`field h-6 w-16 font-mono text-[11px] text-ink select-text ${bad ? "border-ink" : ""}`}
        value={value}
        placeholder={placeholder}
        aria-invalid={bad}
        onChange={(e) => onChange(e.target.value)}
      />
    </label>
  );
}

function Row({ onHidden, estimate, item, index, locked, onRemove, onClip, onPreview, onTimeline, onTools }: { onHidden: () => void; estimate?: Estimate; onTools: () => void; item: Item; index: number; locked: boolean; onRemove: () => void; onClip: (clip: Clip) => void; onPreview?: () => void; onTimeline: () => void }) {
  const [cutting, setCutting] = useState(item.clip !== undefined);
  const cuttable = item.info.kind === "video" || item.info.kind === "audio";
  const [leaving, setLeaving] = useState(false);
  const remove = () => {
    setLeaving(true);
    setTimeout(onRemove, 180);
  };
  const Icon = ICONS[item.info.kind];
  const { result, info } = item;
  const problem = item.error ?? (item.status === "ready" ? info.error : null);
  const savings = useCountUp(result?.savingsPercent);

  return (
    <li
      className={`${leaving ? "row-leaving" : ""} relative flex animate-rise items-center gap-3 border-b border-line px-3 py-2 transition-colors last:border-b-0 hover:bg-canvas`}
      style={{ animationDelay: `${Math.min(index, 10) * 35}ms` }}
    >
      <span {...draggableFile(result?.outputPath)} className={`flex size-9 shrink-0 items-center justify-center rounded-lg border border-line text-muted ${result ? "cursor-grab" : ""}`}>
        {item.status === "done" ? (
          <CheckCircle size={20} weight="bold" className="animate-pop text-ink" />
        ) : (
          <Icon size={20} />
        )}
      </span>
      <div className="min-w-0 flex-1">
        <div className={`truncate font-medium ${result ? "cursor-grab" : ""}`} title={info.path} {...draggableFile(result?.outputPath)}>
          {info.name}
        </div>
        <div className="flex min-w-0 items-center gap-2 overflow-hidden text-[11px] text-muted">
          {!(cutting && !locked) && <span className="font-mono whitespace-nowrap">{details(item)}</span>}
          {cutting && !locked && (
            <span className="flex animate-fade items-center gap-2">
              <ClipInput label="Keep from" value={item.clip?.from ?? ""} placeholder="0:00" onChange={(from) => onClip({ from, to: item.clip?.to ?? "" })} />
              <ClipInput label="to" value={item.clip?.to ?? ""} placeholder="end" onChange={(to) => onClip({ from: item.clip?.from ?? "", to })} />
              {info.duration !== null && (
                <button className="icon-btn size-6" title="Pick on a timeline" aria-label="Pick on a timeline" onClick={onTimeline}>
                  <FilmStrip size={14} />
                </button>
              )}
            </span>
          )}
          {info.metadataTags.length > 0 && (
            <button
              className={`inline-flex shrink-0 items-center gap-0.5 rounded border px-1 font-semibold transition-colors hover:bg-line ${
                info.hasGps ? "border-ink text-ink" : "border-line"
              }`}
              title={`${info.metadataTags.join(", ")}. Click to see the details.`}
              onClick={onHidden}
            >
              {info.hasGps && <MapPin size={11} weight="bold" />}
              {info.hasGps ? "GPS" : info.kind === "image" ? "EXIF" : "META"}
            </button>
          )}
          {problem ? (
            <span className="truncate font-medium text-ink" title={problem}>
              Error: {problem}
            </span>
          ) : item.status === "working" ? (
            <span className="truncate">{item.stage}</span>
          ) : (
            result?.note && <span className="truncate">{result.note}</span>
          )}
        </div>
      </div>

      <div className="grid shrink-0 grid-cols-[76px_76px_60px] items-baseline gap-2 text-right font-mono text-xs tabular-nums">
        <span className="text-muted">{info.sizeLabel}</span>
        {result || item.status === "working" || !estimate ? (
          <span className="font-semibold">{result?.outputSizeLabel ?? (item.status === "working" ? "" : "—")}</span>
        ) : (
          <span className={`animate-fade whitespace-nowrap ${estimate.warning ? "text-accent" : "text-muted"}`} title={estimate.warning ?? "Estimated size"}>
            {estimate.size}
          </span>
        )}
        <span className="font-semibold">
          {result
            ? `${savings >= 0 ? "−" : "+"}${Math.abs(savings).toFixed(1)}%`
            : item.status === "working"
              ? `${Math.floor(item.percent)}%`
              : estimate && (
                  <span className={`flex items-center justify-end gap-0.5 text-[11px] font-normal whitespace-nowrap ${estimate.warning ? "text-accent" : "text-muted"}`} title={estimate.warning ?? "Estimated size"}>
                    {estimate.warning && <Warning size={11} weight="bold" className="shrink-0" />}
                    {estimate.detail === "already fits" ? "fits" : estimate.detail}
                  </span>
                )}
        </span>
      </div>

      <div className="flex w-44 shrink-0 justify-end">
        {onPreview && (info.kind === "video" || info.kind === "image") && !info.error && !locked && (
          <button className="icon-btn" title={info.kind === "video" ? "Preview 5 seconds" : "Compare before and after"} aria-label={info.kind === "video" ? "Preview 5 seconds" : "Compare before and after"} onClick={onPreview}>
            <Eye size={16} />
          </button>
        )}
        {info.kind === "video" && !info.error && !locked && (
          <button className="icon-btn" title="Video tools: sound, rotate, crop, resize" aria-label="Video tools" onClick={onTools}>
            <Wrench size={15} />
          </button>
        )}
        {info.kind === "pdf" && !info.error && !locked && (
          <button className="icon-btn" title="PDF tools: pages, split, join" aria-label="PDF tools" onClick={onTools}>
            <Wrench size={15} />
          </button>
        )}
        {cuttable && !locked && (
          <button
            className={`icon-btn ${cutting ? "bg-line text-ink" : ""}`}
            title="Cut a part of this file"
            aria-label="Cut a part of this file"
            aria-pressed={cutting}
            onClick={() => {
              if (cutting) onClip(undefined);
              setCutting(!cutting);
            }}
          >
            <Scissors size={15} />
          </button>
        )}
        {result && (
          <button
            className="icon-btn"
            title="Copy the result"
            aria-label="Copy the result"
            onClick={() => invoke("copy_files", { paths: [result.outputPath] }).catch(console.error)}
          >
            <Copy size={15} />
          </button>
        )}
        {result && (
          <button
            className="icon-btn"
            title="Reveal in Folder"
            aria-label="Reveal in Folder"
            onClick={() => revealItemInDir(result.outputPath).catch(console.error)}
          >
            <FolderOpen size={16} />
          </button>
        )}
        {!locked && (
          <button className="icon-btn" title="Remove" aria-label="Remove" onClick={remove}>
            <X size={14} />
          </button>
        )}
      </div>

      {item.status === "working" && (
        <div
          className="sheen absolute bottom-0 left-0 h-0.5 overflow-hidden bg-accent transition-[width] duration-300"
          style={{ width: `${Math.max(item.percent, 2)}%` }}
        />
      )}
    </li>
  );
}

export function Queue(props: { onHidden: (id: string) => void; estimates: Record<string, Estimate>; items: Item[]; locked: boolean; onRemove: (id: string) => void; onClip: (id: string, clip: Clip) => void; onPreview?: (id: string) => void; onTimeline: (id: string) => void; onTools: (id: string) => void }) {
  return (
    <ul className="min-h-0 flex-1 overflow-x-hidden overflow-y-auto">
      {props.items.map((item, index) => (
        <Row key={item.id} estimate={props.estimates[item.id]} item={item} index={index} locked={props.locked} onRemove={() => props.onRemove(item.id)} onClip={(clip) => props.onClip(item.id, clip)} onPreview={props.onPreview && (() => props.onPreview?.(item.id))} onTimeline={() => props.onTimeline(item.id)} onTools={() => props.onTools(item.id)} onHidden={() => props.onHidden(item.id)} />
      ))}
    </ul>
  );
}
