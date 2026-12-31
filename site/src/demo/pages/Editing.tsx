import { useState } from "react";

import { indexOf, songAt } from "../../player/songs";
import styles from "./Editing.module.css";
import { PageHeader } from "../../widgets/PageHeader";
import { TextButton } from "../../widgets/TextButton";

const SONGS = ["The Ringer", "P.A.T.", "Rice Balls"].map((title) => songAt(indexOf(title)));
const DIFFERENT = "Different in each song";
const FIELDS = [
  { label: "Artist", shared: "" },
  { label: "Album", shared: "" },
  { label: "Genre", shared: "Rap" },
  { label: "Year", shared: "" },
];
const saved: Record<string, string> = Object.fromEntries(FIELDS.map(({ label, shared }) => [label, shared]));

/** One change for many songs. What they do not share stays as it is. */
export function Editing() {
  const [before, setBefore] = useState(saved);
  const [now, setNow] = useState(saved);
  const isChanged = FIELDS.some(({ label }) => now[label] !== before[label]);
  return (
    <div className={styles.editing}>
      <PageHeader
        title={`Editing ${SONGS.length} songs`}
        subtitle={isChanged ? "Only what you change is written." : "Fill in a field to change it in all of them."}
      >
        {isChanged && <TextButton text="Discard" onPress={() => setNow(before)} />}
        {isChanged && (
          <TextButton text={`Save ${SONGS.length} songs`} look="primary" onPress={() => setBefore(now)} />
        )}
      </PageHeader>
      <div className={styles.form}>
        <ul>
          {SONGS.map(({ title, cover, artist }) => (
            <li key={title}>
              <img src={cover} width={44} height={44} alt="" loading="lazy" />
              <p>
                {title}
                <small>{now["Artist"] || artist}</small>
              </p>
              {isChanged && <i />}
            </li>
          ))}
        </ul>
        <div className={styles.fields}>
          {FIELDS.map(({ label }) => (
            <label key={label} className={now[label] === before[label] ? undefined : styles.changed}>
              {label}
              <input
                value={now[label]}
                placeholder={DIFFERENT}
                onChange={({ currentTarget }) => setNow({ ...now, [label]: currentTarget.value })}
              />
            </label>
          ))}
        </div>
      </div>
    </div>
  );
}
