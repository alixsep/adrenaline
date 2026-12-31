import { Changes } from "../demo/pages/Changes";
import { Editing } from "../demo/pages/Editing";
import { Equalizer } from "../demo/pages/Equalizer";
import { Share } from "../demo/pages/Share";
import styles from "./More.module.css";

export function More() {
  return (
    <div className={styles.parts}>
      <Equalizer />
      <Share />
      <Editing />
      <Changes />
    </div>
  );
}
