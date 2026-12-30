import { Copy, File, FolderOpen, X } from "@phosphor-icons/react";
import { invoke } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useEffect, useState } from "react";
import { draggableFile } from "../drag";
import { forgetAll, useRecent } from "../recent";

export function RecentDialog(props: { onClose: () => void }) {
  const list = useRecent();
  const [here, setHere] = useState<Record<string, boolean>>({});
  const [error, setError] = useState<string | null>(null);
  const paths = JSON.stringify(list.map((r) => r.path));
  // Files may have been moved or deleted since.
  useEffect(() => {
    const asked: string[] = JSON.parse(paths);
    invoke<boolean[]>("existing", { paths: asked })
      .then((found) => setHere(Object.fromEntries(asked.map((p, i) => [p, found[i]]))))
      .catch(console.warn);
  }, [paths]);

  return (
    <div className="fixed inset-0 z-10 flex animate-fade items-center justify-center bg-black/40" onClick={props.onClose}>
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Recent results"
        className="flex max-h-[80%] w-[520px] animate-pop flex-col rounded-xl border border-line bg-card p-4 shadow-lg"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="mb-2 flex items-center justify-between">
          <h2 className="font-display font-semibold">Recent results</h2>
          <button className="icon-btn" aria-label="Close" onClick={props.onClose}>
            <X size={14} />
          </button>
        </div>
        {error && <p className="mb-2 rounded-md border border-line bg-canvas p-2">{error}</p>}
        {list.length === 0 ? (
          <p className="py-6 text-center text-muted">Nothing yet. Files you make show up here.</p>
        ) : (
          <ul className="min-h-0 overflow-y-auto">
            {list.map((r) => {
              const gone = here[r.path] === false;
              const name = r.path.split(/[\\/]/).pop();
              return (
                <li key={r.path} className="flex items-center gap-2 border-t border-line py-1.5">
                  <div className={`flex min-w-0 flex-1 items-center gap-2 ${gone ? "opacity-50" : "cursor-grab"}`} {...draggableFile(gone ? undefined : r.path)}>
                    <File size={16} className="shrink-0 text-muted" />
                    <div className="min-w-0">
                      <div className="truncate font-medium">{name}</div>
                      <div className="truncate text-[11px] text-muted" title={r.path}>
                        {gone ? "Moved or deleted" : [r.size, new Date(r.at).toLocaleDateString(undefined, { day: "numeric", month: "short" })].filter(Boolean).join(" · ")}
                      </div>
                    </div>
                  </div>
                  <button className="icon-btn" aria-label={`Copy ${name}`} title="Copy" disabled={gone} onClick={() => invoke("copy_files", { paths: [r.path] }).catch((e) => setError(String(e)))}>
                    <Copy size={15} />
                  </button>
                  <button className="icon-btn" aria-label={`Show ${name} in folder`} title="Reveal in Folder" disabled={gone} onClick={() => revealItemInDir(r.path).catch((e) => setError(String(e)))}>
                    <FolderOpen size={15} />
                  </button>
                </li>
              );
            })}
          </ul>
        )}
        {list.length > 0 && (
          <div className="mt-3 flex items-center justify-between gap-2">
            <span className="text-[11px] text-muted">Clearing this list keeps the files.</span>
            <button className="btn" onClick={forgetAll}>
              Clear list
            </button>
          </div>
        )}
      </div>
    </div>
  );
}
