import { type Song, songs } from "../../player/songs";
import styles from "./Tiles.module.css";

export type Grouping = "Albums" | "Artists" | "Genres" | "Folders";

const GROUPS: Record<Grouping, { field: string; namesOf: (song: Song) => readonly string[] }> = {
  Albums: { field: "album", namesOf: ({ album }) => [album] },
  Artists: { field: "artist", namesOf: ({ artist }) => artist.split(", ") },
  Genres: { field: "genre", namesOf: ({ genres }) => genres },
  Folders: { field: "", namesOf: () => ["Music"] },
};

interface Props {
  by: Grouping;
  onSearch: (search: string) => void;
}

/** What the songs have in common. Opening one searches for its songs. */
export function Tiles({ by, onSearch }: Props) {
  const { field, namesOf } = GROUPS[by];
  const names = [...new Set(songs.flatMap(namesOf))].sort((one, other) => one.localeCompare(other, "en"));
  return (
    <ul className={styles.tiles}>
      {names.map((name) => {
        const members = songs.filter((song) => namesOf(song).includes(name));
        const note = by === "Albums" ? members[0]?.artist : members.length === 1 ? "1 song" : `${members.length} songs`;
        return (
          <li key={name}>
            <button type="button" onClick={() => onSearch(field && `${field}:"${name}"`)}>
              <img src={members[0]?.cover} width={168} height={168} alt="" />
              <b>{name}</b>
              <small>{note}</small>
            </button>
          </li>
        );
      })}
    </ul>
  );
}
