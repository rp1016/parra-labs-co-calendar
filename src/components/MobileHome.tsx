import { Plus, Search, Settings } from "lucide-react";
import { useT } from "../i18n";
import { useBackToClose } from "../hooks/useBackToClose";
import { useAppStore } from "../state/store";
import { MiniCalendar } from "./MiniCalendar";

/** Phone home screen: the mini calendar, with its themes, on the live data. */
export function MobileHome() {
  const t = useT();
  const data = useAppStore((state) => state.data);
  const selectedDay = useAppStore((state) => state.selectedDay);
  const selectDay = useAppStore((state) => state.selectDay);
  const saveEvent = useAppStore((state) => state.saveEvent);
  const toggleEventDone = useAppStore((state) => state.toggleEventDone);
  const openEditor = useAppStore((state) => state.openEditor);
  const setSearchOpen = useAppStore((state) => state.setSearchOpen);
  const setSettingsOpen = useAppStore((state) => state.setSettingsOpen);

  useBackToClose();

  return (
    <MiniCalendar
      host={{
        data,
        selectedDay,
        selectDay,
        addEvent: saveEvent,
        toggleDone: toggleEventDone,
        openItem: (id, date) => openEditor({ id, date }),
        footer: (
          <nav className="mobile-bar">
            <button type="button" className="btn" onClick={() => setSettingsOpen(true)}>
              <Settings size={20} />
              <span>{t("nav.settings")}</span>
            </button>
            <button type="button" className="btn" onClick={() => setSearchOpen(true)}>
              <Search size={20} />
              <span>{t("nav.search")}</span>
            </button>
            <button type="button" className="btn mobile-new" onClick={() => openEditor({ date: selectedDay })}>
              <Plus size={20} />
              <span>{t("mobile.new")}</span>
            </button>
          </nav>
        ),
      }}
    />
  );
}
