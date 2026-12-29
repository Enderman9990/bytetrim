import type { ReactNode } from "react";
import type { Kind, Options } from "../types";
import { Switch } from "./Switch";

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <label className="flex min-w-0 animate-fade flex-col gap-1">
      <span className="truncate text-[11px] font-semibold text-muted">{label}</span>
      {children}
    </label>
  );
}

function Select<T extends string | number | null>(props: {
  label: string;
  value: T;
  options: [T, string][];
  onChange: (value: T) => void;
}) {
  return (
    <Field label={props.label}>
      <select
        className="field"
        value={String(props.value)}
        onChange={(e) => props.onChange(props.options.find(([v]) => String(v) === e.target.value)![0])}
      >
        {props.options.map(([value, text]) => (
          <option key={String(value)} value={String(value)}>
            {text}
          </option>
        ))}
      </select>
    </Field>
  );
}

function Slider(props: { label: string; min: number; max: number; value: number; onChange: (v: number) => void }) {
  return (
    <Field label={props.label}>
      <input
        type="range"
        className="h-8 w-full"
        min={props.min}
        max={props.max}
        value={props.value}
        onChange={(e) => props.onChange(Number(e.target.value))}
      />
    </Field>
  );
}

function Group({ name, children }: { name: string; children: ReactNode }) {
  return (
    <fieldset className="grid grid-cols-[48px_1fr] items-end gap-x-3 border-t border-line pt-2 first:border-t-0 first:pt-0">
      <legend className="sr-only">{name}</legend>
      <span className="self-center font-display text-xs font-semibold" aria-hidden>
        {name}
      </span>
      <div className="grid grid-cols-4 items-end gap-x-3 gap-y-2">{children}</div>
    </fieldset>
  );
}

/** Only the settings that affect what is in the queue (video when it is empty). */
export function Advanced(props: {
  options: Options;
  kinds: Set<Kind>;
  onChange: (patch: Partial<Options>) => void;
}) {
  const { options: o, kinds, onChange } = props;
  const video = kinds.has("video") || kinds.size === 0;
  const audio = kinds.has("audio");
  const image = kinds.has("image");

  if (o.mode === "strip") {
    return (
      <p className="border-t border-line bg-card px-3 py-3 text-muted">
        Strip only removes metadata without recompressing, so there is nothing to adjust.
      </p>
    );
  }
  if (!video && !audio && !image) {
    return <p className="border-t border-line bg-card px-3 py-3 text-muted">PDF settings are in the bar above.</p>;
  }

  return (
    <div className="flex flex-col gap-2 border-t border-line bg-card px-3 py-2.5">
      {video && (
        <Group name="Video">
          <Select
            label="Aim for"
            value={o.mode}
            options={[["target", "A file size"], ["crf", "A quality level"]]}
            onChange={(mode) => onChange({ mode })}
          />
          {o.mode === "crf" && (
            <Slider
              label={`Quality CRF ${o.crf} (lower is sharper)`}
              min={18}
              max={32}
              value={o.crf}
              onChange={(crf) => onChange({ crf })}
            />
          )}
          <Select
            label="Resolution"
            value={o.resolution}
            options={[[0, "Auto (stay sharp)"], [null, "Original"], [1080, "1080p"], [720, "720p"], [480, "480p"]]}
            onChange={(resolution) => onChange({ resolution })}
          />
          <Select
            label="Frame rate"
            value={o.fps}
            options={[[null, "Original"], [60, "60 fps"], [30, "30 fps"]]}
            onChange={(fps) => onChange({ fps })}
          />
          <Select
            label="Codec"
            value={o.encoder}
            options={[
              ["auto", "Auto"],
              ["h264", "H.264 CPU"],
              ["h264gpu", "H.264 GPU"],
              ["h265", "H.265 / HEVC"],
              ["av1", "AV1"],
            ]}
            onChange={(encoder) => onChange({ encoder })}
          />
          <Select
            label="Speed"
            value={o.speed}
            options={[["fast", "Fast"], ["balanced", "Balanced"], ["max", "Max Quality"]]}
            onChange={(speed) => onChange({ speed })}
          />
          <Select
            label="Format"
            value={o.container}
            options={[["mp4", "MP4"], ["webm", "WebM"], ["mkv", "MKV"], ["keep", "Keep Original"]]}
            onChange={(container) => onChange({ container })}
          />
          {!audio && (
          <Select
            label="Audio track"
            value={o.audioBitrate}
            options={[[192, "192k"], [128, "128k"], [64, "64k"], [null, "Mute Audio"]]}
            onChange={(audioBitrate) => onChange({ audioBitrate })}
          />
          )}
          {o.mode === "target" && (
        <div className="flex h-8 items-center">
          <Switch label="2-Pass (more accurate)" checked={o.twoPass} onChange={(twoPass) => onChange({ twoPass })} />
        </div>
          )}
        </Group>
      )}
      {audio && (
        <Group name="Audio">
          <Select
            label={video ? "Bitrate (also video sound)" : "Bitrate"}
            value={o.audioBitrate}
            options={[[192, "192k"], [128, "128k"], [64, "64k"], [null, "Mute Audio"]]}
            onChange={(audioBitrate) => onChange({ audioBitrate })}
          />
        <Select
          label="Audio file format"
          value={o.audioFormat}
          options={[["auto", "Auto"], ["mp3", "MP3"], ["opus", "Opus"], ["aac", "AAC"]]}
          onChange={(audioFormat) => onChange({ audioFormat })}
        />
        </Group>
      )}
      {image && (
        <Group name="Images">
          <Select
            label="Image format"
            value={o.imageFormat}
            options={[["keep", "Keep Original"], ["webp", "WebP"], ["jpeg", "JPEG"], ["png", "PNG"]]}
            onChange={(imageFormat) => onChange({ imageFormat })}
          />
          <Slider
            label={`Image quality ${o.imageQuality}%`}
            min={1}
            max={100}
            value={o.imageQuality}
            onChange={(imageQuality) => onChange({ imageQuality })}
          />
        </Group>
      )}
    </div>
  );
}
