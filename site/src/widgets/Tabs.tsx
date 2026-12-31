import styles from "./Tabs.module.css";

interface Props<Name extends string> {
  label: string;
  tabs: readonly { name: Name; badge?: number }[];
  chosen: string;
  onChoose: (name: Name) => void;
}

export function Tabs<Name extends string>({ label, tabs, chosen, onChoose }: Props<Name>) {
  return (
    <div className={styles.tabs} role="group" aria-label={label}>
      {tabs.map(({ name, badge = 0 }) => (
        <button key={name} type="button" aria-pressed={name === chosen} onClick={() => onChoose(name)}>
          {name}
          {badge > 0 && <sup>{badge}</sup>}
        </button>
      ))}
    </div>
  );
}
