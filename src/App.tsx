import { useEffect } from "react";
import { Toaster } from "sonner";
import { commands } from "@/lib/bindings";
import { useApp } from "@/store";
import { AddScannerDialog } from "@/components/AddScannerDialog";
import { FlipDialog } from "@/components/FlipDialog";
import { GroupsSidebar } from "@/components/GroupsSidebar";
import { Header } from "@/components/Header";
import { Inspector } from "@/components/Inspector";
import { PageCanvas } from "@/components/PageCanvas";
import { SettingsDialog } from "@/components/SettingsDialog";
import { SetupDialog } from "@/components/SetupDialog";
import { WhatsNewDialog } from "@/components/WhatsNewDialog";
import { ExportDialog } from "@/components/ExportDialog";
import { LibraryView } from "@/components/LibraryView";

/** Applies theme and glass level to <html>. */
function useAppearance() {
  const { theme, glass } = useApp((s) => s.prefs);
  const softwareRendering = useApp((s) => s.softwareRendering);
  useEffect(() => {
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const apply = () => document.documentElement.classList.toggle("dark", theme === "dark" || (theme === "system" && mq.matches));
    apply();
    mq.addEventListener("change", apply);
    return () => mq.removeEventListener("change", apply);
  }, [theme]);
  useEffect(() => {
    const level = glass === "auto" ? (softwareRendering ? "reduced" : null) : glass;
    if (level) document.documentElement.dataset.glass = level;
    else delete document.documentElement.dataset.glass;
  }, [glass, softwareRendering]);
}

/** Keep the chosen scanner's status dot honest (paper jam, offline…) while idle. */
function useStatusPolling() {
  useEffect(() => {
    const id = window.setInterval(() => {
      if (document.visibilityState === "visible") void useApp.getState().pollStatus();
    }, 8000);
    return () => window.clearInterval(id);
  }, []);
}

function useShortcuts() {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const s = useApp.getState();
      const mod = e.ctrlKey || e.metaKey;
      const dialog = s.awaitingFlip !== null || s.addScannerOpen || s.setupOpen || !!s.whatsNewSince || s.exportOpen;
      if (mod && e.key === "," && !s.setupOpen) {
        e.preventDefault();
        if (s.settingsSection) s.closeSettings();
        else s.openSettings();
        return;
      }
      if (mod && e.key.toLowerCase() === "l" && !dialog && !s.settingsSection) {
        e.preventDefault();
        s.setLibraryOpen(!s.libraryOpen);
        return;
      }
      if ((e.target as HTMLElement).closest("input, select, textarea, [role=dialog], [role=menu]") || dialog || s.settingsSection || s.libraryOpen) return;
      const key = e.key.toLowerCase();
      if (mod && key === "z" && !e.shiftKey) {
        e.preventDefault();
        void s.undo();
      } else if (mod && (key === "y" || (key === "z" && e.shiftKey))) {
        e.preventDefault();
        void s.redo();
      } else if (!mod && !e.altKey && key === "r" && s.selectedPage) {
        e.preventDefault();
        void s.rotate(e.shiftKey ? -1 : 1);
      } else if (e.altKey && !mod && (e.key === "ArrowLeft" || e.key === "ArrowUp")) {
        e.preventDefault();
        void s.movePageBy(-1);
      } else if (e.altKey && !mod && (e.key === "ArrowRight" || e.key === "ArrowDown")) {
        e.preventDefault();
        void s.movePageBy(1);
      } else if ((e.ctrlKey || e.metaKey) && e.key === "Enter" && e.shiftKey) {
        e.preventDefault();
        void s.previewScan();
      } else if ((e.ctrlKey || e.metaKey) && e.key === "Enter") {
        e.preventDefault();
        void s.scan();
      } else if (mod && key === "e") {
        e.preventDefault();
        if (e.shiftKey) void s.quickExport();
        else s.setExportOpen(true);
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "g") {
        e.preventDefault();
        void s.edit(() => commands.createGroup(null));
      } else if (e.key === "Escape" && s.progress) {
        s.cancel();
      } else if (e.key === "Escape" && s.previewOpen) {
        s.closePreview();
      } else if (!e.ctrlKey && !e.metaKey && !e.altKey && (e.key === "ArrowRight" || e.key === "ArrowDown" || e.key === "PageDown")) {
        e.preventDefault();
        s.stepPage(1);
      } else if (!e.ctrlKey && !e.metaKey && !e.altKey && (e.key === "ArrowLeft" || e.key === "ArrowUp" || e.key === "PageUp")) {
        e.preventDefault();
        s.stepPage(-1);
      } else if ((e.key === "Delete" || e.key === "Backspace") && s.selectedPage && !s.progress) {
        e.preventDefault();
        void s.deletePage(s.selectedPage);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}

export default function App() {
  const init = useApp((s) => s.init);
  const theme = useApp((s) => s.prefs.theme);
  const libraryOpen = useApp((s) => s.libraryOpen);
  useEffect(() => {
    void init();
  }, [init]);
  useAppearance();
  useShortcuts();
  useStatusPolling();

  return (
    <div className="ambient flex h-full flex-col text-foreground">
      <Header />
      <div className="flex min-h-0 flex-1 gap-2 p-2">
        {libraryOpen ? (
          <LibraryView />
        ) : (
          <>
            <GroupsSidebar />
            <PageCanvas />
            <Inspector />
          </>
        )}
      </div>
      <FlipDialog />
      <SetupDialog />
      <SettingsDialog />
      <WhatsNewDialog />
      <ExportDialog />
      <AddScannerDialog />
      <Toaster position="bottom-right" richColors closeButton theme={theme} offset={{ bottom: 76, right: 16 }} />
    </div>
  );
}
