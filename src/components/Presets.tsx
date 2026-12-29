import { FloppyDisk, X } from "@phosphor-icons/react";
import { useState } from "react";
import type { Options } from "../types";
import { tuning } from "../types";

export interface Preset {
  name: string;
  settings: ReturnType<typeof tuning> & { targetMb: number };
}

/** Your own named settings, kept at the top of Advanced. */
export function Presets(props: {
  presets: Preset[];
  options: Options;
  onApply: (preset: Preset) => void;
  onChange: (presets: Preset[]) => void;
}) {
  const [name, setName] = useState("");
  const save = () => {
    const label = name.trim();
    if (!label) return;
    const settings = { ...tuning(props.options), targetMb: props.options.targetMb };
    props.onChange([...props.presets.filter((p) => p.name !== label), { name: label, settings }]);
    setName("");
  };
  return (
    <div className="flex flex-wrap items-center gap-1.5 border-t border-line bg-card px-3 pt-2">
      <span className="mr-1 font-display text-xs font-semibold">My presets</span>
      {props.presets.map((p) => (
        <span key={p.name} className="flex animate-pop items-center rounded-full border border-line">
          <button className="h-6 max-w-40 truncate pr-1 pl-2.5 font-medium" onClick={() => props.onApply(p)}>
            {p.name}
          </button>
          <button className="icon-btn size-6" aria-label={`Delete preset ${p.name}`} onClick={() => props.onChange(props.presets.filter((x) => x !== p))}>
            <X size={11} />
          </button>
        </span>
      ))}
      <form className="ml-auto flex items-center gap-1" onSubmit={(e) => (e.preventDefault(), save())}>
        <input className="field h-7 w-36 select-text" maxLength={24} placeholder="Name, e.g. Email" aria-label="Preset name" value={name} onChange={(e) => setName(e.target.value)} />
        <button className="btn h-7" type="submit" disabled={!name.trim()}>
          <FloppyDisk size={14} /> Save
        </button>
      </form>
    </div>
  );
}
