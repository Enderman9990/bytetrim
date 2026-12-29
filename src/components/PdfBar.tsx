import { FilePdf } from "@phosphor-icons/react";
import type { Options } from "../types";
import { Switch } from "./Switch";

const DPI: [number | null, string][] = [
  [null, "Original"],
  [300, "300 (print)"],
  [200, "200"],
  [150, "150 (screen)"],
  [96, "96"],
  [72, "72 (smallest)"],
];

/** Shown only while the queue holds a PDF. */
export function PdfBar(props: { options: Options; onChange: (patch: Partial<Options>) => void }) {
  const { options: o, onChange } = props;
  return (
    <div className="flex h-12 shrink-0 animate-rise items-center gap-4 border-t border-line bg-card px-3">
      <span className="flex items-center gap-1.5 font-display font-semibold">
        <FilePdf size={18} weight="bold" /> PDF
      </span>
      <label className="flex items-center gap-2">
        <span className="text-[11px] font-semibold text-muted">Image DPI</span>
        <select
          className="field w-32"
          value={String(o.pdfDpi)}
          onChange={(e) => onChange({ pdfDpi: e.target.value === "null" ? null : Number(e.target.value) })}
        >
          {DPI.map(([value, text]) => (
            <option key={text} value={String(value)}>
              {text}
            </option>
          ))}
        </select>
      </label>
      <label className="flex min-w-0 flex-1 items-center gap-2" title="JPEG quality of images inside the PDF">
        <span className="text-[11px] font-semibold text-muted">Quality</span>
        <input
          type="range"
          className="min-w-0 flex-1"
          min={1}
          max={100}
          value={o.pdfQuality}
          onChange={(e) => onChange({ pdfQuality: Number(e.target.value) })}
        />
        <span className="w-9 text-right font-mono text-xs tabular-nums">{o.pdfQuality}%</span>
      </label>
      <Switch label="Grayscale images" checked={o.pdfGrayscale} onChange={(pdfGrayscale) => onChange({ pdfGrayscale })} />
    </div>
  );
}
