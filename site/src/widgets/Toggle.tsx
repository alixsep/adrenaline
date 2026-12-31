import styles from "./Toggle.module.css";

export function Toggle({ label, isOn, onToggle }: { label: string; isOn: boolean; onToggle: () => void }) {
  return (
    <button type="button" role="switch" className={styles.toggle} aria-label={label} aria-checked={isOn} onClick={onToggle} />
  );
}
