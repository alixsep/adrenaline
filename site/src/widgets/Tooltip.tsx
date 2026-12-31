import styles from "./Tooltip.module.css";

interface Props {
  text: string;
  keys?: string | undefined;
  className?: string | undefined;
}

export function Tooltip({ text, keys, className }: Props) {
  return (
    <span className={`${styles.tooltip} ${className ?? ""}`} aria-hidden>
      {text}
      {keys && <span className={styles.keys}>{keys}</span>}
    </span>
  );
}
