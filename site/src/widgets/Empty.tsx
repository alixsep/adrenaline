import styles from "./Empty.module.css";
import { TextButton } from "./TextButton";

export function Empty({ text, onStartOver }: { text: string; onStartOver: () => void }) {
  return (
    <div className={styles.empty}>
      <p>{text}</p>
      <TextButton text="Start over" onPress={onStartOver} />
    </div>
  );
}
