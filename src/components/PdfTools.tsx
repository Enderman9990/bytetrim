import { ArrowDown, ArrowUp, FilePdf, FolderOpen, X } from "@phosphor-icons/react";
import { invoke } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useState } from "react";
import { draggableFile } from "../drag";
import { remember } from "../recent";
import type { Item, Options } from "../types";

interface Made {
  files: { outputPath: string; sizeLabel: string }[];
  note: string | null;
}

const TABS = [
  ["pages", "Pages"],
  ["split", "Split"],
  ["merge", "Join"],
] as const;

export function PdfTools(props: { item: Item; others: Item[]; options: Options; onClose: () => void }) {
  const { item, options } = props;
  const count = item.info.pages ?? 0;
  const [tab, setTab] = useState<(typeof TABS)[number][0]>("pages");
  const [pages, setPages] = useState(count > 1 ? `1-${count}` : "1");
  const [every, setEvery] = useState("1");
  // The chosen file first; the order here is the order of the joined file.
  const [order, setOrder] = useState(() => [item, ...props.others.filter((i) => i.id !== item.id)]);
  const [busy, setBusy] = useState(false);
  const [made, setMade] = useState<Made | null>(null);
  const [error, setError] = useState<string | null>(null);

  const move = (from: number, to: number) =>
    setOrder((list) => {
      const next = [...list];
      next.splice(to, 0, ...next.splice(from, 1));
      return next;
    });

  const run = async () => {
    setBusy(true);
    setError(null);
    setMade(null);
    const job =
      tab === "pages"
        ? { kind: tab, path: item.info.path, pages }
        : tab === "split"
          ? { kind: tab, path: item.info.path, every: Number(every) || 0 }
          : { kind: tab, paths: order.map((i) => i.info.path) };
    try {
      const result = await invoke<Made>("pdf_tool", { job, outputDir: options.outputDir, strip: options.stripMetadata });
      setMade(result);
      result.files.forEach((f) => remember(f.outputPath, f.sizeLabel));
    } catch (e) {
      setError(String(e));
    }
    setBusy(false);
  };
  const change = (next: typeof tab) => {
    setTab(next);
    setMade(null);
    setError(null);
  };

  return (
    <div className="fixed inset-0 z-20 flex animate-fade items-center justify-center bg-black/50" onKeyDown={(e) => e.key === "Escape" && !busy && props.onClose()}>
      <div role="dialog" aria-modal="true" aria-label="PDF tools" className="flex max-h-[92%] w-[520px] max-w-[94%] animate-pop flex-col gap-3 rounded-xl border border-line bg-card p-4 shadow-lg">
        <div className="flex items-center gap-2">
          <FilePdf size={16} weight="bold" />
          <h2 className="min-w-0 flex-1 truncate font-display font-semibold">PDF tools · {item.info.name}</h2>
          <button className="icon-btn" aria-label="Close PDF tools" autoFocus disabled={busy} onClick={props.onClose}>
            <X size={14} />
          </button>
        </div>
        <div className="flex self-start rounded-full border border-line p-0.5">
          {TABS.map(([id, label]) => (
            <button key={id} className={`h-6 rounded-full px-3 font-semibold ${tab === id ? "bg-ink text-canvas" : "text-muted hover:text-ink"}`} aria-pressed={tab === id} disabled={busy} onClick={() => change(id)}>
              {label}
            </button>
          ))}
        </div>

        {tab === "pages" && (
          <label className="flex flex-col gap-1">
            <span className="text-[11px] font-semibold text-muted">
              Pages to keep, in the order you want ({count} {count === 1 ? "page" : "pages"} now)
            </span>
            <input className="field font-mono select-text" value={pages} onChange={(e) => setPages(e.target.value)} />
            <span className="text-[11px] text-muted">3, 1-2 puts page 3 first. Leave a page out to delete it.</span>
          </label>
        )}
        {tab === "split" && (
          <label className="flex items-center gap-2">
            <span>One new file every</span>
            <input className="field w-16 font-mono" inputMode="numeric" aria-label="Pages in each file" value={every} onChange={(e) => /^\d*$/.test(e.target.value) && setEvery(e.target.value)} />
            <span>
              {every === "1" ? "page" : "pages"}
              {Number(every) > 0 && Number(every) < count && <span className="text-muted"> · {Math.ceil(count / Number(every))} files</span>}
            </span>
          </label>
        )}
        {tab === "merge" &&
          (order.length < 2 ? (
            <p className="text-muted">Add another PDF to the list to join them.</p>
          ) : (
            <ul className="min-h-0 overflow-y-auto">
              {order.map((other, n) => (
                <li key={other.id} className="flex items-center gap-2 border-t border-line py-1">
                  <span className="w-5 font-mono text-[11px] text-muted">{n + 1}</span>
                  <span className="min-w-0 flex-1 truncate" title={other.info.path}>{other.info.name}</span>
                  <button className="icon-btn" aria-label={`Move ${other.info.name} up`} disabled={busy || n === 0} onClick={() => move(n, n - 1)}>
                    <ArrowUp size={14} />
                  </button>
                  <button className="icon-btn" aria-label={`Move ${other.info.name} down`} disabled={busy || n === order.length - 1} onClick={() => move(n, n + 1)}>
                    <ArrowDown size={14} />
                  </button>
                  <button className="icon-btn" aria-label={`Leave out ${other.info.name}`} disabled={busy} onClick={() => setOrder((l) => l.filter((i) => i.id !== other.id))}>
                    <X size={12} />
                  </button>
                </li>
              ))}
            </ul>
          ))}

        {error && <p className="rounded-md border border-line bg-canvas p-2 select-text">{error}</p>}
        {made && (
          <div className="flex min-h-0 flex-col gap-1">
            {made.note && <p className="text-muted">{made.note}</p>}
            <ul className="max-h-40 min-h-0 overflow-y-auto">
              {made.files.map((f) => (
                <li key={f.outputPath} className="flex items-center gap-2 border-t border-line py-1">
                  <span className="min-w-0 flex-1 cursor-grab truncate" title={f.outputPath} {...draggableFile(f.outputPath)}>
                    {f.outputPath.split(/[\\/]/).pop()}
                  </span>
                  <span className="font-mono text-xs tabular-nums">{f.sizeLabel}</span>
                  <button className="icon-btn" aria-label="Reveal in Folder" title="Reveal in Folder" onClick={() => revealItemInDir(f.outputPath).catch((e) => setError(String(e)))}>
                    <FolderOpen size={15} />
                  </button>
                </li>
              ))}
            </ul>
          </div>
        )}
        <div className="flex items-center justify-between gap-2">
          <span className="text-[11px] text-muted">Your original stays as it is.</span>
          <button className="btn btn-primary w-24" disabled={busy || (tab === "merge" && order.length < 2)} onClick={run}>
            {busy ? "Working…" : tab === "pages" ? "Save" : tab === "split" ? "Split" : "Join"}
          </button>
        </div>
      </div>
    </div>
  );
}
