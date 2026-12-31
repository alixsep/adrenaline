import { useState } from "react";

import { type Arrival, arrivals } from "../../content/arrivals";
import { type Answers, rules } from "../../content/rules";

export interface Collection {
  waiting: readonly Arrival[];
  answers: Answers;
  /** The files that came out of the inbox. */
  added: readonly string[];
  wait: (waiting: readonly Arrival[]) => void;
  answer: (answers: Answers) => void;
  add: (files: readonly string[]) => void;
  refillInbox: () => void;
}

/** What Inbox and Checkup know, so that it outlives a look at another page. */
export function useCollection(): Collection {
  const [waiting, wait] = useState(arrivals);
  const [answers, answer] = useState<Answers>({});
  const [added, setAdded] = useState<readonly string[]>([]);
  return {
    waiting,
    answers,
    added,
    wait,
    answer,
    add: (files) => setAdded([...added, ...files]),
    refillInbox: () => {
      wait(arrivals);
      setAdded([]);
    },
  };
}

export const problemsLeft = (answers: Answers) => rules.filter(({ name }) => !answers[name]);
