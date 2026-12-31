import { REPOSITORY, SUPPORT } from "../downloads";
import { Icon } from "../widgets/Icon";
import styles from "./Footer.module.css";

const LINKS = [
  { name: "Star it on GitHub", address: REPOSITORY },
  { name: "Support Alixsep", address: SUPPORT },
  { name: "What is new", address: `${REPOSITORY}/releases` },
  { name: "Report a problem", address: `${REPOSITORY}/issues` },
  { name: "Licence", address: `${REPOSITORY}/blob/main/LICENSE` },
  { name: "That was the last track. Play it from the top?", address: "#top" },
];

export function Footer() {
  return (
    <footer className={styles.footer}>
      <Icon name="logo" size={36} />
      <p>The songs and covers shown here belong to their artists.</p>
      <ul>
        {LINKS.map(({ name, address }) => (
          <li key={name}>
            <a href={address}>{name}</a>
          </li>
        ))}
      </ul>
    </footer>
  );
}
