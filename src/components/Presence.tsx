import { useEffect, useState, type ReactNode } from "react";

/** Keeps a closing element mounted just long enough to fade out. */
export function Presence({ show, children }: { show: boolean; children: ReactNode }) {
  const [mounted, setMounted] = useState(show);
  const [kept, setKept] = useState(children);
  if (show && kept !== children) setKept(children);
  if (show && !mounted) setMounted(true);

  useEffect(() => {
    if (show) return;
    const timer = setTimeout(() => setMounted(false), 180);
    return () => clearTimeout(timer);
  }, [show]);

  if (!mounted) return null;
  return <div className={show ? "contents" : "leaving contents"}>{show ? children : kept}</div>;
}
