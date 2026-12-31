import { useState } from "react";

import { usePlayer } from "../../player/Stage";
import { Appearance } from "../pages/Appearance";
import { Changes } from "../pages/Changes";
import { Checkup } from "../pages/Checkup";
import { useCollection } from "../state/collection";
import { Deck } from "../player/Deck";
import { Inbox } from "../pages/Inbox";
import { Lyrics } from "../pages/Lyrics";
import { PageHeader } from "../../widgets/PageHeader";
import { listOf, ownAtFirst, type Playlist, smart } from "../../content/playlists";
import styles from "./Program.module.css";
import { searchFor } from "../state/search";
import { Sidebar } from "./Sidebar";
import { SongTable } from "../pages/SongTable";
import { Statistics } from "../pages/Statistics";
import { type Page, Strip } from "./Strip";
import { Tiles } from "../pages/Tiles";

/** The window as it is when the app opens, with most of its pages. */
export function Program() {
  const player = usePlayer();
  const [page, setPage] = useState<Page>("Songs");
  const [search, setSearch] = useState("");
  const [own, setOwn] = useState(ownAtFirst);
  const [playlist, setPlaylist] = useState<Playlist>();
  const collection = useCollection();

  const show = (page: Page) => {
    setPlaylist(undefined);
    setPage(page);
  };
  const find = (search: string) => {
    setSearch(search);
    show("Songs");
  };
  const keep = (kept: Playlist) => {
    setOwn([...own.filter(({ name }) => name !== kept.name), kept]);
    setPlaylist(kept);
  };

  const content = () => {
    if (playlist) {
      return (
        <>
          <PageHeader title={playlist.name} subtitle={playlist.icon === "smart" ? "Fills itself" : ""} />
          <SongTable holds={playlist.holds} />
        </>
      );
    }
    switch (page) {
      case "Songs":
        return <SongTable holds={searchFor(search)} />;
      case "Inbox":
        return <Inbox collection={collection} />;
      case "Checkup":
        return <Checkup collection={collection} />;
      case "Lyrics":
        return <Lyrics />;
      case "Changes":
        return <Changes />;
      case "Statistics":
        return <Statistics />;
      case "Settings":
        return <Appearance />;
      default:
        return <Tiles by={page} onSearch={find} />;
    }
  };
  return (
    <>
      <Deck />
      <Strip
        page={playlist ? undefined : page}
        collection={collection}
        search={search}
        onShow={show}
        onSearch={find}
        onKeep={() => {
          keep(smart(search, search));
          setSearch("");
        }}
      />
      <div className={styles.body}>
        <Sidebar
          own={own}
          open={playlist}
          onOpen={setPlaylist}
          onAdd={() => keep(listOf(`Playlist ${own.length + 1}`, [player.song.title]))}
        />
        <div key={playlist?.name ?? page} className={styles.page}>
          {content()}
        </div>
      </div>
    </>
  );
}
