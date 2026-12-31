import styles from "./Choice.module.css";

interface Props<Option extends string> {
  label: string;
  options: readonly Option[];
  chosen: Option | undefined;
  onChoose: (option: Option) => void;
}

export function Choice<Option extends string>({ label, options, chosen, onChoose }: Props<Option>) {
  return (
    <div className={styles.choice} role="group" aria-label={label}>
      {options.map((option) => (
        <button
          key={option}
          type="button"
          className={styles.option}
          aria-pressed={option === chosen}
          onClick={() => onChoose(option)}
        >
          {option}
        </button>
      ))}
    </div>
  );
}
