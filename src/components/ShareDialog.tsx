import { Copy, Check, X } from "@phosphor-icons/react";
import { useState } from "react";
import type { ShareLinks, ShareStatus } from "../types";

function Link({ label, url }: { label: string; url: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="mb-3">
      <div className="mb-1 text-[11px] font-semibold text-muted">{label}</div>
      <div className="flex gap-2">
        <input className="field font-mono text-xs select-text" readOnly value={url} onFocus={(e) => e.target.select()} />
        <button
          className="btn w-20"
          onClick={() => navigator.clipboard.writeText(url).then(() => setCopied(true))}
        >
          {copied ? <Check size={14} weight="bold" /> : <Copy size={14} />}
          {copied ? "Copied" : "Copy"}
        </button>
      </div>
    </div>
  );
}

export function ShareDialog(props: {
  links: ShareLinks | null;
  status: ShareStatus | null;
  minutes: number;
  onMinutes: (minutes: number) => void;
  onStop: () => void;
  onClose: () => void;
}) {
  const { links, status } = props;
  const until =
    status?.expiresAt &&
    new Date(status.expiresAt).toLocaleString(undefined, { day: "numeric", month: "short", hour: "numeric", minute: "2-digit" });
  return (
    <div className="fixed inset-0 z-10 flex animate-fade items-center justify-center bg-black/40">
      <div role="dialog" aria-modal="true" aria-label="Share files" className="w-[480px] animate-pop rounded-xl border border-line bg-card p-4 shadow-lg">
        <div className="mb-3 flex items-center justify-between">
          <h2 className="font-display font-semibold">Share trimmed files</h2>
          <button className="icon-btn" aria-label="Close" onClick={props.onClose}>
            <X size={14} />
          </button>
        </div>
        {links === null ? (
          <p className="relative mb-3 overflow-hidden rounded-md border border-line p-3">Creating your link…</p>
        ) : (
          <>
            {links.publicUrl && <Link label="Send this to anyone" url={links.publicUrl} />}
            {links.error && <p className="mb-3 rounded-md border border-line bg-canvas p-2">{links.error}</p>}
            <Link label="This computer only" url={links.localUrl} />
            <div className="mb-3 flex items-center gap-2">
              <label className="flex items-center gap-2 text-[11px] font-semibold text-muted">
                Link lasts
                <select className="field w-44 text-xs text-ink" value={props.minutes} onChange={(e) => props.onMinutes(Number(e.target.value))}>
                  <option value={60}>1 hour</option>
                  <option value={1440}>1 day</option>
                  <option value={0}>Until ByteTrim closes</option>
                </select>
              </label>
              <span className="ml-auto font-mono text-[11px] tabular-nums" role="status">
                {status?.downloads ?? 0} {status?.downloads === 1 ? "download" : "downloads"}
              </span>
            </div>
            <p className="mb-3 text-muted">
              {status?.expired ? (
                <>
                  <strong className="text-accent">This link has expired.</strong> Pick a time above to turn it back on.
                </>
              ) : (
                <>
                  {until ? `Expires ${until}. ` : ""}Anyone with the link can download these files while ByteTrim is open and
                  sharing. Speed depends on your upload connection.
                </>
              )}
            </p>
          </>
        )}
        <div className="flex justify-end gap-2">
          <button className="btn" onClick={props.onStop}>
            Stop sharing
          </button>
          <button className="btn btn-primary" onClick={props.onClose}>
            Keep sharing
          </button>
        </div>
      </div>
    </div>
  );
}
