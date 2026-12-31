import { Icon, type IconName } from "./Icon";
import styles from "./Files.module.css";

interface Props {
  title: string;
  lines: readonly { icon: IconName; text: string; isNew?: boolean }[];
}

/** What lies in a folder. */
export function Files({ title, lines }: Props) {
  return (
    <div className={styles.files}>
      <p className={styles.title}>
        <Icon name="folder" size={22} />
        {title}
      </p>
      <ul>
        {lines.map(({ icon, text, isNew }) => (
          <li key={text} className={isNew ? styles.new : undefined}>
            <Icon name={icon} size={16} />
            <span>{text}</span>
          </li>
        ))}
      </ul>
    </div>
  );
}
