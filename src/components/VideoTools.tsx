import { ArrowClockwise, FlipHorizontal, FolderOpen, MusicNote, SpeakerSlash, Wrench, X } from "@phosphor-icons/react";
import { invoke } from "@tauri-apps/api/core";
import { remember } from "../recent";
import { listen } from "@tauri-apps/api/event";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useEffect, useRef, useState } from "react";
import { parseTime, type Item, type Options } from "../types";

type Saved = { outputPath: string; sizeLabel: string };
const EDGES = ["Left", "Top", "Right", "Bottom"];
const NONE = [0, 0, 0, 0];

/** Remove or save the sound, or rotate, crop and resize one video. */
export function VideoTools(props: { item: Item; options: Options; customPath: string | null; onClose: () => void }) {
  const { item, options, customPath } = props;
  const [rotate, setRotate] = useState(0);
  const [flip, setFlip] = useState(false);
  const [crop, setCrop] = useState(NONE);
  const [size, setSize] = useState(0);
  const [frame, setFrame] = useState<string | null>(null);
  const [percent, setPercent] = useState<number | null>(null);
  const [saved, setSaved] = useState<Saved | null>(null);
  const [error, setError] = useState<string | null>(null);
  const job = useRef<string | null>(null);
  const busy = percent !== null;

  useEffect(() => {
    invoke<string[]>("thumbnails", { path: item.info.path, duration: item.info.duration ?? 0, customPath })
      .then((f) => setFrame(f[Math.floor(f.length / 2)] ?? null))
      .catch(console.warn);
    const listening = listen<{ id: string; percent: number }>("edit-progress", ({ payload }) => {
      if (payload.id === job.current) setPercent(payload.percent);
    });
    return () => {
      listening.then((off) => off());
    };
  }, [item, customPath]);

  const run = async (tool: "mute" | "audio" | "transform") => {
    job.current = `edit-${crypto.randomUUID()}`;
    setPercent(0);
    setSaved(null);
    setError(null);
    try {
      const made = await invoke<Saved>("edit_video", {
        id: job.current,
        path: item.info.path,
        options: {
          tool,
          rotate,
          flip,
          crop,
          size: size || null,
          clipStart: parseTime(item.clip?.from ?? ""),
          clipEnd: parseTime(item.clip?.to ?? ""),
          stripMetadata: options.stripMetadata,
          outputDir: options.outputDir,
        },
        customPath,
      });
      setSaved(made);
      remember(made.outputPath, made.sizeLabel);
    } catch (e) {
      if (String(e) !== "Cancelled") setError(String(e));
    }
    job.current = null;
    setPercent(null);
  };
  const close = () => {
    if (job.current) invoke("cancel_job", { id: job.current });
    props.onClose();
  };

  const changed = rotate !== 0 || flip || size !== 0 || crop.some((c) => c > 0);
  const sideways = rotate % 180 !== 0;
  const ratio = item.info.width && item.info.height ? item.info.width / item.info.height : 16 / 9;
  const shown = sideways ? 1 / ratio : ratio;
  const height = Math.min(144, 280 / shown);

  return (
    <div className="fixed inset-0 z-20 flex animate-fade items-center justify-center bg-black/50" onKeyDown={(e) => e.key === "Escape" && close()}>
      <div role="dialog" aria-modal="true" aria-label="Video tools" className="flex max-h-[94%] w-[600px] max-w-[94%] animate-pop flex-col gap-3 overflow-y-auto rounded-xl border border-line bg-card p-4 shadow-lg">
        <div className="flex items-center gap-2">
          <Wrench size={16} weight="bold" />
          <h2 className="min-w-0 flex-1 truncate font-display font-semibold">Video tools · {item.info.name}</h2>
          <button className="icon-btn" aria-label="Close" autoFocus onClick={close}>
            <X size={14} />
          </button>
        </div>

        <div className="flex gap-2">
          <button className="btn flex-1" disabled={busy} onClick={() => run("mute")}>
            <SpeakerSlash size={14} /> Remove sound
          </button>
          <button className="btn flex-1" disabled={busy} onClick={() => run("audio")}>
            <MusicNote size={14} /> Save sound as MP3
          </button>
        </div>

        <div className="flex gap-3 border-t border-line pt-3">
          <div className="flex h-40 w-72 shrink-0 items-center justify-center overflow-hidden rounded-lg border border-line bg-black">
            <div className="relative overflow-hidden" style={{ width: height * shown, height }}>
              {frame && (
                <img
                  src={frame}
                  alt="Frame from the video"
                  className="absolute top-1/2 left-1/2 max-w-none"
                  style={{
                    width: sideways ? height : height * shown,
                    height: sideways ? height * shown : height,
                    transform: `translate(-50%, -50%) scaleX(${flip ? -1 : 1}) rotate(${rotate}deg)`,
                  }}
                />
              )}
              {/* What will be cut away is darkened. */}
              <div
                className="pointer-events-none absolute border border-accent shadow-[0_0_0_999px_rgb(0_0_0/0.65)]"
                style={{ left: `${crop[0]}%`, top: `${crop[1]}%`, right: `${crop[2]}%`, bottom: `${crop[3]}%` }}
              />
            </div>
          </div>
          <div className="flex min-w-0 flex-1 flex-col gap-1.5">
            <div className="flex gap-2">
              <button className="btn flex-1" disabled={busy} onClick={() => setRotate((rotate + 90) % 360)}>
                <ArrowClockwise size={14} /> {rotate}°
              </button>
              <button className={`btn flex-1 ${flip ? "btn-on" : ""}`} aria-pressed={flip} disabled={busy} onClick={() => setFlip(!flip)}>
                <FlipHorizontal size={14} /> Mirror
              </button>
            </div>
            {EDGES.map((edge, i) => (
              <label key={edge} className="flex items-center gap-2 text-[11px] text-muted">
                <span className="w-12">{edge}</span>
                <input type="range" className="min-w-0 flex-1" aria-label={`Crop ${edge.toLowerCase()}`} min={0} max={45} value={crop[i]} disabled={busy} onChange={(e) => setCrop(crop.map((c, n) => (n === i ? Number(e.target.value) : c)))} />
                <span className="w-8 text-right font-mono">{crop[i]}%</span>
              </label>
            ))}
          </div>
        </div>

        <div className="flex items-center gap-2">
          <label className="mr-auto flex items-center gap-2 text-[11px] font-semibold text-muted">
            Size
            <select className="field" aria-label="Size" value={size} disabled={busy} onChange={(e) => setSize(Number(e.target.value))}>
              <option value={0}>Original</option>
              {[1080, 720, 480, 360].map((s) => (
                <option key={s} value={s}>{s}p</option>
              ))}
            </select>
          </label>
          {busy ? (
            <button className="btn w-32" onClick={() => job.current && invoke("cancel_job", { id: job.current })}>
              Cancel {Math.floor(percent)}%
            </button>
          ) : (
            <button className="btn btn-primary w-32" disabled={!changed} onClick={() => run("transform")}>
              Save copy
            </button>
          )}
        </div>

        {error && <p className="rounded-md border border-line bg-canvas p-2 select-text">{error}</p>}
        {saved && (
          <div className="flex animate-rise items-center gap-2 rounded-md border border-line bg-canvas p-2">
            <span className="min-w-0 flex-1 truncate" title={saved.outputPath}>
              Saved {saved.outputPath.split(/[\\/]/).pop()} · {saved.sizeLabel}
            </span>
            <button className="btn h-7" onClick={() => revealItemInDir(saved.outputPath).catch(console.error)}>
              <FolderOpen size={14} /> Show in folder
            </button>
          </div>
        )}
      </div>
    </div>
  );
}
