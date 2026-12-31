import { Icon } from "../../widgets/Icon";
import { usePlayback, usePlayer } from "../../player/Stage";
import { clock, type Song, songs } from "../../player/songs";
import styles from "./SongTable.module.css";

export function SongTable({ holds }: { holds: (song: Song) => boolean }) {
  const player = usePlayer();
  const { song: current, isPlaying } = usePlayback();
  const choose = (index: number) => (index === current ? player.toggle() : player.play(index));
  return (
    <div className={styles.songs}>
      <div className={styles.head} aria-hidden>
        <span />
        <span>Title</span>
        <span>Artist</span>
        <span>Album</span>
        <span>Genre</span>
        <span>Plays</span>
        <span>Length</span>
      </div>
      <ul>
        {songs.map((song, index) => {
          const { title, artist, album, genres, plays, cover, seconds } = song;
          const isCurrent = index === current;
          return (
            holds(song) && (
              <li key={title}>
                <button
                  type="button"
                  className={styles.row}
                  aria-current={isCurrent}
                  aria-label={`${isCurrent && isPlaying ? "Pause" : "Play"} ${title}`}
                  onClick={() => choose(index)}
                >
                  <span className={styles.cover}>
                    <img src={cover} width={48} height={48} alt="" />
                    <span className={styles.sign}>
                      <Icon name={isCurrent && isPlaying ? "pause" : "play"} size={16} />
                    </span>
                  </span>
                  <span className={styles.title}>{title}</span>
                  <span>{artist}</span>
                  <span>{album}</span>
                  <span>{genres.join(", ")}</span>
                  <span>{plays}</span>
                  <span>{clock(seconds)}</span>
                </button>
              </li>
            )
          );
        })}
      </ul>
      {!songs.some(holds) && <p className={styles.none}>No songs match</p>}
    </div>
  );
}
