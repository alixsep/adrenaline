import benchmarks from "../content/benchmarks.json";
import { SUPPORT } from "../downloads";
import styles from "./About.module.css";

const BELIEFS = [
  {
    title: "Your music is yours",
    text: "Songs stay ordinary files in ordinary folders. Leave whenever you like, and everything comes with you.",
  },
  {
    title: "Order is a kindness",
    text: "One spelling, one cover, one copy. A collection you can trust is one you listen to more.",
  },
  {
    title: "Ask first",
    text: "No file is renamed, retagged or deleted until you say so. Change your mind within 30 days, 3,000 days or whenever: you decide how long undo is kept.",
  },
  {
    title: "Get out of the way",
    text: `A window after ${benchmarks.start.adrenaline} ms, and next to nothing used while it rests. The music is what you came for.`,
  },
];

export function About() {
  return (
    <section className={styles.about} aria-label="About">
      <h2>About</h2>
      <div className={styles.story}>
        <p>
          Streaming made it easy to hear everything and hard to keep anything. Adrenaline is for the people who still
          keep it: files with names, covers that match, albums in the right order.
        </p>
        <p>
          It began as a Rust port of <a href="https://github.com/digimezzo/dopamine">Dopamine</a> by Digimezzo, and kept
          going until I thought it could and should be more than that. Made by <a href={SUPPORT}>Alixsep</a> (me). I made the angry song at
          the top too, so I hope you love both, or you have horrible taste in both music and software.
        </p>
        <p>
          Adrenaline is free to use and open source, under the AGPL-3.0 licence. If you love it, you can{" "}
          <a href={SUPPORT}>support me</a>.
        </p>
      </div>
      <ul className={styles.beliefs}>
        {BELIEFS.map(({ title, text }) => (
          <li key={title}>
            <h3>{title}</h3>
            <p>{text}</p>
          </li>
        ))}
      </ul>
    </section>
  );
}
