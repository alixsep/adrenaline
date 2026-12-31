import { indexOf, songAt } from "../../player/songs";
import type { Arrival } from "../../content/arrivals";
import type { Collection } from "../state/collection";
import { Empty } from "../../widgets/Empty";
import styles from "./Inbox.module.css";
import { PageHeader } from "../../widgets/PageHeader";
import { TextButton } from "../../widgets/TextButton";

const isReady = ({ state }: Arrival) => "file" in state;

function summaryOf(ready: number, waiting: number): string {
  if (waiting === 0) {
    return ready === 0 ? "New songs are checked here before they join your library." : "Everything is ready.";
  }
  return `${ready} ready, ${waiting} ${waiting === 1 ? "needs" : "need"} you.`;
}

interface RowProps {
  arrival: Arrival;
  onAnswer: (answered: Arrival | undefined) => void;
}

function Row({ arrival: { song, state }, onAnswer }: RowProps) {
  return (
    <li className={styles.row}>
      <img src={songAt(indexOf(song)).cover} width={52} height={52} alt="" loading="lazy" />
      <p>
        {state.title}
        <small>{state.artist}</small>
      </p>
      <p className={"file" in state ? styles.saved : styles.note}>
        {"file" in state ? `Saved as ${state.file}` : state.note}
      </p>
      {"answers" in state && (
        <div className={styles.answers}>
          {state.answers.map(({ text, outcome }) => (
            <TextButton key={text} text={text} onPress={() => onAnswer(outcome && { song, state: outcome })} />
          ))}
        </div>
      )}
    </li>
  );
}

export function Inbox({ collection: { waiting, wait, add, refillInbox } }: { collection: Collection }) {
  const ready = waiting.filter(isReady);
  const doubtful = waiting.filter((arrival) => !isReady(arrival));
  const answer = (asked: Arrival, answered: Arrival | undefined) =>
    wait(waiting.flatMap((arrival) => (arrival === asked ? (answered ?? []) : arrival)));
  const addReady = () => {
    add(ready.flatMap(({ state }) => ("file" in state ? state.file : [])));
    wait(doubtful);
  };
  return (
    <div className={styles.inbox}>
      <PageHeader title="Inbox" subtitle={summaryOf(ready.length, doubtful.length)}>
        {ready.length > 0 && (
          <TextButton
            text={`Add ${ready.length} ${ready.length === 1 ? "song" : "songs"} to library`}
            look="primary"
            onPress={addReady}
          />
        )}
      </PageHeader>
      {[
        { name: "Needs you", members: doubtful },
        { name: "Ready", members: ready },
      ].map(
        ({ name, members }) =>
          members.length > 0 && (
            <section key={name} aria-label={name}>
              <p className={members === ready ? styles.ready : styles.doubtful}>{name}</p>
              <ul>
                {members.map((arrival) => (
                  <Row key={arrival.song} arrival={arrival} onAnswer={(answered) => answer(arrival, answered)} />
                ))}
              </ul>
            </section>
          ),
      )}
      {waiting.length === 0 && <Empty text="Nothing new" onStartOver={refillInbox} />}
    </div>
  );
}
