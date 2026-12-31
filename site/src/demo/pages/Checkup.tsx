import { type Collection, problemsLeft } from "../state/collection";
import { Empty } from "../../widgets/Empty";
import { PageHeader } from "../../widgets/PageHeader";
import styles from "./Checkup.module.css";
import type { Answers, Rule } from "../../content/rules";
import { TextButton } from "../../widgets/TextButton";

const fixed = (rules: readonly Rule[]): Answers => Object.fromEntries(rules.map(({ name }) => [name, "fixed"]));

export function Checkup({ collection: { answers, answer } }: { collection: Collection }) {
  const left = problemsLeft(answers);
  const fixable = left.filter(({ problem }) => problem.isAutomatic);
  const startOver = () => answer({});
  return (
    <div className={styles.checkup}>
      <PageHeader title="Checkup" subtitle={left.length === 0 ? "Nothing to review" : `${left.length} to review`}>
        {left.length > 0 && Object.keys(answers).length > 0 && (
          <TextButton text="Undo" look="quiet" onPress={startOver} />
        )}
        {fixable.length > 0 && (
          <TextButton
            text={`Fix ${fixable.length} automatically`}
            look="primary"
            onPress={() => answer({ ...answers, ...fixed(fixable) })}
          />
        )}
      </PageHeader>
      <ul>
        {left.map(({ name, problem: { title, about, message, detail, fix } }) => (
          <li key={name} className={styles.row}>
            <p>
              {title}
              <small>{about}</small>
            </p>
            <p>
              {message}
              <small>{detail}</small>
            </p>
            <div className={styles.answers}>
              <TextButton text="Ignore" look="quiet" onPress={() => answer({ ...answers, [name]: "ignored" })} />
              <TextButton text={fix} onPress={() => answer({ ...answers, [name]: "fixed" })} />
            </div>
          </li>
        ))}
      </ul>
      {left.length === 0 && <Empty text="Everything is in order" onStartOver={startOver} />}
    </div>
  );
}
