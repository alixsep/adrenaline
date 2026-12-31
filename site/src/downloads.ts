import {
  siAppimage,
  siArchlinux,
  siDebian,
  siFedora,
  siLinux,
  siLinuxmint,
  siManjaro,
  siOpensuse,
  siUbuntu,
  type SimpleIcon,
} from "simple-icons";
import { useSyncExternalStore } from "react";

import release from "./content/release.json";

export const REPOSITORY = "https://github.com/alixsep/adrenaline";
export const SUPPORT = "https://alixsep.com";
export const VERSION = release.version;

export type System = "Windows" | "Linux";
export type Processor = "Intel and AMD" | "ARM";
export const PROCESSORS: readonly Processor[] = ["Intel and AMD", "ARM"];

export interface Download {
  system: System;
  /** Everything it is made for, each with its own icon. */
  names: readonly (string | SimpleIcon)[];
  note: string;
  ending: string;
}

const mint: SimpleIcon = { ...siLinuxmint, title: "Mint" };
const arch: SimpleIcon = { ...siArchlinux, title: "Arch" };

export const downloads: readonly [Download, ...Download[]] = [
  { system: "Windows", names: ["Installer"], note: "Adds it to the Start menu", ending: "setup.exe" },
  { system: "Windows", names: ["Portable"], note: "Runs from any folder", ending: "portable.zip" },
  { system: "Linux", names: [siDebian, siUbuntu, mint], note: ".deb", ending: ".deb" },
  { system: "Linux", names: [siFedora, siOpensuse], note: ".rpm", ending: ".rpm" },
  { system: "Linux", names: [arch, siManjaro], note: ".pkg.tar.zst", ending: ".pkg.tar.zst" },
  { system: "Linux", names: [siAppimage], note: "Runs on any of them", ending: ".AppImage" },
  { system: "Linux", names: [{ ...siLinux, title: "Any other" }], note: ".tar.gz", ending: ".tar.gz" },
];

const FOR_EVERYONE: Record<System, string> = { Windows: "setup.exe", Linux: ".AppImage" };

export function fileOf({ system, ending }: Download, processor: Processor): string {
  const isArm = processor === "ARM";
  return system === "Windows"
    ? `adrenaline-${VERSION}-windows-${isArm ? "arm64" : "x64"}-${ending}`
    : `adrenaline-${VERSION}-linux-${isArm ? "aarch64" : "x86_64"}${ending}`;
}

export function addressOf(file: string): string {
  return `${REPOSITORY}/releases/latest/download/${file}`;
}

/** Nothing for files that are not released yet. */
export function sizeOf(file: string): string | undefined {
  const bytes = (release.sizes as Record<string, number>)[file];
  return bytes === undefined ? undefined : `${(bytes / 1_000_000).toFixed(1)} MB`;
}

export function bestFor(system: System): Download {
  const best = downloads.find((file) => file.system === system && file.ending === FOR_EVERYONE[system]);
  return best ?? downloads[0];
}

function systemHere(): System | undefined {
  const { userAgent } = navigator;
  if (/Android|iPhone|iPad|CrOS/.test(userAgent)) {
    return undefined;
  }
  return userAgent.includes("Windows") ? "Windows" : userAgent.includes("Linux") ? "Linux" : undefined;
}

export function useSystem(): System | undefined {
  return useSyncExternalStore(
    () => () => {},
    systemHere,
    () => undefined,
  );
}
