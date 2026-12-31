import styles from "./App.module.css";
import { About } from "./page/About";
import { Downloads } from "./page/Downloads";
import { Features } from "./page/Features";
import { Footer } from "./page/Footer";
import { Hero } from "./page/Hero";

export function App() {
  return (
    <>
      <main id="top">
        <Hero />
        <div className={styles.content}>
          <Downloads />
        </div>
        <Features />
      </main>
      <div className={styles.content}>
        <About />
        <Footer />
      </div>
    </>
  );
}
