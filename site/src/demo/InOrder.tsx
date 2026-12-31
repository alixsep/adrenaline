import { useState } from "react";

import { Checkup } from "./pages/Checkup";
import { problemsLeft, useCollection } from "./state/collection";
import { Files } from "../widgets/Files";
import styles from "./InOrder.module.css";
import { Inbox } from "./pages/Inbox";
import { Rules } from "./pages/Rules";
import { filesAfter } from "../content/rules";
import { Tabs } from "../widgets/Tabs";

const byName = new Intl.Collator("en", { numeric: true }).compare;

/** Inbox and Checkup, the rules they share, and the folder that both keep in order. */
export function InOrder() {
  const [page, setPage] = useState<"Inbox" | "Checkup">("Checkup");
  const collection = useCollection();
  const { waiting, answers, added } = collection;
  const files = [...filesAfter(answers), ...added.map((text) => ({ text, isNew: true }))];
  return (
    <>
      <Rules answers={answers} />
      <div className={styles.parts}>
        <div className={styles.page}>
          <div className={styles.tabs}>
            <Tabs
              label="Pages"
              tabs={[
                { name: "Inbox", badge: waiting.length },
                { name: "Checkup", badge: problemsLeft(answers).length },
              ]}
              chosen={page}
              onChoose={setPage}
            />
          </div>
          {page === "Inbox" ? <Inbox collection={collection} /> : <Checkup collection={collection} />}
        </div>
        <Files
          title="Music"
          lines={files.sort((one, other) => byName(one.text, other.text)).map((file) => ({ icon: "note", ...file }))}
        />
      </div>
    </>
  );
}
