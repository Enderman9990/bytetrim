import { Copy, Check, X } from "@phosphor-icons/react";
import { useState } from "react";
import type { ShareLinks } from "../types";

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
  onStop: () => void;
  onClose: () => void;
}) {
  const { links } = props;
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
            <p className="mb-3 text-muted">
              Anyone with the link can download these files while ByteTrim is open and sharing. Speed depends on your
              upload connection.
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
