import { Icon, type IconName } from "./Icon";
import styles from "./IconButton.module.css";
import { Tooltip } from "./Tooltip";

interface Props {
  icon: IconName;
  label: string;
  keys?: string;
  size?: number;
  isQuiet?: boolean;
  /** For a button at the edge, whose hint would not fit in the middle. */
  isLast?: boolean;
  /** For a button that opens something. */
  isOpen?: boolean;
  onPress: () => void;
}

export function IconButton({ icon, label, keys, size = 18, isQuiet = false, isLast = false, isOpen, onPress }: Props) {
  return (
    <button
      type="button"
      className={`${styles.button} ${isQuiet ? styles.quiet : ""}`}
      aria-label={label}
      aria-expanded={isOpen}
      onClick={onPress}
    >
      <Icon name={icon} size={size} />
      <Tooltip text={label} keys={keys} className={isLast ? styles.last : styles.hint} />
    </button>
  );
}
