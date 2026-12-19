// What raptr.dev says, in one place. Change the marketing here, not in the pages.
//
// The home page shows `HOME`. Each other campaign can be shown on the home page
// with ?c=<id> (the site Worker serves its prebuilt copy at /c/<id>/, canonical
// still raptr.dev/), and counts its visits and downloads under that id (see
// src/worker.ts). Keep every line true for the release the site talks about.

export interface Campaign {
  /** Short and stable: it's in links (?c=) and in the counts. */
  id: string;
  /** Who it's for; never shown. */
  audience: string;
  /** The hero heading: the first line, then the line in the accent. */
  headline: [string, string];
  /** Under the heading. `{count}` becomes the rounded size of the library (100+, 150+…). */
  lede: string;
  /** <title> and the social card's title. */
  shareTitle: string;
  /** The meta description and the social card's text. */
  shareDescription: string;
}

export const HOME: Campaign = {
  id: "home",
  audience: "Anyone who wants a game server for friends, and the people who run bigger ones",
  headline: ["Game servers,", "minus the admin work."],
  lede:
    "Pick a game and press Start. Raptr downloads the server and everything it needs, then gives you a console, backups, mods and a way for friends to join. Free and open source, with Minecraft first and {count} games and apps in all.",
  shareTitle: "Raptr: game servers, minus the admin work",
  shareDescription:
    "A free, open-source app for running game servers on your own computer: {count} games and apps, Minecraft first, with backups, mods, schedules and sharing online.",
};

/** For developers, who know the tools this is compared with. */
export const DEVELOPERS: Campaign = {
  id: "t3",
  audience: "Developers who use T3 Code and similar desktop apps",
  headline: ["The T3 Code", "for Minecraft servers."],
  lede:
    "A fast, open-source desktop app instead of a web panel and a pile of config. Your servers run on your machines, and your editor, terminal and AI tools plug straight in.",
  shareTitle: "Raptr: the T3 Code for Minecraft servers",
  shareDescription:
    "A fast, open-source desktop app for game servers. It runs them on your machines, opens them in your editor and terminal, and works with any AI tool.",
};

export const CAMPAIGNS: Campaign[] = [HOME, DEVELOPERS];

/** Campaigns that can stand in for the home page's hero (?c=<id>). */
export const HOME_VARIANTS = CAMPAIGNS.filter((c) => c !== HOME).map((c) => c.id);

export function campaign(id: string | null | undefined): Campaign | undefined {
  return CAMPAIGNS.find((c) => c.id === id);
}

/** `{count}` filled in. */
export function fill(text: string, count: number): string {
  return text.replaceAll("{count}", `${count}+`);
}
