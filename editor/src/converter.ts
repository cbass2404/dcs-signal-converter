// Managing the converter daemon, from a dialog the Profiles page opens.
//
// Deliberately behind one neutral button rather than offered as a bare
// "Restart". Nothing here is needed to edit a profile, and a restart drops the
// panels for a moment, so the reasons to press it are listed before the buttons
// that do it. Laid out like confirm.ts, which is the same shape of thing.

import { converterKill, converterRestart, converterState, converterStop } from "./api";

/** Why someone would actually need this, in the order they come up. */
const REASONS = [
  "The converter stopped while DCS stayed running. The DCS hook starts one when a mission begins and never learns that it has gone, so it will not come back until DCS is restarted.",
  "A panel was plugged in after it started. Devices are found once, at startup.",
  "DCS-BIOS was updated and the signal catalogue was rebuilt underneath it.",
];

/**
 * Open the dialog. Resolves once it is closed, with the line to show in a
 * banner, or null if nothing was done.
 *
 * The state is read when it opens rather than held, because the hook or a
 * mission start can change it at any moment and a stale "running" would send
 * someone to Kill something that is already gone.
 */
export function manageConverter(): Promise<string | null> {
  return new Promise((resolve) => {
    const dialog = document.createElement("dialog");
    dialog.className = "picker confirm converter";

    const h2 = document.createElement("h2");
    h2.textContent = "Manage Converter";
    dialog.append(h2);

    const state = document.createElement("p");
    state.className = "meta";
    state.textContent = "Checking...";
    dialog.append(state);

    const lead = document.createElement("p");
    lead.className = "meta";
    lead.textContent =
      "Saving a profile does not need this: a running converter picks up a saved profile within about a second. Restart it when one of these is true.";
    dialog.append(lead);

    const why = document.createElement("ul");
    why.className = "meta reasons";
    for (const reason of REASONS) {
      const li = document.createElement("li");
      li.textContent = reason;
      why.append(li);
    }
    dialog.append(why);

    const danger = document.createElement("p");
    danger.className = "meta";
    danger.textContent =
      "Stop asks it to finish and waits while it turns off every lamp it lit and every grip motor. Kill ends it without asking, and is offered only once a stop has failed: a killed process runs none of its shutdown, so lamps stay lit and a motor that was running keeps running. Start it again and stop it to clear them.";
    dialog.append(danger);

    const cancel = document.createElement("button");
    cancel.textContent = "Cancel";
    const kill = document.createElement("button");
    kill.className = "danger";
    kill.textContent = "Kill";
    const stop = document.createElement("button");
    stop.textContent = "Stop";
    const restart = document.createElement("button");
    restart.className = "primary";
    restart.textContent = "Restart";

    // Kill is pushed to the far left by the stylesheet, away from Restart. It
    // is the one button here that cannot be undone and cannot clear the panels.
    const actions = document.createElement("div");
    actions.className = "actions";
    actions.append(kill, cancel, stop, restart);
    dialog.append(actions);

    // Kill waits for a stop that failed: the last resort, never the first.
    let running = false;
    let stopFailed = false;
    const buttons = [cancel, kill, stop, restart];

    let done = false;
    const finish = (text: string | null): void => {
      if (done) return;
      done = true;
      dialog.close();
      dialog.remove();
      resolve(text);
    };

    // Every action takes a moment: a stop waits for the daemon to clear every
    // lamp it lit. Disabling the row says so and stops a second press landing
    // on a half-finished one.
    const working = (text: string): void => {
      state.textContent = text;
      for (const b of buttons) b.disabled = true;
    };
    // Only a stop that timed out leaves Kill to offer; Restart stops first,
    // so its failure counts too.
    let canStart = false;
    const failed = (e: unknown): void => {
      state.textContent = e instanceof Error ? e.message : String(e);
      state.classList.add("bad");
      stopFailed = true;
      cancel.disabled = false;
      stop.disabled = !running;
      kill.disabled = !running;
      restart.disabled = !canStart;
    };

    kill.disabled = true;
    void converterState().then(
      (s) => {
        running = s.running;
        state.textContent = s.running
          ? `Running${s.pid === null ? "" : `, process ${s.pid}`}.`
          : "Not running.";
        // Nothing to stop or end, and nothing to start from a checkout with
        // no daemon built beside the editor.
        stop.disabled = !s.running;
        kill.disabled = !(s.running && stopFailed);
        canStart = s.can_start;
        restart.disabled = !s.can_start;
        if (!s.can_start) {
          state.textContent +=
            " No daemon is installed beside the editor, so there is none to start.";
        }
      },
      () => {
        state.textContent = "Could not tell whether it is running.";
      },
    );

    cancel.addEventListener("click", () => finish(null));
    restart.addEventListener("click", () => {
      working("Stopping and starting...");
      void converterRestart().then(finish, failed);
    });
    stop.addEventListener("click", () => {
      working("Stopping and clearing the panels...");
      void converterStop().then(finish, failed);
    });
    kill.addEventListener("click", () => {
      working("Ending it...");
      void converterKill().then(finish, failed);
    });

    dialog.addEventListener("close", () => finish(null));
    // A click on the backdrop lands on the dialog element itself, outside its
    // content box. Anywhere inside the box is a click on a child.
    dialog.addEventListener("click", (e) => {
      if (e.target !== dialog) return;
      const r = dialog.getBoundingClientRect();
      const inside =
        e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom;
      if (!inside) finish(null);
    });

    document.body.append(dialog);
    dialog.showModal();
    cancel.focus();
  });
}
