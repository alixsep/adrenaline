import { useState } from "react";
import { siLinux } from "simple-icons";

import { Choice } from "../widgets/Choice";
import {
  addressOf,
  type Download,
  downloads,
  fileOf,
  PROCESSORS,
  type Processor,
  sizeOf,
  type System,
  VERSION,
} from "../downloads";
import { Icon } from "../widgets/Icon";
import { Mark } from "../widgets/Mark";
import styles from "./Downloads.module.css";

const SYSTEMS: readonly { system: System; needs: string }[] = [
  { system: "Windows", needs: "10 and 11" },
  { system: "Linux", needs: "from 2022 or later" },
];

function Row({ download, processor }: { download: Download; processor: Processor }) {
  const file = fileOf(download, processor);
  return (
    <li>
      <a className={styles.row} href={addressOf(file)}>
        <span className={styles.names}>
          {download.names.map((name) =>
            typeof name === "string" ? (
              <span key={name}>
                <Icon name="windows" />
                {name}
              </span>
            ) : (
              <span key={name.title}>
                <Mark icon={name} />
                {name.title}
              </span>
            ),
          )}
        </span>
        <span className={styles.note}>{download.note}</span>
        <span className={styles.size}>{sizeOf(file)}</span>
        <Icon name="download" size={18} />
      </a>
    </li>
  );
}

export function Downloads() {
  const [processor, setProcessor] = useState<Processor>("Intel and AMD");
  return (
    <section id="download" className={styles.downloads}>
      <div className={styles.head}>
        <h2>Download</h2>
        <p>Version {VERSION}. Free and open source, without account, adverts or tracking.</p>
        <Choice label="Processor" options={PROCESSORS} chosen={processor} onChoose={setProcessor} />
      </div>
      <div className={styles.systems}>
        {SYSTEMS.map(({ system, needs }) => (
          <div key={system} className={styles.system}>
            <h3>
              {system === "Windows" ? <Icon name="windows" size={28} /> : <Mark icon={siLinux} size={28} />}
              {system}
              <small>{needs}</small>
            </h3>
            <ul>
              {downloads
                .filter((download) => download.system === system)
                .map((download) => (
                  <Row key={download.ending} download={download} processor={processor} />
                ))}
            </ul>
            {system === "Windows" && (
              <p className={styles.advice}>
                Windows may warn about an unknown publisher, because the program is not signed. Choose “More info”, then
                “Run anyway”.
              </p>
            )}
          </div>
        ))}
      </div>
    </section>
  );
}
