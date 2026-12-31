import { Deck } from "../demo/player/Deck";
import { InOrder } from "../demo/InOrder";
import { Lyrics } from "../demo/pages/Lyrics";
import { MiniPlayer } from "../demo/player/MiniPlayer";
import { SharedLibrary } from "../demo/SharedLibrary";
import { Statistics } from "../demo/pages/Statistics";
import { Versions } from "../demo/pages/Versions";
import { Window } from "../demo/window/Window";
import { Feature } from "./Feature";
import styles from "./Features.module.css";
import { More } from "./More";
import { Performance } from "./Performance";

export function Features() {
  return (
    <>
      <Feature
        start={{ song: "Dance No More", seconds: 80 }}
        title="In order"
        text="New songs wait in the Inbox until they follow your rules, then join one flat folder. Checkup finds what breaks them later. Nothing changes until you agree, and you can undo it."
      >
        <InOrder />
      </Feature>
      <Feature
        start={{ song: "Rice Balls", seconds: 70 }}
        title="One library"
        text="Keep it beside your songs on a shared drive or a NAS, and choose the same folder on every computer. Rate a song on one, and the other knows."
      >
        <SharedLibrary />
      </Feature>
      <Feature
        start={{ song: "The Streets", seconds: 88 }}
        title="Statistics"
        text="What you listened to, how much and when. It stays on your computer, unless you connect ListenBrainz."
      >
        <div className={styles.panel}>
          <Statistics />
        </div>
      </Feature>
      <Feature
        start={{ song: "Utmost Savage Mode, Pt.2", seconds: 126.6, order: "Repeat this song" }}
        title="Lyrics"
        text="They follow the song line by line, whatever the lines say. Click one to jump to it."
      >
        <Window>
          <Deck />
          <Lyrics />
        </Window>
      </Feature>
      <Performance />
      <Feature
        start={{ song: "New Gods", seconds: 41, preset: "Slowed + reverb" }}
        title="Slowed + reverb"
        text="Slow down, speed up or retune any song while it plays. It is made from your own file in full quality, so there is no other version to look for."
      >
        <Window>
          <Deck />
          <Versions />
        </Window>
      </Feature>
      <Feature
        start={{ song: "BASS DOWN LOW", seconds: 52 }}
        title="Mini player"
        text="A bar, a strip, a tile or a tower. Drag it to whatever fits your screen."
      >
        <div className={styles.minis}>
          <MiniPlayer start={{ song: "Rice Balls", seconds: 70 }} />
          <MiniPlayer start={{ song: "BASS DOWN LOW", seconds: 95 }} />
          <MiniPlayer start={{ song: "The Streets", seconds: 120 }} />
          <MiniPlayer start={{ song: "P.A.T.", seconds: 40 }} />
          <MiniPlayer start={{ song: "The Ringer", seconds: 210 }} />
          <MiniPlayer start={{ song: "Dance No More", seconds: 33 }} />
          <MiniPlayer start={{ song: "New Gods", seconds: 101 }} />
        </div>
      </Feature>
      <Feature
        start={{ song: "P.A.T.", seconds: 41 }}
        title="Also"
        text="An equalizer that reads AutoEq presets, songs made small enough for a chat, one edit for many songs, and a way back from everything."
      >
        <More />
      </Feature>
    </>
  );
}
