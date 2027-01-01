import { Detective, DownloadSimple, FilePdf, Image as Picture, Plus, X } from "@phosphor-icons/react";
import { invoke } from "@tauri-apps/api/core";
import { save } from "@tauri-apps/plugin-dialog";
import { useRef, useState } from "react";
import { HiddenDialog } from "./components/HiddenDialog";
import { useStored } from "./storage";
import { DEFAULT_OPTIONS, type FileInfo, type Item, type TrimResult } from "./types";

const SIZES = [9.5, 24, 48];
/** Bigger than any photo or scan; the file crosses into Rust in one piece. */
const LIMIT = 60 * 1024 * 1024;

const base64 = (file: File) =>
  new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(",", 2)[1] ?? "");
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(file);
  });

const baseName = (path: string) => path.split("/").pop() ?? path;

export default function Mobile() {
  const [items, setItems] = useState<Item[]>([]);
  const [targetMb, setTargetMb] = useStored("mobileTargetMb", 9.5);
  const [onlyStrip, setOnlyStrip] = useStored("mobileStripOnly", false);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [shown, setShown] = useState<Item | null>(null);
  const picker = useRef<HTMLInputElement>(null);

  const patch = (id: string, change: Partial<Item>) =>
    setItems((list) => list.map((i) => (i.id === id ? { ...i, ...change } : i)));

  const add = async (files: File[]) => {
    setBusy(true);
    setMessage(null);
    for (const file of files) {
      try {
        if (file.size > LIMIT) throw `${file.name} is larger than 60 MB`;
        const info = await invoke<FileInfo>("import_file", { name: file.name, data: await base64(file) });
        setItems((list) => [...list, { id: info.path, info, status: info.error ? "failed" : "ready", percent: 0, stage: "", error: info.error ?? undefined }]);
      } catch (e) {
        setMessage(String(e));
      }
    }
    setBusy(false);
  };

  const run = async () => {
    setBusy(true);
    setMessage(null);
    const options = { ...DEFAULT_OPTIONS, mode: onlyStrip ? "strip" : "target", targetMb, stripMetadata: true };
    for (const item of items.filter((i) => !i.info.error)) {
      patch(item.id, { status: "working", result: undefined, error: undefined });
      try {
        const result = await invoke<TrimResult>("shrink", { path: item.info.path, options });
        patch(item.id, { status: "done", result });
      } catch (e) {
        patch(item.id, { status: "failed", error: String(e) });
      }
    }
    setBusy(false);
  };

  const keep = async (result: TrimResult) => {
    setMessage(null);
    try {
      const destination = await save({ defaultPath: baseName(result.outputPath) });
      if (!destination) return;
      await invoke("save_file", { path: result.outputPath, destination });
      setMessage("Saved");
    } catch (e) {
      setMessage(String(e));
    }
  };

  const choice = (label: string, on: boolean, pick: () => void) => (
    <button key={label} className={`h-11 flex-1 rounded-lg border font-semibold ${on ? "border-ink bg-ink text-canvas" : "border-line bg-card"}`} aria-pressed={on} disabled={busy} onClick={pick}>
      {label}
    </button>
  );
  const ready = items.some((i) => !i.info.error);

  return (
    <div className="flex h-full flex-col text-[15px]" style={{ paddingTop: "max(env(safe-area-inset-top), 36px)", paddingBottom: "max(env(safe-area-inset-bottom), 16px)" }}>
      <header className="flex items-center justify-between px-4 py-2">
        <h1 className="font-display text-xl font-bold">ByteTrim</h1>
        <button className="btn h-11" disabled={busy} onClick={() => picker.current?.click()}>
          <Plus size={18} weight="bold" /> Add files
        </button>
        <input
          ref={picker}
          className="hidden"
          type="file"
          multiple
          accept="image/*,application/pdf"
          onChange={(e) => {
            const files = Array.from(e.target.files ?? []);
            e.target.value = "";
            add(files);
          }}
        />
      </header>

      <main className="min-h-0 flex-1 overflow-y-auto px-4">
        {items.length === 0 ? (
          <p className="mt-16 text-center text-muted">Add pictures or PDFs to shrink them and remove the details hidden inside.</p>
        ) : (
          <ul className="flex flex-col gap-2 py-2">
            {items.map((item) => (
              <li key={item.id} className="rounded-xl border border-line bg-card p-3">
                <div className="flex items-center gap-2">
                  {item.info.kind === "pdf" ? <FilePdf size={20} /> : <Picture size={20} />}
                  <span className="min-w-0 flex-1 truncate font-medium">{item.info.name}</span>
                  <button className="icon-btn" aria-label={`Remove ${item.info.name}`} disabled={busy} onClick={() => setItems((l) => l.filter((i) => i.id !== item.id))}>
                    <X size={16} />
                  </button>
                </div>
                <p className="mt-1 font-mono text-xs text-muted">
                  {item.info.sizeLabel}
                  {item.result && ` → ${item.result.outputSizeLabel}`}
                  {item.status === "working" && " · Working…"}
                </p>
                {item.result?.note && <p className="mt-1 text-xs text-muted">{item.result.note}</p>}
                {item.error && <p className="mt-1 text-xs select-text">{item.error}</p>}
                {!item.info.error && (
                  <div className="mt-2 flex gap-2">
                    <button className="btn h-11 flex-1" onClick={() => setShown(item)}>
                      <Detective size={18} /> What's hidden
                    </button>
                    {item.result && (
                      <button className="btn btn-primary h-11 flex-1" onClick={() => keep(item.result!)}>
                        <DownloadSimple size={18} weight="bold" /> Save
                      </button>
                    )}
                  </div>
                )}
              </li>
            ))}
          </ul>
        )}
      </main>

      <footer className="flex flex-col gap-2 border-t border-line px-4 pt-3">
        {message && <p role="status" className="text-center select-text">{message}</p>}
        <div className="flex gap-2">
          {SIZES.map((mb) => choice(`${mb} MB`, !onlyStrip && targetMb === mb, () => (setOnlyStrip(false), setTargetMb(mb))))}
        </div>
        <div className="flex gap-2">{choice("Only remove hidden details", onlyStrip, () => setOnlyStrip(!onlyStrip))}</div>
        <button className="btn btn-primary h-12" disabled={busy || !ready} onClick={run}>
          {busy ? "Working…" : onlyStrip ? "Clean" : "Shrink"}
        </button>
      </footer>

      {shown && <HiddenDialog item={items.find((i) => i.id === shown.id) ?? shown} customPath={null} onClose={() => setShown(null)} />}
    </div>
  );
}
