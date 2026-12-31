import { useState } from "react";

import styles from "./Changes.module.css";
import { Empty } from "../../widgets/Empty";
import { PageHeader } from "../../widgets/PageHeader";
import { TextButton } from "../../widgets/TextButton";

const CHANGES = [
  { summary: "Edited 3 songs", since: "2 minutes ago", action: "Undo" },
  { summary: "Deleted “The Streets”", since: "1 hour ago", action: "Bring back" },
  { summary: "Fixed 26 songs", since: "Yesterday", action: "Undo" },
];

export function Changes() {
  const [changes, setChanges] = useState(CHANGES);
  return (
    <div className={styles.changes}>
      <PageHeader title="Changes to your files" subtitle="Undo them for 30 days, or for as long as you choose." />
      <ul>
        {changes.map((change) => (
          <li key={change.summary}>
            <p>
              {change.summary}
              <small>{change.since}</small>
            </p>
            <TextButton text={change.action} onPress={() => setChanges(changes.filter((other) => other !== change))} />
          </li>
        ))}
      </ul>
      {changes.length === 0 && <Empty text="Nothing to undo" onStartOver={() => setChanges(CHANGES)} />}
    </div>
  );
}
