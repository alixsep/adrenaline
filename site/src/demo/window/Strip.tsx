import { Icon, type IconName } from "../../widgets/Icon";
import { type Collection, problemsLeft } from "../state/collection";
import { IconButton } from "../../widgets/IconButton";
import styles from "./Strip.module.css";
import { Tabs } from "../../widgets/Tabs";
import { TextButton } from "../../widgets/TextButton";
import type { Grouping } from "../pages/Tiles";

type Extra = "Lyrics" | "Changes" | "Statistics" | "Settings";
type Tab = "Songs" | Grouping | "Inbox" | "Checkup";
export type Page = Tab | Extra;

const EXTRAS: readonly { page: Extra; icon: IconName; label: string; isLast?: boolean }[] = [
  { page: "Lyrics", icon: "lyrics", label: "Lyrics" },
  { page: "Changes", icon: "history", label: "Changes to your files" },
  { page: "Statistics", icon: "statistics", label: "Statistics" },
  { page: "Settings", icon: "settings", label: "Settings", isLast: true },
];
const BROWSING: readonly { name: Tab }[] = [
  { name: "Songs" },
  { name: "Albums" },
  { name: "Artists" },
  { name: "Genres" },
  { name: "Folders" },
];

interface Props {
  page: Page | undefined;
  collection: Collection;
  search: string;
  onShow: (page: Page) => void;
  onSearch: (search: string) => void;
  onKeep: () => void;
}

export function Strip({ page, collection: { waiting, answers }, search, onShow, onSearch, onKeep }: Props) {
  return (
    <div className={styles.strip}>
      <div className={styles.tabs}>
        <Tabs label="Browse" tabs={BROWSING} chosen={page ?? ""} onChoose={onShow} />
        <Tabs<Tab>
          label="Keep in order"
          tabs={[
            { name: "Inbox", badge: waiting.length },
            { name: "Checkup", badge: problemsLeft(answers).length },
          ]}
          chosen={page ?? ""}
          onChoose={onShow}
        />
      </div>
      <div className={styles.tools}>
        {search && page === "Songs" && <TextButton text="Keep as playlist" onPress={onKeep} />}
        <label className={styles.search}>
          <Icon name="search" size={16} />
          <input
            type="search"
            aria-label="Search"
            placeholder="Search, or try genre:rap year:>2017"
            value={search}
            onChange={({ currentTarget }) => onSearch(currentTarget.value)}
          />
        </label>
        {EXTRAS.map(({ page: extra, icon, label, isLast = false }) => (
          <div key={extra} className={page === extra ? styles.open : undefined}>
            <IconButton
              icon={icon}
              label={page === extra ? "Back to the songs" : label}
              isLast={isLast}
              onPress={() => onShow(page === extra ? "Songs" : extra)}
            />
          </div>
        ))}
      </div>
    </div>
  );
}
