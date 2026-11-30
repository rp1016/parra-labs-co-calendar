import { useEffect } from "react";
import { useAppStore } from "../state/store";
import { useConfirmStore } from "../state/confirm";

/** Closes the dialog on top. Returns false when nothing is open. */
function closeTop(): boolean {
  const confirm = useConfirmStore.getState();
  if (confirm.request) {
    confirm.settle(false);
    return true;
  }
  const app = useAppStore.getState();
  if (app.editor.open) app.closeEditor();
  else if (app.searchOpen) app.setSearchOpen(false);
  else if (app.aboutOpen) app.setAboutOpen(false);
  else if (app.settingsOpen) app.setSettingsOpen(false);
  else return false;
  return true;
}

function anythingOpen(): boolean {
  const app = useAppStore.getState();
  return Boolean(
    useConfirmStore.getState().request ||
      app.editor.open ||
      app.searchOpen ||
      app.aboutOpen ||
      app.settingsOpen,
  );
}

/** Android "Back": while a dialog is open there is one extra history entry, so
 *  Back closes the dialog; with nothing open it leaves the app as usual. */
export function useBackToClose(): void {
  const dialogOpen = useAppStore(
    (state) => state.editor.open || state.searchOpen || state.aboutOpen || state.settingsOpen,
  );
  const confirmOpen = useConfirmStore((state) => Boolean(state.request));
  const open = dialogOpen || confirmOpen;

  useEffect(() => {
    if (open && !window.history.state?.overlay) {
      window.history.pushState({ overlay: true }, "");
    } else if (!open && window.history.state?.overlay) {
      window.history.back(); // closed from the screen: drop the extra entry
    }
  }, [open]);

  useEffect(() => {
    const onPop = () => {
      if (closeTop() && anythingOpen()) window.history.pushState({ overlay: true }, "");
    };
    window.addEventListener("popstate", onPop);
    return () => window.removeEventListener("popstate", onPop);
  }, []);
}
