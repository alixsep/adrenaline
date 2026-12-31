import styles from "./TextButton.module.css";

interface Props {
  text: string;
  look?: "button" | "quiet" | "primary";
  onPress: () => void;
}

export function TextButton({ text, look = "button", onPress }: Props) {
  return (
    <button type="button" className={styles[look]} onClick={onPress}>
      {text}
    </button>
  );
}
