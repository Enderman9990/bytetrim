// The small window "Compress with ByteTrim" opens from the file manager.
import { remember } from "./recent";
import { ArrowSquareOut, CheckCircle, FolderOpen, Scissors, WarningCircle, X } from "@phosphor-icons/react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useEffect, useRef, useState } from "react";
import { DEFAULT_OPTIONS, type FileInfo, type Options, type TrimResult } from "./types";

interface Job {
  id: string;
  info: FileInfo;
  percent: number;
  result?: TrimResult;
  error?: string;
}

function stored<T>(key: string, fallback: T): T {
  try {
    const value = JSON.parse(localStorage.getItem(`bytetrim.${key}`) ?? "null");
    return value ?? fallback;
  } catch {
    return fallback;
  }
}

const folder = (path: string) => path.replace(/[\\/][^\\/]*$/, "");

export default function Quick() {
  const [jobs, setJobs] = useState<Job[]>([]);
  const [finished, setFinished] = useState(false);
  const queue = useRef<Job[]>([]);
  const working = useRef(false);
  const current = useRef<string | null>(null);
  const closing = useRef(false);
  const all = useRef<Job[]>([]);

  const close = () => {
    closing.current = true;
    queue.current = [];
    if (current.current) invoke("cancel_job", { id: current.current });
    else invoke("close_quick");
  };

  useEffect(() => {
    document.documentElement.classList.toggle("dark", stored("theme", "dark") === "dark");
    const options: Options = { ...DEFAULT_OPTIONS, ...stored<Partial<Options>>("options", {}) };
    const customPath = stored<string | null>("ffmpeg", null);
    const silent = stored("silent", false);

    const patch = (id: string, change: Partial<Job>) => {
      all.current = all.current.map((j) => (j.id === id ? { ...j, ...change } : j));
      setJobs(all.current);
    };
    const run = async () => {
      if (working.current) return;
      working.current = true;
      setFinished(false);
      let job: Job | undefined;
      while ((job = queue.current.shift())) {
        current.current = job.id;
        try {
          const result = await invoke<TrimResult>("trim_file", { id: job.id, path: job.info.path, options, customPath });
          patch(job.id, { result, percent: 100 });
          remember(result.outputPath, result.outputSizeLabel);
        } catch (e) {
          patch(job.id, { error: String(e) });
        }
      }
      current.current = null;
      working.current = false;
      if (closing.current) return void invoke("close_quick");
      setFinished(true);
      if (silent) {
        const done = all.current.filter((j) => j.result);
        const failed = all.current.length - done.length;
        await invoke("notify", {
          title: failed ? `ByteTrim: ${failed} failed` : "ByteTrim is done",
          body: done.length ? `${done.length} saved in ${folder(done[0].result!.outputPath)}` : (all.current[0]?.error ?? "Nothing was saved"),
        });
        invoke("close_quick");
      }
    };
    const take = async () => {
      const paths = await invoke<string[]>("take_quick_files");
      if (!paths.length) return;
      const infos = await invoke<FileInfo[]>("inspect_files", { paths, customPath });
      const added = infos.map((info) => ({ id: `quick-${crypto.randomUUID()}`, info, percent: 0 }));
      all.current = [...all.current, ...added];
      queue.current.push(...added);
      setJobs(all.current);
      run();
    };

    const listening = Promise.all([
      listen("quick-files", take),
      listen("quick-close", close),
      listen<{ id: string; percent: number }>("trim-progress", ({ payload }) => patch(payload.id, { percent: payload.percent })),
    ]);
    // Without its tools a video cannot be compressed; fetch them first.
    listening.then(() => invoke("install_tools").catch(console.warn)).then(take);
    return () => {
      listening.then((offs) => offs.forEach((off) => off()));
    };
  }, []);

  const done = jobs.filter((j) => j.result);
  const folders = [...new Set(done.map((j) => folder(j.result!.outputPath)))];

  return (
    <div className="flex h-full flex-col">
      <header className="flex h-11 shrink-0 items-center gap-2 border-b border-line bg-card px-3">
        <Scissors size={16} weight="bold" />
        <h1 className="mr-auto font-display font-bold">{finished ? "Done" : "Compressing…"}</h1>
        <button className="icon-btn" aria-label={finished ? "Close" : "Cancel"} onClick={close}>
          <X size={14} />
        </button>
      </header>
      <ul className="min-h-0 flex-1 overflow-y-auto">
        {jobs.map((j) => (
          <li key={j.id} className="relative flex animate-rise items-center gap-2 border-b border-line px-3 py-2">
            {j.result && <CheckCircle size={16} weight="bold" className="shrink-0" />}
            {j.error && <WarningCircle size={16} weight="bold" className="shrink-0 text-accent" />}
            <span className="min-w-0 flex-1 truncate" title={j.error ?? j.info.path}>
              {j.error ? `${j.info.name}: ${j.error}` : j.info.name}
            </span>
            <span className="font-mono text-xs whitespace-nowrap tabular-nums">
              {j.result ? `${j.info.sizeLabel} → ${j.result.outputSizeLabel}` : j.error ? "" : `${Math.floor(j.percent)}%`}
            </span>
            {!j.result && !j.error && <div className="sheen absolute bottom-0 left-0 h-0.5 overflow-hidden bg-accent transition-[width]" style={{ width: `${j.percent}%` }} />}
          </li>
        ))}
      </ul>
      <footer className="shrink-0 border-t border-line bg-card p-3">
        {finished && done.length > 0 && (
          <p className="mb-2 truncate text-[11px] text-muted" title={folders.join("\n")}>
            Saved {done.length === 1 ? "as " + done[0].result!.outputPath : folders.length === 1 ? `${done.length} files in ${folders[0]}` : `${done.length} files in ${folders.length} folders`}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <button className="btn mr-auto" onClick={() => invoke("open_main")}>
            <ArrowSquareOut size={14} /> Open ByteTrim
          </button>
          {done.length > 0 && (
            <button className="btn" onClick={() => invoke("copy_files", { paths: done.map((j) => j.result!.outputPath) })}>Copy</button>
          )}
          {done.length > 0 && (
            <button className="btn btn-primary" onClick={() => revealItemInDir(done[0].result!.outputPath).catch(console.error)}>
              <FolderOpen size={14} weight="bold" /> Show in folder
            </button>
          )}
        </div>
      </footer>
    </div>
  );
}
