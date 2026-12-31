import { useState } from "react";

import { Icon } from "../../widgets/Icon";
import { songs } from "../../player/songs";
import { IconButton } from "../../widgets/IconButton";
import { ALWAYS_SHOWN, builtIn, type Playlist } from "../../content/playlists";
import styles from "./Sidebar.module.css";

const MINUTES = Math.round(songs.reduce((sum, { seconds }) => sum + seconds, 0) / 60);

interface Props {
  own: readonly Playlist[];
  open: Playlist | undefined;
  onOpen: (playlist: Playlist) => void;
  onAdd: () => void;
}

export function Sidebar({ own, open, onOpen, onAdd }: Props) {
  const [showsAll, setShowsAll] = useState(false);
  const row = (playlist: Playlist) => (
    <li key={playlist.name}>
      <button type="button" aria-pressed={playlist === open} onClick={() => onOpen(playlist)}>
        <Icon name={playlist.icon} size={16} />
        <span>{playlist.name}</span>
        <small>{songs.filter(playlist.holds).length}</small>
      </button>
    </li>
  );
  return (
    <div className={styles.sidebar}>
      <div className={styles.head}>
        <p>Playlists</p>
        <IconButton icon="add" label="Add a playlist" size={16} isLast onPress={onAdd} />
      </div>
      <ul className={styles.lists}>
        {builtIn.slice(0, showsAll ? undefined : ALWAYS_SHOWN).map(row)}
        <li className={styles.fold}>
          <button type="button" aria-expanded={showsAll} onClick={() => setShowsAll(!showsAll)}>
            <Icon name={showsAll ? "fold" : "unfold"} size={16} />
            <span>{showsAll ? "Fewer" : "More"}</span>
          </button>
        </li>
        {own.map(row)}
      </ul>
      <p className={styles.summary}>
        {songs.length} songs, {MINUTES} min
      </p>
    </div>
  );
}
