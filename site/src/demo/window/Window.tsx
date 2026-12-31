import {
  createContext,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
  useContext,
  useEffect,
  useRef,
  useState,
} from "react";

import { usePlayer } from "../../player/Stage";
import { Closed, Minimized, Shrunk } from "./Away";
import styles from "./Window.module.css";

export type Shape = "open" | "closed" | "minimized" | "mini";

interface Shell {
  isFull: boolean;
  isPanelOpen: boolean;
  change: (shape: Shape) => void;
  toggleFull: () => void;
  openPanel: (isOpen: boolean) => void;
}

const Context = createContext<Shell | undefined>(undefined);

export function useWindow(): Shell {
  const shell = useContext(Context);
  if (!shell) {
    throw new Error("This belongs in a window");
  }
  return shell;
}

/** Stands in for the window of the app: it closes, shrinks and grows, and the page has to live with that. */
export function Window({ children }: { children: ReactNode }) {
  const player = usePlayer();
  const reference = useRef<HTMLDivElement>(null);
  const [shape, setShape] = useState<Shape>("open");
  const [height, setHeight] = useState<number>();
  const [closings, setClosings] = useState(0);
  const [isFull, setFull] = useState(false);
  const [isPanelOpen, openPanel] = useState(false);

  useEffect(() => {
    const look = () => setFull(document.fullscreenElement === reference.current);
    document.addEventListener("fullscreenchange", look);
    return () => document.removeEventListener("fullscreenchange", look);
  }, []);

  const change = async (next: Shape) => {
    if (isFull) {
      await document.exitFullscreen();
    }
    if (shape === "open") {
      setHeight(reference.current?.offsetHeight);
    }
    if (next === "closed") {
      setClosings(closings + 1);
    }
    if (next === "closed" || shape === "closed") {
      player.change({ isPlaying: next !== "closed" });
    }
    setShape(next);
    reference.current?.focus({ preventScroll: true });
  };
  const toggleFull = () => {
    const change = isFull ? document.exitFullscreen() : reference.current?.requestFullscreen?.();
    change?.catch(() => undefined);
  };
  const press = (event: KeyboardEvent) => {
    const deed = event.ctrlKey
      ? {
          ArrowLeft: () => player.skip(-1),
          ArrowRight: () => player.skip(1),
          m: () => change(shape === "mini" ? "open" : "mini"),
        }[event.key]
      : { Escape: () => openPanel(false) }[event.key];
    if (deed && shape !== "closed") {
      event.preventDefault();
      deed();
    }
  };
  const closePanel = ({ target }: PointerEvent) => {
    if (isPanelOpen && target instanceof Element && !target.closest("[aria-expanded], [role=group]")) {
      openPanel(false);
    }
  };

  const open = () => change("open");
  return (
    <Context value={{ isFull, isPanelOpen, change, toggleFull, openPanel }}>
      <div
        ref={reference}
        className={styles.window}
        style={{ minHeight: shape === "open" ? undefined : height }}
        tabIndex={-1}
        onKeyDown={press}
        onPointerDown={closePanel}
      >
        {shape === "open" && children}
        {shape === "closed" && <Closed times={closings} onOpen={open} />}
        {shape === "minimized" && <Minimized onOpen={open} />}
        {shape === "mini" && <Shrunk onOpen={open} onClose={() => change("closed")} />}
        {isFull && <p className={styles.rest}>The rest of your collection goes here.</p>}
      </div>
    </Context>
  );
}
