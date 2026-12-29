import { FileAudio, FileImage, FilePdf, FilePlus, FileVideo, FolderPlus } from "@phosphor-icons/react";

const FAN = [
  { Icon: FileVideo, rest: "-translate-x-16 translate-y-2 -rotate-12", out: "-translate-x-24 translate-y-3 -rotate-[18deg]" },
  { Icon: FileAudio, rest: "-translate-x-6 -translate-y-1 -rotate-3", out: "-translate-x-8 -translate-y-3 -rotate-6" },
  { Icon: FileImage, rest: "translate-x-6 -translate-y-1 rotate-3", out: "translate-x-8 -translate-y-3 rotate-6" },
  { Icon: FilePdf, rest: "translate-x-16 translate-y-2 rotate-12", out: "translate-x-24 translate-y-3 rotate-[18deg]" },
];

export function Dropzone(props: {
  dragging: boolean;
  notice: string | null;
  onFiles: () => void;
  onFolder: () => void;
}) {
  const { dragging } = props;
  return (
    <div
      className={`group relative flex flex-1 animate-fade flex-col items-center justify-center gap-3 rounded-xl transition-colors ${dragging ? "bg-card" : ""}`}
    >
      <svg className="pointer-events-none absolute inset-0 size-full overflow-visible" aria-hidden>
        <rect
          x="0.5"
          y="0.5"
          rx="12"
          fill="none"
          stroke="var(--muted)"
          strokeWidth="1"
          strokeDasharray="8 6"
          className={dragging ? "ants" : "opacity-60"}
          style={{ width: "calc(100% - 1px)", height: "calc(100% - 1px)" }}
        />
      </svg>
      <div className="relative mb-2 flex h-16 w-full items-center justify-center" aria-hidden>
        {FAN.map(({ Icon, rest, out }, i) => (
          <span
            key={i}
            className={`absolute flex h-14 w-12 items-center justify-center rounded-lg border border-line bg-card shadow-sm transition-transform duration-300 ${dragging ? out : rest}`}
          >
            <Icon size={24} className="text-muted" />
          </span>
        ))}
      </div>
      <p className="font-display text-xl font-semibold tracking-tight">
        {dragging ? "Release to add" : "Drop files or folders here"}
      </p>
      <p className="text-muted">Video, audio, images and PDF. Everything stays on this computer.</p>
      <div className="flex gap-2">
        <button className="btn" onClick={props.onFiles}>
          <FilePlus size={14} /> Choose files
        </button>
        <button className="btn" onClick={props.onFolder}>
          <FolderPlus size={14} /> Choose folder
        </button>
      </div>
      {props.notice && <p className="animate-rise">{props.notice}</p>}
    </div>
  );
}
