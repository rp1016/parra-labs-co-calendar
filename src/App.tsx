import { useEffect, useState } from "react";
import { AboutDialog } from "./components/AboutDialog";
import { AgendaView } from "./components/AgendaView";
import { ConfirmDialog } from "./components/ConfirmDialog";
import { DayView } from "./components/DayView";
import { EventDialog } from "./components/EventDialog";
import { MobileHome } from "./components/MobileHome";
import { MonthView } from "./components/MonthView";
import { isMobile } from "./platform";
import { NotesView } from "./components/NotesView";
import { PrintSheet } from "./components/PrintSheet";
import { PrintWeek } from "./components/PrintWeek";
import { RightRail } from "./components/RightRail";
import { SearchOverlay } from "./components/SearchOverlay";
import { SettingsModal } from "./components/SettingsModal";
import { Sidebar } from "./components/Sidebar";
import { Toasts } from "./components/Toasts";
import { TopBar } from "./components/TopBar";
import { WeekView } from "./components/WeekView";
import { useReminders } from "./hooks/useReminders";
import { useShortcuts } from "./hooks/useShortcuts";
import { useT } from "./i18n";
import { autoBackup } from "./lib/api";
import { buildBackup } from "./lib/exporters";
import { normalizeData } from "./lib/normalize";
import { applyExternalData, flushPendingSave, useAppStore } from "./state/store";
import { isDesktop } from "./lib/api";

let hydrationStarted = false;
let backupStarted = false;

export default function App() {
  const t = useT();
  const ready = useAppStore((state) => state.ready);
  const loadFailed = useAppStore((state) => state.loadFailed);
  const hydrate = useAppStore((state) => state.hydrate);
  const section = useAppStore((state) => state.section);
  const view = useAppStore((state) => state.view);
  const settings = useAppStore((state) => state.data.settings);
  const editor = useAppStore((state) => state.editor);
  const searchOpen = useAppStore((state) => state.searchOpen);
  const settingsOpen = useAppStore((state) => state.settingsOpen);
  const aboutOpen = useAppStore((state) => state.aboutOpen);

  const [systemDark, setSystemDark] = useState(
    () => typeof window !== "undefined" && window.matchMedia("(prefers-color-scheme: dark)").matches,
  );

  useEffect(() => {
    if (hydrationStarted) return;
    hydrationStarted = true;
    void hydrate();
  }, [hydrate]);

  useEffect(() => {
    if (!ready || loadFailed || !settings.autoBackup || backupStarted) return;
    backupStarted = true;
    void autoBackup(buildBackup(useAppStore.getState().data)).catch(() => {
      useAppStore.getState().pushToast(t("toast.autoBackupError"), "error");
    });
  }, [ready, loadFailed, settings.autoBackup, t]);

  // Saves are slightly delayed, so write them as soon as the window is hidden or
  // closed (on a phone the system may end the app without further notice).
  useEffect(() => {
    const flush = () => void flushPendingSave();
    const onVisibility = () => {
      if (document.visibilityState === "hidden") flush();
    };
    document.addEventListener("visibilitychange", onVisibility);
    window.addEventListener("pagehide", flush);
    return () => {
      document.removeEventListener("visibilitychange", onVisibility);
      window.removeEventListener("pagehide", flush);
    };
  }, []);

  useEffect(() => {
    const media = window.matchMedia("(prefers-color-scheme: dark)");
    const onChange = (event: MediaQueryListEvent) => setSystemDark(event.matches);
    media.addEventListener("change", onChange);
    return () => media.removeEventListener("change", onChange);
  }, []);

  const resolvedTheme =
    settings.theme === "auto" ? (systemDark ? "dark" : "light") : settings.theme;

  useEffect(() => {
    const root = document.documentElement;
    root.dataset.theme = resolvedTheme;
    root.dataset.accent = settings.accent;
    root.dataset.ui = settings.miniStyle;
    root.lang = settings.language;
    document.title = "CalendarPRO — by Parrita Labs";
  }, [resolvedTheme, settings.accent, settings.miniStyle, settings.language]);

  // The tray "Quit" asks the UI to save first, then closes the app for good.
  useEffect(() => {
    if (!isDesktop) return;
    let unlisten: (() => void) | undefined;
    let disposed = false;
    void import("@tauri-apps/api/event").then(async ({ listen }) => {
      const stop = await listen("quit-requested", async () => {
        await flushPendingSave();
        const { invoke } = await import("@tauri-apps/api/core");
        await invoke("quit_app");
      });
      if (disposed) stop();
      else unlisten = stop;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  // Quick entries made from the tray mini calendar arrive here.
  useEffect(() => {
    if (!isDesktop) return;
    let unlisten: (() => void) | undefined;
    let disposed = false;
    void import("@tauri-apps/api/event").then(async ({ listen }) => {
      const stop = await listen<string>("data-changed", (event) => {
        try {
          applyExternalData(normalizeData(JSON.parse(event.payload)));
        } catch {
          void hydrate();
        }
      });
      if (disposed) stop();
      else unlisten = stop;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [hydrate]);

  useShortcuts();
  useReminders();

  if (!ready) {
    return (
      <div className="splash">
        <img src="/app-mark.svg" alt="" />
        <span>{t("app.name")}</span>
      </div>
    );
  }

  const noRail = settings.compact || section === "notes";

  const overlays = (
    <>
      {editor.open && (
        <EventDialog key={`${editor.id ?? "new"}-${editor.date}-${editor.time}`} />
      )}
      {searchOpen && <SearchOverlay />}
      {settingsOpen && <SettingsModal />}
      {aboutOpen && <AboutDialog />}
      <ConfirmDialog />

      <Toasts />
    </>
  );

  return (
    <>
      {isMobile ? (
        <>
          <MobileHome />
          {overlays}
        </>
      ) : (
      <div className={`app ${noRail ? "no-rail" : ""}`}>
        <TopBar />
        <Sidebar />

        <main className="main">
          {section === "notes" ? (
            <NotesView />
          ) : view === "month" ? (
            <MonthView />
          ) : view === "week" ? (
            <WeekView />
          ) : view === "day" ? (
            <DayView />
          ) : (
            <AgendaView />
          )}
        </main>

        <RightRail />

        {overlays}
      </div>
      )}

      {loadFailed && (
        <div className="load-error" role="alert">
          <span>{t("loadError.message")}</span>
          <button className="btn" onClick={() => void hydrate()}>
            {t("loadError.retry")}
          </button>
        </div>
      )}

      <PrintSheet />
      <PrintWeek />
    </>
  );
}
