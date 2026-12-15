// Where the header's ? button sends someone: the profile language guide, the
// Discord, or the issue list. Laid out like confirm.ts and converter.ts: when
// to use each one, then the buttons that open it. Closing is the ✕ in the
// corner, as on the banners, so the row holds only the three ways out.

import { iconButton } from "./binding";

export type HelpPage = "guide" | "discord" | "issues";

/**
 * Open the dialog. Resolves with the page picked, or null if it was closed.
 * Opening the page is left to the caller, which shows any error the way the
 * rest of the editor does.
 */
export function chooseHelp(): Promise<HelpPage | null> {
  return new Promise((resolve) => {
    const dialog = document.createElement("dialog");
    dialog.className = "picker confirm help";

    const h2 = document.createElement("h2");
    h2.className = "grow";
    h2.textContent = "Help";
    const head = document.createElement("div");
    head.className = "head";
    head.append(
      h2,
      iconButton("cancel", "✕", "Close", () => finish(null)),
    );
    dialog.append(head);

    const guide = document.createElement("p");
    guide.className = "meta";
    guide.textContent =
      "Language guide: what a setting means. Every test, reading and page setting a profile can use, with examples and a dictionary.";
    const ask = document.createElement("p");
    ask.className = "meta";
    ask.textContent =
      "Ask on Discord: how to do something, trouble setting up, or whether what you see is a bug. Ask in #help.";
    const issues = document.createElement("p");
    issues.className = "meta";
    issues.textContent =
      "Report an issue: a bug you are sure of, a device that is not supported yet, or a feature you would like. Check whether it is already there, then New issue opens a form saying what it needs.";
    dialog.append(guide, ask, issues);

    const discord = document.createElement("button");
    discord.textContent = "Ask on Discord";
    const report = document.createElement("button");
    report.textContent = "Report an issue";
    const language = document.createElement("button");
    language.className = "primary";
    language.textContent = "Language guide";
    const actions = document.createElement("div");
    actions.className = "actions";
    actions.append(report, discord, language);
    dialog.append(actions);

    let done = false;
    const finish = (page: HelpPage | null): void => {
      if (done) return;
      done = true;
      dialog.close();
      dialog.remove();
      resolve(page);
    };
    discord.addEventListener("click", () => finish("discord"));
    report.addEventListener("click", () => finish("issues"));
    language.addEventListener("click", () => finish("guide"));
    dialog.addEventListener("close", () => finish(null));
    // A click on the backdrop lands on the dialog element itself, outside its
    // content box, as in confirm.ts.
    dialog.addEventListener("click", (e) => {
      if (e.target !== dialog) return;
      const r = dialog.getBoundingClientRect();
      const inside =
        e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom;
      if (!inside) finish(null);
    });

    document.body.append(dialog);
    dialog.showModal();
    language.focus();
  });
}
