import { Icon } from "../../widgets/Icon";
import { type Answers, rules } from "../../content/rules";
import styles from "./Rules.module.css";

const STATES = { fixed: "In order", ignored: "Left as it is", open: "1 song breaks it" };

/** What Inbox and Checkup look for. A rule takes on the colour when nothing breaks it any more. */
export function Rules({ answers }: { answers: Answers }) {
  return (
    <ul className={styles.rules} aria-label="Rules">
      {rules.map(({ name, icon, title, wrong, right }) => {
        const state = answers[name] ?? "open";
        return (
          <li key={name} className={state === "fixed" ? styles.kept : undefined}>
            <p className={styles.title}>
              <Icon name={icon} size={28} />
              {title}
            </p>
            <p className={styles.wrong}>
              <Icon name="close" size={12} />
              <s>{wrong}</s>
            </p>
            <p className={styles.right}>
              <Icon name="check" size={12} />
              <span>{right}</span>
            </p>
            <p className={styles.state}>{STATES[state]}</p>
          </li>
        );
      })}
    </ul>
  );
}
