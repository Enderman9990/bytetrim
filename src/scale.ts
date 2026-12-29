import { useEffect } from "react";

/** The window size the layout is drawn for. */
const BASE_WIDTH = 900;
const BASE_HEIGHT = 650;

/**
 * Scale the whole UI with the window, so a maximised window or a large display
 * gets larger type and controls, not just more empty space.
 */
export function useWindowScale() {
  useEffect(() => {
    const apply = () => {
      const fit = Math.min(window.innerWidth / BASE_WIDTH, window.innerHeight / BASE_HEIGHT);
      document.documentElement.style.zoom = String(Math.min(Math.max(fit, 0.8), 1.6));
    };
    apply();
    window.addEventListener("resize", apply);
    return () => window.removeEventListener("resize", apply);
  }, []);
}
