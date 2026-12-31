import {
  createContext,
  type CSSProperties,
  type ReactNode,
  useContext,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

import { type Playback, Player, type Start } from "./player";

const FRAME = 1 / 15;
const IN_SIGHT = "-12% 0px";

const Playing = createContext<Player | undefined>(undefined);

export function usePlayer(): Player {
  const player = useContext(Playing);
  if (!player) {
    throw new Error("This belongs on a stage");
  }
  return player;
}

function usePlaybackOf(player: Player): Playback {
  return useSyncExternalStore(player.subscribe, player.now, player.now);
}

export function usePlayback(): Playback {
  return usePlaybackOf(usePlayer());
}

export function useSeconds(): number {
  const player = usePlayer();
  return useSyncExternalStore(player.subscribe, player.seconds, player.seconds);
}

/** Something that follows the exact time, for whatever a whole second is too rough. */
export function useMoment<Value extends string | number>(at: (player: Player) => Value): Value {
  const player = usePlayer();
  const now = () => at(player);
  return useSyncExternalStore(player.onPaint, now, now);
}

interface Props {
  start: Start;
  className?: string | undefined;
  children: ReactNode;
}

/** Has a player of its own, and the colour of what it plays. Time only passes while it is seen. */
export function Stage({ start, className, children }: Props) {
  const [player] = useState(() => new Player(start));
  const reference = useRef<HTMLDivElement>(null);
  usePlaybackOf(player);

  useEffect(() => {
    if (!reference.current) {
      return;
    }
    const isStill = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (isStill) {
      player.change({ isPlaying: false });
    }
    let timer: ReturnType<typeof setInterval> | undefined;
    const sight = new IntersectionObserver(
      ([entry]) => {
        clearInterval(timer);
        if (entry?.isIntersecting) {
          timer = setInterval(() => player.pass(FRAME, isStill), 1000 * FRAME);
        }
      },
      { rootMargin: IN_SIGHT },
    );
    sight.observe(reference.current);
    return () => {
      clearInterval(timer);
      sight.disconnect();
    };
  }, [player]);

  return (
    <Playing value={player}>
      <div ref={reference} className={className} style={{ "--record": player.colour } as CSSProperties}>
        {children}
      </div>
    </Playing>
  );
}
