import { useEffect, useRef } from "react";

import { usePlayer } from "../player/Stage";
import styles from "./Dither.module.css";

interface Props {
  /** The size of a dot. The app uses 3. */
  cell?: number;
}

export function Dither({ cell = 3 }: Props) {
  const reference = useRef<HTMLCanvasElement>(null);
  const player = usePlayer();

  useEffect(() => {
    const canvas = reference.current;
    const area = canvas?.parentElement;
    const context = canvas?.getContext("2d", { alpha: false });
    if (!canvas || !area || !context) {
      return;
    }
    let image = context.createImageData(1, 1);
    const paint = () => {
      player.scene.draw(new Uint32Array(image.data.buffer), image.width, image.height);
      context.putImageData(image, 0, 0);
    };
    const sizes = new ResizeObserver(() => {
      canvas.width = Math.max(1, Math.ceil(area.clientWidth / cell));
      canvas.height = Math.max(1, Math.ceil(area.clientHeight / cell));
      canvas.style.width = `${canvas.width * cell}px`;
      canvas.style.height = `${canvas.height * cell}px`;
      image = context.createImageData(canvas.width, canvas.height);
      paint();
    });
    const forget = player.onPaint(paint);
    sizes.observe(area);
    return () => {
      sizes.disconnect();
      forget();
    };
  }, [cell, player]);

  return (
    <div className={styles.area} aria-hidden>
      <canvas ref={reference} className={styles.canvas} />
    </div>
  );
}
