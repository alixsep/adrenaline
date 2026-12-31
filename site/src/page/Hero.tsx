import { siGithub, siRust } from "simple-icons";

import { Program } from "../demo/window/Program";
import { Window } from "../demo/window/Window";
import { addressOf, bestFor, fileOf, REPOSITORY, sizeOf, useSystem } from "../downloads";
import { Icon } from "../widgets/Icon";
import { Lettering } from "../widgets/Lettering";
import { Mark } from "../widgets/Mark";
import { usePlayback, usePlayer } from "../player/Stage";
import styles from "./Hero.module.css";
import { Poster } from "./Poster";

function BestDownload() {
  const system = useSystem();
  if (!system) {
    return (
      <a className={styles.primary} href="#download">
        <Icon name="download" />
        Download
      </a>
    );
  }
  const file = fileOf(bestFor(system), "Intel and AMD");
  return (
    <a className={styles.primary} href={addressOf(file)}>
      <Icon name={system === "Windows" ? "windows" : "download"} />
      Download for {system}
      <small>{sizeOf(file)}</small>
    </a>
  );
}

function Name() {
  const player = usePlayer();
  return (
    <h1>
      <button type="button" className={styles.name} aria-label="Adrenaline" onClick={() => player.rush()}>
        <Lettering className={styles.lettering} />
      </button>
    </h1>
  );
}

function Note() {
  const { volume } = usePlayback();
  return (
    <p className={styles.note}>
      {volume > 0.95
        ? "Louder will not help. This copy is silent, and your neighbours are grateful."
        : "A silent copy to click around in. The real one plays your own MP3, FLAC, AAC, ALAC, Vorbis, Opus, WAV and AIFF files, without gaps."}
    </p>
  );
}

export function Hero() {
  const head = (
    <header>
      <Name />
      <div className={styles.line}>
        <p className={styles.sentence}>
          <Mark icon={siRust} size={64} />
          <span>Rust-based native music player for Linux and Windows that keeps your collection in order.</span>
        </p>
        <nav className={styles.links} aria-label="Get Adrenaline">
          <a className={styles.star} href={REPOSITORY}>
            <Mark icon={siGithub} />
            Star it on GitHub
            <Icon name="star" />
          </a>
          <BestDownload />
        </nav>
      </div>
    </header>
  );
  return (
    <Poster start={{ song: "Utmost Savage Mode, Pt.2", seconds: 63, arrives: false }} head={head}>
      <Window>
        <Program />
      </Window>
      <Note />
    </Poster>
  );
}
