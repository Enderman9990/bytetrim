export type Kind = "video" | "audio" | "image" | "pdf";

export interface FileInfo {
  path: string;
  name: string;
  size: number;
  sizeLabel: string;
  kind: Kind;
  width: number | null;
  height: number | null;
  duration: number | null;
  fps: number | null;
  hasAudio: boolean;
  pages: number | null;
  metadataTags: string[];
  hasGps: boolean;
  error: string | null;
}

export interface Estimate {
  size: string;
  detail: string;
  warning: string | null;
}

export interface TrimResult {
  outputPath: string;
  outputSize: number;
  outputSizeLabel: string;
  savingsPercent: number;
  note: string | null;
}

export interface FfmpegStatus {
  found: boolean;
  ffmpeg: string | null;
  ffprobe: string | null;
  version: string | null;
  error: string | null;
}

export interface Item {
  id: string;
  info: FileInfo;
  status: "ready" | "working" | "done" | "failed";
  percent: number;
  stage: string;
  result?: TrimResult;
  error?: string;
  /** Part of a video or audio file to keep, as typed. */
  clip?: { from: string; to: string };
}

/** Mirrors `TrimOptions` in src-tauri/src/options.rs. */
export interface Options {
  mode: "target" | "crf" | "strip";
  targetMb: number;
  crf: number;
  encoder: "auto" | "h264" | "h264gpu" | "h265" | "av1";
  speed: "fast" | "balanced" | "max";
  resolution: number | null;
  fps: number | null;
  audioBitrate: number | null;
  audioFormat: "auto" | "mp3" | "opus" | "aac";
  container: "keep" | "mp4" | "webm" | "mkv";
  imageFormat: "keep" | "webp" | "jpeg" | "png";
  imageQuality: number;
  pdfQuality: number;
  pdfDpi: number | null;
  pdfGrayscale: boolean;
  twoPass: boolean;
  stripMetadata: boolean;
  outputDir: string | null;
  /** Set once anything in Advanced is changed; only the UI reads it. */
  custom: boolean;
}

export const DEFAULT_OPTIONS: Options = {
  mode: "target",
  targetMb: 9.5,
  crf: 23,
  encoder: "auto",
  speed: "balanced",
  resolution: 0,
  fps: null,
  audioBitrate: 128,
  audioFormat: "auto",
  container: "mp4",
  imageFormat: "keep",
  imageQuality: 80,
  pdfQuality: 80,
  pdfDpi: null,
  pdfGrayscale: false,
  twoPass: true,
  stripMetadata: true,
  outputDir: null,
  custom: false,
};

export const PRESETS = [
  { name: "Discord", mb: 9.5 },
  { name: "Social", mb: 24 },
  { name: "Nitro", mb: 48 },
];

export const EXTENSIONS = [
  "mp4", "mov", "mkv", "webm", "avi", "m4v", "ts", "flv", "wmv",
  "mp3", "wav", "flac", "m4a", "aac", "ogg", "opus",
  "png", "jpg", "jpeg", "webp", "heic", "heif", "tiff", "tif", "bmp",
  "pdf",
];

export interface ShareStatus {
  downloads: number;
  expiresAt: number | null;
  expired: boolean;
}

export interface ShareLinks {
  localUrl: string;
  publicUrl: string | null;
  error: string | null;
}

/** "90", "1:30" or "1:02:03" to seconds; null when empty or not a time. */
export function parseTime(text: string): number | null {
  const parts = text.trim().split(":");
  if (!text.trim() || parts.length > 3 || parts.some((p) => !/^\d+(\.\d+)?$/.test(p))) return null;
  return parts.reduce((total, p) => total * 60 + Number(p), 0);
}

/** The settings Advanced controls: presets reset these, Custom brings yours back. */
export function tuning(o: Options) {
  const { mode, crf, encoder, speed, resolution, fps, audioBitrate, audioFormat, container, imageFormat, imageQuality, twoPass } = o;
  return { mode, crf, encoder, speed, resolution, fps, audioBitrate, audioFormat, container, imageFormat, imageQuality, twoPass };
}
