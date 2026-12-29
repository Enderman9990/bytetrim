import { SignOut, TrayArrowDown, X } from "@phosphor-icons/react";

export function CloseDialog(props: {
  sharing: boolean;
  running: boolean;
  onTray: () => void;
  onExit: () => void;
  onCancel: () => void;
}) {
  return (
    <div
      className="fixed inset-0 z-30 flex animate-fade items-center justify-center bg-black/40"
      onKeyDown={(e) => e.key === "Escape" && props.onCancel()}
    >
      <div role="dialog" aria-modal="true" aria-label="Close ByteTrim" className="w-[420px] animate-pop rounded-xl border border-line bg-card p-4 shadow-lg">
        <div className="mb-1 flex items-center justify-between">
          <h2 className="font-display font-semibold">Close ByteTrim?</h2>
          <button className="icon-btn" aria-label="Cancel" onClick={props.onCancel}>
            <X size={14} />
          </button>
        </div>
        <p className="mb-3 text-muted">
          Close to tray keeps ByteTrim running, so it reopens instantly
          {props.sharing ? " and your share link stays active." : "."}
          {props.running && " Exit stops the files still being processed."}
          {!props.running && props.sharing && " Exit ends the link."}
        </p>
        <div className="flex justify-end gap-2">
          <button className="btn" onClick={props.onExit}>
            <SignOut size={14} />
            Exit
          </button>
          <button className="btn btn-primary" autoFocus onClick={props.onTray}>
            <TrayArrowDown size={14} weight="bold" />
            Close to tray
          </button>
        </div>
      </div>
    </div>
  );
}
