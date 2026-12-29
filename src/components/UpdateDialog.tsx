import { ArrowsClockwise } from "@phosphor-icons/react";

export type Update = {
  version: string;
  percent: number;
  phase: "downloading" | "ready" | "failed";
  hidden: boolean;
  error?: string;
};

export function UpdateDialog({ update, onClose }: { update: Update; onClose: () => void }) {
  const { version, percent, phase, error } = update;
  const status =
    phase === "failed"
      ? error
      : phase === "ready"
        ? "Restarting ByteTrim…"
        : percent >= 100
          ? "Installing… enter your password if your system asks."
          : "Downloading the update…";
  const shown = phase === "ready" ? 100 : percent;

  return (
    <div className="fixed inset-0 z-25 flex animate-fade items-center justify-center bg-black/40">
      <div role="dialog" aria-modal="true" aria-label="Updating ByteTrim" className="w-[420px] animate-pop rounded-xl border border-line bg-card p-4 shadow-lg">
        <h2 className="mb-1 flex items-center gap-2 font-display font-semibold">
          <ArrowsClockwise size={16} weight="bold" />
          {phase === "failed" ? "Update failed" : `Updating to ByteTrim ${version}`}
        </h2>
        <p className="mb-3 text-muted" role="status">{status}</p>
        {phase !== "failed" && (
          <div className="mb-3 flex items-center gap-3">
            <div role="progressbar" aria-valuenow={shown} aria-valuemin={0} aria-valuemax={100} className="h-1.5 flex-1 overflow-hidden rounded-full bg-line">
              <div className="sheen relative h-full overflow-hidden rounded-full bg-accent transition-[width]" style={{ width: `${shown}%` }} />
            </div>
            <span className="w-9 text-right font-mono text-xs tabular-nums">{shown}%</span>
          </div>
        )}
        {phase !== "ready" && (
          <div className="flex justify-end">
            <button className="btn" onClick={onClose}>
              {phase === "failed" ? "Close" : "Continue in background"}
            </button>
          </div>
        )}
      </div>
    </div>
  );
}
