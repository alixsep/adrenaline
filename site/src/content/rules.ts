import type { IconName } from "../widgets/Icon";

export type RuleName = "cover" | "spelling" | "once" | "name" | "guests" | "adverts";
export type Answers = Partial<Record<RuleName, "fixed" | "ignored">>;

export interface Rule {
  name: RuleName;
  icon: IconName;
  title: string;
  wrong: string;
  right: string;
  /** The song that breaks it. All of this is made up, and in the words of the app. */
  problem: { title: string; about: string; message: string; detail: string; fix: string; isAutomatic: boolean };
}

export const rules: readonly Rule[] = [
  {
    name: "name",
    icon: "file",
    title: "Named properly",
    wrong: "rice balls (1).mp3",
    right: "Pink Guy - Rice Balls.mp3",
    problem: {
      title: "Rice Balls",
      about: "Pink Guy",
      message: "The filename does not match the tags",
      detail: "Suggested: Pink Guy - Rice Balls.mp3",
      fix: "Fix",
      isAutomatic: true,
    },
  },
  {
    name: "guests",
    icon: "person",
    title: "Guests are artists",
    wrong: "P.A.T. (feat. PlayThatBoiZay)",
    right: "P.A.T., by both of them",
    problem: {
      title: "P.A.T. (feat. PlayThatBoiZay)",
      about: "Denzel Curry",
      message: "Guests belong to the artists, not in the title",
      detail: "Suggested: P.A.T. by Denzel Curry · PlayThatBoiZay",
      fix: "Fix",
      isAutomatic: true,
    },
  },
  {
    name: "spelling",
    icon: "letters",
    title: "One spelling",
    wrong: "pink season",
    right: "Pink Season",
    problem: {
      title: "Pink Season",
      about: "Album, written 2 ways",
      message: "Pink Season or pink season?",
      detail: "Suggested: Pink Season",
      fix: "Fix",
      isAutomatic: true,
    },
  },
  {
    name: "adverts",
    icon: "broom",
    title: "No adverts",
    wrong: "Get it on example.com",
    right: "Only what is yours",
    problem: {
      title: "The Streets",
      about: "MPH",
      message: "Keep example.com in the comment?",
      detail: "MPH - The Streets.mp3",
      fix: "Remove",
      isAutomatic: true,
    },
  },
  {
    name: "cover",
    icon: "record",
    title: "Always a cover",
    wrong: "No cover art",
    right: "The one it came with",
    problem: {
      title: "The Ringer",
      about: "Eminem",
      message: "There is no cover art",
      detail: "Eminem - The Ringer.flac",
      fix: "Add cover",
      isAutomatic: true,
    },
  },
  {
    name: "once",
    icon: "duplicate",
    title: "Every song once",
    wrong: "The Streets (2).mp3",
    right: "The Streets.mp3",
    problem: {
      title: "The Streets",
      about: "MPH",
      message: "You already have this song",
      detail: "MPH - The Streets (2).mp3",
      fix: "Delete song",
      isAutomatic: false,
    },
  },
];

interface StoredFile {
  name: string;
  /** What the answer to a rule makes of it. */
  fix?: { rule: RuleName; name: string | undefined };
}

const FILES: readonly StoredFile[] = [
  { name: "Alixsep - Utmost Savage Mode, Pt.2.mp3" },
  { name: "Eminem - The Ringer.flac" },
  { name: "MPH - The Streets.mp3" },
  { name: "MPH - The Streets (2).mp3", fix: { rule: "once", name: undefined } },
  { name: "rice balls (1).mp3", fix: { rule: "name", name: "Pink Guy - Rice Balls.mp3" } },
  {
    name: "Denzel Curry - P.A.T. (feat. PlayThatBoiZay).flac",
    fix: { rule: "guests", name: "Denzel Curry, PlayThatBoiZay - P.A.T..flac" },
  },
];

export function filesAfter(answers: Answers): readonly { text: string; isNew: boolean }[] {
  return FILES.flatMap(({ name, fix }) => {
    const isFixed = fix !== undefined && answers[fix.rule] === "fixed";
    const text = isFixed ? fix.name : name;
    return text === undefined ? [] : { text, isNew: isFixed };
  });
}
