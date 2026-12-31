import { siLinux } from "simple-icons";
import { type ReactNode, useState } from "react";

import { Icon, type IconName } from "../widgets/Icon";
import { Mark } from "../widgets/Mark";
import { indexOf, songAt } from "../player/songs";
import { Files } from "../widgets/Files";
import { Rating } from "../widgets/Rating";
import styles from "./SharedLibrary.module.css";

const SONGS = ["New Gods", "P.A.T.", "Rice Balls", "The Ringer", "Utmost Savage Mode, Pt.2"].map((title) =>
  songAt(indexOf(title)),
);
const CONTENTS: readonly { icon: IconName; text: string }[] = [
  { icon: "most-played", text: "Plays and ratings" },
  { icon: "playlist", text: "Playlists" },
  { icon: "lyrics", text: "Lyrics" },
  { icon: "settings", text: "Rules, and what you answered" },
  { icon: "undo", text: "Originals, to undo changes" },
];
const MILLISECONDS_TO_ARRIVE = 700;

type Ratings = readonly number[];

interface ComputerProps {
  name: string;
  icon: ReactNode;
  ratings: Ratings;
  onRate: (song: number, stars: number) => void;
}

function Computer({ name, icon, ratings, onRate }: ComputerProps) {
  return (
    <section className={styles.computer} aria-label={name}>
      <p className={styles.name}>
        {icon}
        {name}
      </p>
      <ul>
        {SONGS.map(({ title, plays, cover }, index) => (
          <li key={title}>
            <img src={cover} width={52} height={52} alt="" loading="lazy" />
            <p>
              {title}
              <small>{plays} plays</small>
            </p>
            <Rating label={`Rating of ${title}`} stars={ratings[index] ?? 0} onRate={(stars) => onRate(index, stars)} />
          </li>
        ))}
      </ul>
    </section>
  );
}

/** Two computers with one library: what is rated on one arrives on the other. */
export function SharedLibrary() {
  const [desktop, setDesktop] = useState<Ratings>(SONGS.map(({ stars }) => stars));
  const [laptop, setLaptop] = useState(desktop);
  const rate = (song: number, stars: number, setHere: typeof setDesktop, setThere: typeof setDesktop) => {
    const change = (ratings: Ratings) => ratings.with(song, stars);
    setHere(change);
    setTimeout(() => setThere(change), MILLISECONDS_TO_ARRIVE);
  };
  return (
    <div className={styles.parts}>
      <Computer
        name="Desktop with Linux"
        icon={<Mark icon={siLinux} size={22} />}
        ratings={desktop}
        onRate={(song, stars) => rate(song, stars, setDesktop, setLaptop)}
      />
      <Files title="Your library" lines={CONTENTS} />
      <Computer
        name="Laptop with Windows"
        icon={<Icon name="windows" size={22} />}
        ratings={laptop}
        onRate={(song, stars) => rate(song, stars, setLaptop, setDesktop)}
      />
    </div>
  );
}
