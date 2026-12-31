import { Convert, type ConvertItem } from "./components/Convert";
import { ImagePreviewDialog } from "./components/ImagePreviewDialog";
import { Presets, type Preset } from "./components/Presets";
import { Timeline } from "./components/Timeline";
import { VideoTools } from "./components/VideoTools";
import { PdfTools } from "./components/PdfTools";
import { HiddenDialog } from "./components/HiddenDialog";
import { PreviewDialog } from "./components/PreviewDialog";
import { CloseDialog } from "./components/CloseDialog";
import { UpdateDialog, type Update } from "./components/UpdateDialog";
import { ArrowsLeftRight, ClockCounterClockwise, Copy, GearSix, FolderSimple, PencilSimple, Question, Scissors, ShareNetwork, FilePlus, FolderPlus, Moon, SlidersHorizontal, Sun, Trash, X } from "@phosphor-icons/react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useRef, useState } from "react";
import { Advanced } from "./components/Advanced";
import { Dropzone } from "./components/Dropzone";
import { PdfBar } from "./components/PdfBar";
import { Presence } from "./components/Presence";
import { Tutorial } from "./components/Tutorial";
import { ShareDialog } from "./components/ShareDialog";
import { Queue } from "./components/Queue";
import { Settings } from "./components/Settings";
import { RecentDialog } from "./components/RecentDialog";
import { remember } from "./recent";
import { Switch } from "./components/Switch";
import { dragOut } from "./drag";
import { useWindowScale } from "./scale";
import { useStored } from "./storage";
import {
  DEFAULT_OPTIONS,
  EXTENSIONS,
  PRESETS,
  type Estimate,
  type FfmpegStatus,
  type FileInfo,
  type Item,
  type ShareLinks,
  type ShareStatus,
  type TrimResult,
  parseTime,
  tuning,
} from "./types";

const formatSize = (bytes: number) =>
  bytes < 1e6 ? `${(bytes / 1e3).toFixed(1)} KB` : bytes < 1e9 ? `${(bytes / 1e6).toFixed(2)} MB` : `${(bytes / 1e9).toFixed(2)} GB`;

/** Estimated from how long this file has taken so far. */
function withTimeLeft(stage: string, percent: number, since: number): string {
  const elapsed = (Date.now() - since) / 1000;
  if (percent < 5 || elapsed < 2) return stage;
  const left = Math.ceil((elapsed * (100 - percent)) / percent);
  return `${stage} · ${left < 60 ? `${left}s` : `${Math.floor(left / 60)}m ${left % 60}s`} left`;
}

const systemTheme = () => (matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light");

export default function App() {
  useWindowScale();
  const [options, setOptions] = useStored("bytetrim.options", DEFAULT_OPTIONS);
  const [ffmpegPath, setFfmpegPath] = useStored<string | null>("bytetrim.ffmpeg", null);
  const [theme, setTheme] = useStored<string>("bytetrim.theme", systemTheme());
  const [savedCustom, setSavedCustom] = useStored<Partial<ReturnType<typeof tuning>> | null>("bytetrim.custom", null);
  const [customMb, setCustomMb] = useState(() =>
    PRESETS.some((p) => p.mb === options.targetMb) ? "" : String(options.targetMb || ""),
  );
  const [items, setItems] = useState<Item[]>([]);
  const [status, setStatus] = useState<FfmpegStatus | null>(null);
  const [advanced, setAdvanced] = useState(false);
  const [settings, setSettings] = useState(false);
  const [running, setRunning] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [tool, setTool] = useState<{ name: string; percent: number } | null>(null);
  const [toolError, setToolError] = useState<string | null>(null);
  const [share, setShare] = useState<{ links: ShareLinks | null } | null>(null);
  const [shareOpen, setShareOpen] = useState(false);
  const [shareMinutes, setShareMinutes] = useStored("bytetrim.shareMinutes", 1440);
  const [shareStatus, setShareStatus] = useState<ShareStatus | null>(null);
  const [seenTutorial, setSeenTutorial] = useStored("bytetrim.seenTutorial", false);
  const [presets, setPresets] = useStored<Preset[]>("bytetrim.presets", []);
  const [contextMenu, setContextMenu] = useStored("bytetrim.contextMenu", true);
  const [silent, setSilent] = useStored("bytetrim.silent", false);
  const [timeline, setTimeline] = useState<Item | null>(null);
  const [recent, setRecent] = useState(false);
  const started = useRef(0);
  const [tools, setTools] = useState<Item | null>(null);
  const [hidden, setHidden] = useState<Item | null>(null);
  // Effects only run if the screen drew, so this tells the backend it did.
  useEffect(() => {
    invoke("ui_ready").catch(console.warn);
  }, []);
  const [tab, setTab] = useState<"trim" | "convert">("trim");
  const tabRef = useRef(tab);
  tabRef.current = tab;
  const [converting, setConverting] = useState<ConvertItem[]>([]);
  const addConversions = useCallback(async (dropped: string[]) => {
    // Folders become the files inside them.
    const paths = await invoke<string[]>("expand_files", { paths: dropped }).catch(() => dropped);
    setConverting((list) => [
      ...list,
      ...paths.filter((p) => !list.some((i) => i.path === p)).map<ConvertItem>((path) => ({ path, status: "ready", percent: 0 })),
    ]);
  }, []);
  // Dropped or pasted files go to whichever tab is open.
  const [previewing, setPreviewing] = useState<{ item: Item; options: typeof options } | null>(null);
  const [closing, setClosing] = useState(false);
  const [updating, setUpdate] = useState<Update | null>(null);
  const cancelled = useRef(false);
  const current = useRef<string | null>(null);
  const pathRef = useRef(ffmpegPath);
  pathRef.current = ffmpegPath;

  const restarting = updating?.phase === "ready" && !updating.hidden && !running;
  useEffect(() => {
    if (!restarting) return;
    const timer = setTimeout(() => invoke("restart_app"), 1200);
    return () => clearTimeout(timer);
  }, [restarting]);

  const patch = (p: Partial<typeof options>) => setOptions((o) => ({ ...o, ...p }));
  const customise = (p: Partial<typeof options>) => {
    const next = { ...options, ...p, custom: true };
    setOptions(next);
    setSavedCustom(tuning(next));
  };
  const chooseCustom = () => {
    setOptions((o) => ({ ...o, ...savedCustom, custom: true }));
    setAdvanced(true);
  };
  const update = (id: string, p: Partial<Item>) =>
    setItems((list) => list.map((i) => (i.id === id ? { ...i, ...p } : i)));

  useEffect(() => {
    invoke("set_context_menu", { enabled: contextMenu }).catch((e) => setNotice(String(e)));
  }, [contextMenu]);

  useEffect(() => {
    document.documentElement.classList.toggle("dark", theme === "dark");
  }, [theme]);

  const addPaths = useCallback(async (paths: string[]) => {
    if (!paths.length) return;
    setNotice(null);
    try {
      const infos = await invoke<FileInfo[]>("inspect_files", { paths, customPath: pathRef.current });
      if (!infos.length) setNotice("No supported files found.");
      setItems((list) => {
        const known = new Set(list.map((i) => i.info.path));
        const added = infos
          .filter((info) => !known.has(info.path))
          .map<Item>((info) => ({ id: crypto.randomUUID(), info, status: "ready", percent: 0, stage: "" }));
        return [...list, ...added];
      });
    } catch (e) {
      setNotice(String(e));
    }
  }, []);

  // Ctrl/Cmd+V adds copied files, or a copied picture.
  useEffect(() => {
    const onPaste = async (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.key.toLowerCase() !== "v") return;
      if (e.target instanceof HTMLInputElement) return;
      e.preventDefault();
      try {
        const paths = await invoke<string[]>("paste_files");
        if (paths.length) (tabRef.current === "convert" ? addConversions : addPaths)(paths);
        else setNotice("Nothing to paste.");
      } catch (error) {
        setNotice(String(error));
      }
    };
    window.addEventListener("keydown", onPaste);
    return () => window.removeEventListener("keydown", onPaste);
  }, [addPaths]);

  useEffect(() => {
    let alive = true;
    invoke<FfmpegStatus>("ffmpeg_status", { customPath: ffmpegPath }).then((s) => {
      if (!alive) return;
      setStatus(s);
      // Files added while ffmpeg was missing need probing again.
      if (s.found) {
        setItems((list) => {
          const stale = list.filter((i) => i.info.error && i.status === "ready");
          if (!stale.length) return list;
          queueMicrotask(() => addPaths(stale.map((i) => i.info.path)));
          return list.filter((i) => !stale.includes(i));
        });
      }
    });
    return () => {
      alive = false;
    };
  }, [ffmpegPath, addPaths]);

  // Fetch missing tools after launch, keeping the installer small.
  const installTools = useCallback(async () => {
    setToolError(null);
    try {
      await invoke("install_tools");
    } catch (e) {
      setToolError(String(e));
    }
    setTool(null);
    const s = await invoke<FfmpegStatus>("ffmpeg_status", { customPath: pathRef.current });
    setStatus(s);
    if (s.found) {
      setItems((list) => {
        const stale = list.filter((i) => i.info.error && i.status === "ready");
        queueMicrotask(() => addPaths(stale.map((i) => i.info.path)));
        return list.filter((i) => !stale.includes(i));
      });
    }
  }, [addPaths]);

  useEffect(() => {
    const listening = Promise.all([
      listen<{ name: string; percent: number }>("tool-progress", ({ payload }) => {
        if (payload.name === "update") setUpdate((u) => u && { ...u, percent: payload.percent });
        else setTool(payload);
      }),
      listen<string>("update-found", ({ payload }) =>
        setUpdate({ version: payload, percent: 0, phase: "downloading", hidden: false }),
      ),
    ]);
    // Tools first, then updates, so the two never share the progress bar.
    listening.then(installTools).then(async () => {
      try {
        // Started just for a right-click job: do not restart underneath it.
        if (await invoke("started_quietly")) return setTool(null);
        if (await invoke("update_app")) setUpdate((u) => u && { ...u, phase: "ready" });
      } catch (e) {
        // Being offline is normal; only a download that started is worth reporting.
        console.warn(e);
        setUpdate((u) => u && { ...u, phase: "failed", error: String(e) });
      }
      setTool(null);
    });
    return () => {
      listening.then((offs) => offs.forEach((off) => off()));
    };
  }, [installTools]);

  useEffect(() => {
    const listening = listen("close-requested", () => setClosing(true));
    return () => {
      listening.then((off) => off());
    };
  }, []);

  const closeToTray = async () => {
    setClosing(false);
    try {
      await invoke("close_to_tray");
    } catch (e) {
      setNotice(String(e));
    }
  };

  const startShare = async () => {
    setShareOpen(true);
    setShare({ links: null });
    const paths = items.flatMap((i) => (i.result ? [i.result.outputPath] : []));
    try {
      const links = await invoke<ShareLinks>("start_share", { paths, minutes: shareMinutes });
      setShare((s) => s && { links });
    } catch (e) {
      setShare(null);
      setShareOpen(false);
      setNotice(String(e));
    }
  };
  const changeShareMinutes = async (minutes: number) => {
    setShareMinutes(minutes);
    await invoke("share_lifetime", { minutes });
    setShareStatus(await invoke<ShareStatus | null>("share_status"));
  };
  // Downloads and expiry are the backend's to know; ask while a link is up.
  const linked = !!share?.links;
  useEffect(() => {
    if (!linked) return setShareStatus(null);
    const ask = () => invoke<ShareStatus | null>("share_status").then(setShareStatus).catch(console.warn);
    ask();
    const timer = setInterval(ask, 2000);
    return () => clearInterval(timer);
  }, [linked]);
  const stopShare = () => {
    setShare(null);
    setShareOpen(false);
    invoke("stop_share");
  };

  useEffect(() => {
    const progress = listen<{ id: string; percent: number; stage: string }>("trim-progress", ({ payload }) => {
      setItems((list) =>
        list.map((i) =>
          i.id === payload.id && i.status === "working"
            ? { ...i, percent: payload.percent, stage: withTimeLeft(payload.stage, payload.percent, started.current) }
            : i,
        ),
      );
    });
    const drop = getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (dragOut.active) return;
      if (payload.type === "enter") setDragging(true);
      else if (payload.type === "leave") setDragging(false);
      else if (payload.type === "drop") {
        setDragging(false);
        (tabRef.current === "convert" ? addConversions : addPaths)(payload.paths);
      }
    });
    return () => {
      progress.then((off) => off());
      drop.then((off) => off());
    };
  }, [addPaths]);

  const pickFiles = async () => {
    const picked = await open({ multiple: true, filters: [{ name: "Media and PDF", extensions: EXTENSIONS }] });
    if (picked) addPaths(picked);
  };
  const pickFolder = async () => {
    const picked = await open({ directory: true });
    if (picked) addPaths([picked]);
  };
  const pickOutput = async () => {
    const picked = await open({ directory: true, title: "Save trimmed files to" });
    if (picked) patch({ outputDir: picked });
  };

  const trim = async () => {
    const pending = items.filter((i) => i.status !== "done");
    const queue = pending.length ? pending : items;
    cancelled.current = false;
    setRunning(true);
    setAdvanced(false);
    for (const item of queue) {
      if (cancelled.current) break;
      current.current = item.id;
      started.current = Date.now();
      update(item.id, { status: "working", percent: 0, stage: "Starting", error: undefined, result: undefined });
      try {
        const result = await invoke<TrimResult>("trim_file", {
          id: item.id,
          path: item.info.path,
          options: {
            ...options,
            clipStart: parseTime(item.clip?.from ?? ""),
            clipEnd: parseTime(item.clip?.to ?? ""),
          },
          customPath: ffmpegPath,
        });
        update(item.id, { status: "done", percent: 100, result });
        remember(result.outputPath, result.outputSizeLabel);
      } catch (e) {
        const message = String(e);
        update(item.id, message === "Cancelled" ? { status: "ready" } : { status: "failed", error: message });
      }
    }
    current.current = null;
    setRunning(false);
    // Tell someone who has looked away, or sent the app to the tray.
    if (!cancelled.current && (document.hidden || !document.hasFocus())) {
      invoke("notify", { title: "ByteTrim is done", body: `${queue.length} ${queue.length === 1 ? "file" : "files"} processed` });
    }
  };

  const cancel = () => {
    cancelled.current = true;
    if (current.current) invoke("cancel_job", { id: current.current });
  };

  const saved = items.reduce((sum, i) => sum + (i.result ? i.info.size - i.result.outputSize : 0), 0);
  const stripping = options.mode === "strip";
  // Ctrl/Cmd+O adds files, Ctrl/Cmd+Enter trims.
  const shortcuts = useRef({ add: () => {}, trim: () => {} });
  shortcuts.current = {
    add: pickFiles,
    trim: () => {
      if (tabRef.current === "trim" && !running && items.length) trim();
    },
  };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey)) return;
      const action = e.key === "Enter" ? shortcuts.current.trim : e.key.toLowerCase() === "o" ? shortcuts.current.add : null;
      if (!action) return;
      e.preventDefault();
      action();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const finished = items.filter((i) => i.result).length;

  // What each waiting file will probably become, refreshed once settings settle.
  const [estimates, setEstimates] = useState<Record<string, Estimate>>({});
  const facts = JSON.stringify(
    items
      .filter((i) => !i.result && !i.info.error)
      .map((i) => [i.id, { ...i.info, clipStart: parseTime(i.clip?.from ?? ""), clipEnd: parseTime(i.clip?.to ?? "") }]),
  );
  useEffect(() => {
    let stale = false;
    const timer = setTimeout(async () => {
      const pairs: [string, object][] = JSON.parse(facts);
      if (!pairs.length) return setEstimates({});
      const found = await invoke<(Estimate | null)[]>("estimate_sizes", { files: pairs.map((p) => p[1]), options }).catch(() => null);
      if (stale || !found) return;
      setEstimates(Object.fromEntries(pairs.flatMap(([id], n) => (found[n] ? [[id, found[n]]] : []))));
    }, 200);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  }, [facts, options]);
  const validTarget = options.mode !== "target" || options.targetMb > 0;

  return (
    <div className="flex h-full flex-col">
      <header className="flex h-12 shrink-0 items-center gap-2 border-b border-line bg-card px-3">
        <h1 className="group mr-2 flex items-center gap-2 font-display text-lg font-bold tracking-tight">
          <Scissors size={18} weight="bold" className="transition-transform duration-300 group-hover:-rotate-45" />
          ByteTrim
        </h1>
        <nav className="mr-auto flex items-center rounded-full border border-line p-0.5" aria-label="Mode">
          {([["trim", "Trim", Scissors], ["convert", "Convert", ArrowsLeftRight]] as const).map(([id, label, Icon]) => (
            <button
              key={id}
              className={`flex h-6 items-center gap-1 rounded-full px-2.5 font-semibold transition-colors ${tab === id ? "bg-ink text-canvas" : "text-muted hover:text-ink"}`}
              aria-pressed={tab === id}
              onClick={() => setTab(id)}
            >
              <Icon size={13} weight={tab === id ? "bold" : "regular"} /> {label}
            </button>
          ))}
        </nav>
        {share && (
          <button className="flex h-7 animate-pop items-center gap-1.5 rounded-full border border-ink px-2.5 font-semibold" onClick={() => setShareOpen(true)}>
            <ShareNetwork size={14} weight="bold" /> Sharing
          </button>
        )}
        <div className="flex items-center rounded-full border border-line">
          <button
            className="flex h-7 max-w-64 items-center gap-1.5 px-2.5"
            title={options.outputDir ?? "Trimmed files are saved next to the originals"}
            onClick={pickOutput}
          >
            <FolderSimple size={14} />
            <span className="truncate">{options.outputDir?.split(/[\\/]/).filter(Boolean).pop() ?? "Same folder"}</span>
          </button>
          {options.outputDir && (
            <button className="icon-btn size-6" aria-label="Reset output folder" onClick={() => patch({ outputDir: null })}>
              <X size={12} />
            </button>
          )}
        </div>
        <button className="flex h-7 items-center gap-1.5 rounded-full border border-line px-2.5" onClick={() => setSettings(true)}>
          <span
            className={`size-2 rounded-full ${status?.found ? "bg-ink" : "border border-ink"}`}
            aria-hidden
          />
          {status === null ? "FFmpeg…" : status.found ? "FFmpeg ready" : "FFmpeg missing"}
        </button>
        <button className="icon-btn" aria-label="Recent results" title="Recent results" onClick={() => setRecent(true)}>
          <ClockCounterClockwise size={16} />
        </button>
        <button className="icon-btn" aria-label="Settings and right-click menu" title="Settings" onClick={() => setSettings(true)}>
          <GearSix size={16} />
        </button>
        <button className="icon-btn" aria-label="How it works" title="How it works" onClick={() => setSeenTutorial(false)}>
          <Question size={16} />
        </button>
        <button
          className="icon-btn"
          aria-label="Toggle theme"
          title="Toggle theme"
          onClick={() => setTheme(theme === "dark" ? "light" : "dark")}
        >
          <span key={theme} className="flex animate-pop">
            {theme === "dark" ? <Sun size={16} /> : <Moon size={16} />}
          </span>
        </button>
      </header>

      {(tool || toolError) && (
        <div className="relative flex h-9 shrink-0 items-center gap-2 border-b border-line bg-card px-3">
          {toolError ? (
            <>
              <span className="truncate" title={toolError}>{toolError}</span>
              <button className="btn ml-auto h-6" onClick={installTools}>Retry</button>
            </>
          ) : (
            tool && (
              <>
                <span>{`Downloading ${tool.name} (one time only)`}</span>
                <span className="ml-auto font-mono tabular-nums">{tool.percent}%</span>
                <div className="sheen absolute bottom-0 left-0 h-0.5 overflow-hidden bg-accent transition-[width]" style={{ width: `${tool.percent}%` }} />
              </>
            )
          )}
        </div>
      )}

      {updating && !updating.hidden && !(updating.phase === "ready" && running) && (
        <UpdateDialog
          update={updating}
          onClose={() => setUpdate((u) => (u?.phase === "failed" ? null : u && { ...u, hidden: true }))}
        />
      )}

      {timeline && (
        <Timeline
          item={timeline}
          customPath={ffmpegPath}
          options={options}
          onApply={(clip) => update(timeline.id, { clip, status: "ready", result: undefined, error: undefined })}
          onClose={() => setTimeline(null)}
        />
      )}

      {tools?.info.kind === "video" && <VideoTools item={tools} options={options} customPath={ffmpegPath} onClose={() => setTools(null)} />}
      {tools?.info.kind === "pdf" && (
        <PdfTools item={tools} others={items.filter((i) => i.info.kind === "pdf" && !i.info.error)} options={options} onClose={() => setTools(null)} />
      )}
      {hidden && <HiddenDialog item={hidden} customPath={ffmpegPath} onClose={() => setHidden(null)} />}

      {previewing?.item.info.kind === "image" && (
        <ImagePreviewDialog item={previewing.item} options={previewing.options} onClose={() => setPreviewing(null)} />
      )}

      {previewing?.item.info.kind === "video" && (
        <PreviewDialog
          item={previewing.item}
          options={previewing.options}
          customPath={ffmpegPath}
          onClose={() => setPreviewing(null)}
        />
      )}

      {closing && (
        <CloseDialog
          sharing={share !== null}
          running={running}
          onTray={closeToTray}
          onExit={() => invoke("exit_app")}
          onCancel={() => setClosing(false)}
        />
      )}

      <Presence show={updating?.phase === "ready" && (updating.hidden || running)}>
        <div className="flex h-10 shrink-0 animate-rise items-center gap-2 border-b border-line bg-card px-3">
          <span>ByteTrim {updating?.version} is installed.</span>
          <button className="btn ml-auto h-7" disabled={running} onClick={() => invoke("restart_app")}>
            Restart now
          </button>
          <button className="btn h-7" onClick={() => setUpdate(null)}>
            Later
          </button>
        </div>
      </Presence>

      {/* Stays mounted so a running conversion survives a look at the other tab. */}
      <div className={tab === "convert" ? "contents" : "hidden"}>
        <Convert items={converting} setItems={setConverting} customPath={ffmpegPath} outputDir={options.outputDir} onFiles={addConversions} />
      </div>
      <div className={tab === "trim" ? "contents" : "hidden"}>
      <main className="flex min-h-0 flex-1 flex-col p-3">
        {items.length === 0 ? (
          <Dropzone dragging={dragging} notice={notice} onFiles={pickFiles} onFolder={pickFolder} />
        ) : (
          <div
            className={`flex min-h-0 flex-1 animate-fade flex-col overflow-hidden rounded-xl border bg-card shadow-sm transition-colors ${
              dragging ? "border-dashed border-ink" : "border-line"
            }`}
          >
            <div className="flex h-9 shrink-0 items-center gap-1 border-b border-line pr-2 pl-3">
              <span className="mr-auto text-[11px] font-semibold text-muted">
                {items.length} {items.length === 1 ? "file" : "files"}
                {notice && ` · ${notice}`}
                {saved > 0 && (
                  <span key={saved} className="ml-1 inline-block animate-rise font-mono text-ink">
                    · {formatSize(saved)} saved
                  </span>
                )}
              </span>
              {items.some((i) => i.result) && !running && (
                <button
                  className="btn h-7 animate-pop"
                  title={`One link to all ${finished} finished ${finished === 1 ? "file" : "files"}. Each downloads separately.`}
                  onClick={startShare}
                >
                  <ShareNetwork size={14} /> Share all
                  <span className="rounded-full bg-line px-1.5 font-mono text-[11px] tabular-nums">{finished}</span>
                </button>
              )}
              {finished > 0 && !running && (
                <button
                  className="icon-btn"
                  title="Copy all results"
                  aria-label="Copy all results"
                  onClick={() => invoke("copy_files", { paths: items.flatMap((i) => (i.result ? [i.result.outputPath] : [])) }).catch((e) => setNotice(String(e)))}
                >
                  <Copy size={15} />
                </button>
              )}
              <button className="icon-btn" title="Add files (Ctrl+O)" aria-label="Add files" onClick={pickFiles}>
                <FilePlus size={15} />
              </button>
              <button className="icon-btn" title="Add folder" aria-label="Add folder" onClick={pickFolder}>
                <FolderPlus size={15} />
              </button>
              {!running && (
                <button className="icon-btn" title="Clear list" aria-label="Clear list" onClick={() => setItems([])}>
                  <Trash size={15} />
                </button>
              )}
            </div>
            <Queue
              items={items}
              estimates={estimates}
              locked={running}
              // Strip only never re-encodes, so there is nothing to compare.
              onPreview={
                options.mode === "strip"
                  ? undefined
                  : (id) => {
                      const item = items.find((i) => i.id === id);
                      if (item) setPreviewing({ item, options });
                    }
              }
              onTimeline={(id) => setTimeline(items.find((i) => i.id === id) ?? null)}
              onTools={(id) => setTools(items.find((i) => i.id === id) ?? null)}
              onHidden={(id) => setHidden(items.find((i) => i.id === id) ?? null)}
              onRemove={(id) => setItems((l) => l.filter((i) => i.id !== id))}
              // A new cut makes the previous result stale.
              onClip={(id, clip) => update(id, { clip, status: "ready", result: undefined, error: undefined })}
            />
          </div>
        )}
      </main>

      <Presence show={items.some((i) => i.info.kind === "pdf")}>
        <PdfBar options={options} onChange={patch} />
      </Presence>

      <div
        className={`grid shrink-0 transition-[grid-template-rows,opacity] duration-300 ${advanced ? "grid-rows-[1fr] opacity-100" : "grid-rows-[0fr] opacity-0"}`}
        inert={!advanced}
      >
        <div className="min-h-0 overflow-hidden">
          <Presets
            presets={presets}
            options={options}
            onChange={setPresets}
            onApply={(p) => {
              setCustomMb(PRESETS.some((x) => x.mb === p.settings.targetMb) ? "" : String(p.settings.targetMb));
              patch({ ...p.settings, custom: true });
            }}
          />
          <Advanced options={options} kinds={new Set(items.map((i) => i.info.kind))} onChange={customise} />
        </div>
      </div>

      <footer className="flex h-14 shrink-0 items-center gap-2 border-t border-line bg-card px-3">
        {PRESETS.map((p) => {
          const on = !options.custom && options.mode === "target" && !customMb && options.targetMb === p.mb;
          return (
            <button
              key={p.name}
              className={`btn h-10 flex-col gap-0 ${on ? "btn-preset" : ""}`}
              title={`Keep each file under ${p.mb} MB`}
              aria-pressed={on}
              onClick={() => {
                setCustomMb("");
                // A preset means the standard settings at that size.
                patch({ ...tuning(DEFAULT_OPTIONS), targetMb: p.mb, custom: false });
              }}
            >
              <span className="text-[11px] leading-4">{p.name}</span>
              <span className="font-mono text-[11px] leading-4 tabular-nums">{p.mb} MB</span>
            </button>
          );
        })}
        <button
          className={`btn h-10 flex-col gap-0 ${stripping ? "btn-on" : ""}`}
          aria-pressed={stripping}
          title="Remove metadata without recompressing"
          onClick={() => patch({ mode: stripping ? "target" : "strip" })}
        >
          <span className="text-[11px] leading-4">Strip</span>
          <span className="text-[11px] leading-4">only</span>
        </button>
        <button
          className={`btn h-10 flex-col gap-0 ${options.custom && !stripping ? "btn-on" : ""}`}
          aria-pressed={options.custom && !stripping}
          title="Your own settings from Advanced"
          onClick={chooseCustom}
        >
          <PencilSimple size={14} weight={options.custom ? "bold" : "regular"} />
          <span className="text-[11px] leading-4">Custom</span>
        </button>
        <label className="flex items-center gap-1">
          <input
            className="field h-10 w-[76px] font-mono tabular-nums"
            inputMode="decimal"
            placeholder="Size"
            aria-label="Custom target size in MB"
            value={customMb}
            onChange={(e) => {
              const text = e.target.value.replace(",", ".");
              if (!/^\d*\.?\d*$/.test(text)) return;
              setCustomMb(text);
              patch({ mode: "target", targetMb: Number(text) || (text ? 0 : PRESETS[0].mb) });
            }}
          />
          <span className="text-muted">MB</span>
        </label>
        <button
          className={`btn w-8 px-0 ${advanced ? "btn-on" : ""}`}
          aria-label="Settings"
          title={advanced ? "Hide settings" : "Show settings"}
          aria-expanded={advanced}
          onClick={() => setAdvanced(!advanced)}
        >
          <SlidersHorizontal size={15} />
        </button>
        <div className="mx-auto">
          <Switch label="Strip EXIF / GPS" checked={stripping || options.stripMetadata} disabled={stripping} onChange={(stripMetadata) => patch({ stripMetadata })} />
        </div>
        {running ? (
          <button className="btn btn-primary w-24" onClick={cancel}>
            Cancel
          </button>
        ) : (
          <button className="btn btn-primary w-24" title="Ctrl+Enter" disabled={!items.length || !validTarget} onClick={trim}>
            {stripping ? "Strip Files" : "Trim Files"}
          </button>
        )}
      </footer>

      </div>

      <Presence show={share !== null && shareOpen}>
        <ShareDialog links={share?.links ?? null} status={shareStatus} minutes={shareMinutes} onMinutes={changeShareMinutes} onStop={stopShare} onClose={() => setShareOpen(false)} />
      </Presence>
      <Presence show={!seenTutorial}>
        <Tutorial onClose={() => setSeenTutorial(true)} />
      </Presence>

      <Presence show={recent}>
        <RecentDialog onClose={() => setRecent(false)} />
      </Presence>
      <Presence show={settings}>
        <Settings
          status={status}
          customPath={ffmpegPath}
          onPath={setFfmpegPath}
          onClose={() => setSettings(false)}
          contextMenu={contextMenu}
          onContextMenu={setContextMenu}
          silent={silent}
          onSilent={setSilent}
        />
      </Presence>
    </div>
  );
}
