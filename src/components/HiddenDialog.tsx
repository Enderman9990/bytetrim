import { CheckCircle, Detective, X } from "@phosphor-icons/react";
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import type { Item } from "../types";

interface Detail {
  label: string;
  value: string;
}

function List({ title, path, customPath }: { title: string; path: string; customPath: string | null }) {
  const [found, setFound] = useState<Detail[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let stale = false;
    invoke<Detail[]>("hidden_data", { path, customPath })
      .then((d) => !stale && setFound(d))
      .catch((e) => !stale && setError(String(e)));
    return () => {
      stale = true;
    };
  }, [path, customPath]);

  return (
    <section>
      <h3 className="mb-1 text-[11px] font-semibold text-muted">{title}</h3>
      {error ? (
        <p className="rounded-md border border-line bg-canvas p-2 select-text">{error}</p>
      ) : !found ? (
        <p className="text-muted" role="status">Reading…</p>
      ) : found.length === 0 ? (
        <p className="flex items-center gap-1.5">
          <CheckCircle size={16} weight="bold" /> Nothing hidden found
        </p>
      ) : (
        <dl className="select-text">
          {found.map((d, n) => (
            <div key={n} className="flex gap-3 border-t border-line py-1">
              <dt className="w-36 shrink-0 text-muted">{d.label}</dt>
              <dd className="min-w-0 flex-1 break-words">{d.value}</dd>
            </div>
          ))}
        </dl>
      )}
    </section>
  );
}

export function HiddenDialog(props: { item: Item; customPath: string | null; onClose: () => void }) {
  const { item, customPath } = props;
  return (
    <div className="fixed inset-0 z-20 flex animate-fade items-center justify-center bg-black/50" onClick={props.onClose} onKeyDown={(e) => e.key === "Escape" && props.onClose()}>
      <div role="dialog" aria-modal="true" aria-label="What's hidden in this file" className="flex max-h-[90%] w-[520px] max-w-[94%] animate-pop flex-col gap-3 rounded-xl border border-line bg-card p-4 shadow-lg" onClick={(e) => e.stopPropagation()}>
        <div className="flex items-center gap-2">
          <Detective size={16} weight="bold" />
          <h2 className="min-w-0 flex-1 truncate font-display font-semibold">What's hidden · {item.info.name}</h2>
          <button className="icon-btn" aria-label="Close" autoFocus onClick={props.onClose}>
            <X size={14} />
          </button>
        </div>
        <div className="flex min-h-0 flex-col gap-4 overflow-y-auto">
          {item.result && <List title="In the cleaned copy" path={item.result.outputPath} customPath={customPath} />}
          <List title="In your original" path={item.info.path} customPath={customPath} />
        </div>
      </div>
    </div>
  );
}
