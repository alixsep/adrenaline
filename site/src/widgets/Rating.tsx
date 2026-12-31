import { Icon } from "./Icon";
import styles from "./Rating.module.css";

const STARS = [1, 2, 3, 4, 5];

interface Props {
  label: string;
  stars: number;
  onRate: (stars: number) => void;
}

export function Rating({ label, stars, onRate }: Props) {
  return (
    <div className={styles.rating} role="group" aria-label={label}>
      {STARS.map((star) => (
        <button
          key={star}
          type="button"
          className={star <= stars ? styles.lit : styles.unlit}
          aria-label={star === 1 ? "1 star" : `${star} stars`}
          aria-pressed={star === stars}
          onClick={() => onRate(star === stars ? 0 : star)}
        >
          <Icon name="star" size={16} />
        </button>
      ))}
    </div>
  );
}
