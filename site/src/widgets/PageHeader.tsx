import type { ReactNode } from "react";

import styles from "./PageHeader.module.css";

interface Props {
  title: string;
  subtitle: string;
  children?: ReactNode;
}

export function PageHeader({ title, subtitle, children }: Props) {
  return (
    <div className={styles.header}>
      <div>
        <p className={styles.title}>{title}</p>
        <p className={styles.subtitle} role="status">
          {subtitle}
        </p>
      </div>
      {children}
    </div>
  );
}
