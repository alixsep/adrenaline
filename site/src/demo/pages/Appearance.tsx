import { swatches } from "../../from-app/app";
import { usePlayback, usePlayer } from "../../player/Stage";
import styles from "./Appearance.module.css";
import { Choice } from "../../widgets/Choice";
import { PageHeader } from "../../widgets/PageHeader";

const FROM_COVER = "From the cover";

export function Appearance() {
  const player = usePlayer();
  const { tint } = usePlayback();
  return (
    <div>
      <PageHeader title="Appearance" subtitle="Make it yours." />
      <div className={styles.setting}>
        <p>Colour</p>
        <Choice
          label="Colour"
          options={[FROM_COVER]}
          chosen={tint ? undefined : FROM_COVER}
          onChoose={() => player.paintIn(undefined)}
        />
        {swatches.map((colour, index) => (
          <button
            key={colour}
            type="button"
            className={styles.swatch}
            style={{ background: colour }}
            aria-label={`Colour ${index + 1}`}
            aria-pressed={colour === tint}
            onClick={() => player.paintIn(colour)}
          />
        ))}
      </div>
      <p className={styles.rest}>The real one has seven more pages of this. You will not need most of them.</p>
    </div>
  );
}
