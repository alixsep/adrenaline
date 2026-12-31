interface Outcome {
  title: string;
  artist: string;
  /** What it is saved as. */
  file: string;
}

interface Question {
  title: string;
  artist: string;
  note: string;
  /** What each answer makes of the song. Without an outcome, it is left out. */
  answers: readonly { text: string; outcome?: Outcome }[];
}

export interface Arrival {
  song: string;
  state: Outcome | Question;
}

const dance = {
  title: "Dance No More",
  artist: "Sunday Scaries, Kaleena Zanders · Dance No More",
  file: "Sunday Scaries, Kaleena Zanders - Dance No More.mp3",
};
const danceAsItCame = { title: "Dance No More (+ Kaleena Zanders)", artist: "Sunday Scaries · Dance No More" };
const bass = { title: "BASS DOWN LOW", artist: "Lupage · BASS DOWN LOW", file: "Lupage - BASS DOWN LOW.mp3" };
const bassAsItCame = { title: "BASS DOWN LOW [example.com]", artist: bass.artist };
const ringer = { title: "The Ringer", artist: "Eminem · Kamikaze" };

/** Made up, and in the words of the app. */
export const arrivals: readonly Arrival[] = [
  {
    song: "Dance No More",
    state: {
      ...danceAsItCame,
      note: "Is Kaleena Zanders a guest on this song?",
      answers: [
        {
          text: "No",
          outcome: { ...danceAsItCame, file: "Sunday Scaries - Dance No More (+ Kaleena Zanders).mp3" },
        },
        { text: "Yes", outcome: dance },
      ],
    },
  },
  {
    song: "BASS DOWN LOW",
    state: {
      ...bassAsItCame,
      note: "Keep example.com in the title?",
      answers: [
        { text: "Keep", outcome: { ...bassAsItCame, file: "Lupage - BASS DOWN LOW [example.com].mp3" } },
        { text: "Remove", outcome: bass },
      ],
    },
  },
  {
    song: "The Ringer",
    state: {
      ...ringer,
      note: "You already have this song",
      answers: [
        { text: "Leave out" },
        { text: "Keep both", outcome: { ...ringer, file: "Eminem - The Ringer (2).flac" } },
      ],
    },
  },
  {
    song: "New Gods",
    state: { title: "New Gods", artist: "Grimes · Miss Anthropocene", file: "Grimes - New Gods.flac" },
  },
];
