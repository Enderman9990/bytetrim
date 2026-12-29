export function Switch(props: {
  label: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={props.checked}
      disabled={props.disabled}
      onClick={() => props.onChange(!props.checked)}
      className="inline-flex h-8 shrink-0 items-center gap-2 font-medium whitespace-nowrap disabled:opacity-45"
    >
      <span
        className={`flex h-4.5 w-8 items-center rounded-full border p-0.5 transition-colors ${
          props.checked ? "border-ink bg-ink" : "border-line bg-line"
        }`}
      >
        <span
          className={`size-3 rounded-full bg-card transition-transform ${props.checked ? "translate-x-3.5" : ""}`}
        />
      </span>
      {props.label}
    </button>
  );
}
