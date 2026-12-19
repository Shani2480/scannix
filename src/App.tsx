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
      if ((e.target as HTMLElement).closest("input, select, textarea") || s.awaitingFlip !== null || s.addScannerOpen) return;
      if ((e.ctrlKey || e.metaKey) && e.key === "Enter" && e.shiftKey) {
        e.preventDefault();
        void s.previewScan();
      } else if ((e.ctrlKey || e.metaKey) && e.key === "Enter") {
        e.preventDefault();
        void s.scan();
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
        <GroupsSidebar />
        <PageCanvas />
        <Inspector />
      </div>
      <FlipDialog />
      <AddScannerDialog />
      <Toaster position="bottom-right" richColors closeButton theme="system" />
    </div>
  );
}
