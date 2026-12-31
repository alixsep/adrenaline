import { type ReactNode, useState } from "react";

import { usePlayback, usePlayer } from "../../player/Stage";
import { Choice } from "../../widgets/Choice";
import styles from "./Share.module.css";
import { TextButton } from "../../widgets/TextButton";
import { Toggle } from "../../widgets/Toggle";

const FORMATS = ["Original", "MP3", "AAC", "Opus"] as const;
const QUALITIES = ["128", "192", "256", "320"] as const;
const KILOBITS_OF_A_MEGABYTE = 8_000;

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className={styles.row}>
      <span>{label}</span>
      {children}
    </div>
  );
}

export function Share() {
  usePlayback();
  const { title, artist, cover, seconds, bitrate } = usePlayer().song;
  const [format, setFormat] = useState<(typeof FORMATS)[number]>("Opus");
  const [quality, setQuality] = useState<(typeof QUALITIES)[number]>("128");
  const [keepsDetails, setKeepsDetails] = useState(true);
  const [copied, setCopied] = useState("");
  const kind = `${title} ${format} ${quality} ${keepsDetails}`;
  const size = (seconds * (format === "Original" ? bitrate : Number(quality))) / KILOBITS_OF_A_MEGABYTE;
  return (
    <div className={styles.share}>
      <div className={styles.song}>
        <img src={cover} width={44} height={44} alt="" loading="lazy" />
        <p>
          <b>Share “{title}”</b>
          {artist}
        </p>
      </div>
      <Row label="Format">
        <Choice label="Format" options={FORMATS} chosen={format} onChoose={setFormat} />
      </Row>
      {format !== "Original" && (
        <Row label="Quality">
          <Choice label="Quality in kbit/s" options={QUALITIES} chosen={quality} onChoose={setQuality} />
        </Row>
      )}
      <Row label="Include title, artist and cover">
        <Toggle label="Include details" isOn={keepsDetails} onToggle={() => setKeepsDetails(!keepsDetails)} />
      </Row>
      <div className={styles.end}>
        <span role="status">{copied === kind ? "Copied. Paste it into a chat." : `${size.toFixed(1)} MB`}</span>
        <TextButton text="Copy" look="primary" onPress={() => setCopied(kind)} />
      </div>
    </div>
  );
}
