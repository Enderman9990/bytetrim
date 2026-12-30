// Drag a finished file out of ByteTrim into another app.
import { startDrag } from "@crabnebula/tauri-plugin-drag";
import preview from "../src-tauri/icons/128x128.png?inline";

/** Set while our own file is being dragged, so dropping it back adds nothing. */
export const dragOut = { active: false };

const done = () => setTimeout(() => (dragOut.active = false), 300);

/** Props for the element that can be dragged away. */
export const draggableFile = (path: string | undefined) =>
  path
    ? {
        draggable: true,
        title: "Drag into another app",
        onDragStart: (e: { preventDefault: () => void }) => {
          // The system drag carries the real file; the web one would not.
          e.preventDefault();
          dragOut.active = true;
          startDrag({ item: [path], icon: preview, mode: "copy" }, done).catch((error) => {
            console.error(error);
            done();
          });
        },
      }
    : {};
