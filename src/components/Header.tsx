import { useState } from "react";
import { Bookmark, BookmarkPlus, Check, ChevronDown, FileDown, Library, Loader2, Monitor, Moon, Palette, Plus, Redo2, RefreshCw, Settings, Sun, Undo2, X } from "lucide-react";
import type { ScannerInfo, ScannerStatus, WorkflowPreset } from "@/lib/bindings";
import { releaseNotes } from "@/lib/releaseNotes";
import { cn, plural } from "@/lib/utils";
import { presetMatches, useApp, type Glass, type Theme } from "@/store";
import { useHint } from "./Hint";
import { LogoMark } from "./LogoMark";
import { Popover } from "./Popover";
import { SegTrack } from "./controls";

const STATUS: Record<ScannerStatus, { tone: string; label: string }> = {
  idle: { tone: "bg-emerald-500", label: "Ready" },
  processing: { tone: "bg-amber-500", label: "Busy" },
  paperJam: { tone: "bg-red-500", label: "Paper jam" },
  coverOpen: { tone: "bg-amber-500", label: "Cover open" },
  feederEmpty: { tone: "bg-amber-500", label: "Feeder empty" },
  offline: { tone: "bg-red-500", label: "Offline" },
  unknown: { tone: "bg-muted-foreground", label: "Unknown" },
};

function StatusDot({ status, busy }: { status: ScannerStatus; busy?: boolean }) {
  const s = busy ? STATUS.processing : STATUS[status];
  return (
    <span className="relative flex size-2">
      {busy && <span className={cn("absolute inline-flex size-full animate-ping rounded-full opacity-60", s.tone)} />}
      <span className={cn("relative inline-flex size-2 rounded-full", s.tone)} />
    </span>
  );
}

function TransportBadge({ s }: { s: ScannerInfo }) {
  const label = s.transport === "mock" ? "Virtual" : s.transport === "escl" ? (s.address?.startsWith("USB") ? "USB" : "Network") : s.transport.toUpperCase();
  return <span className="rounded-[4px] bg-foreground/[.07] px-1.5 py-px font-mono text-[10px] text-muted-foreground">{label}</span>;
}

function ScannerRow({ s, current, saved, onPick, onForget }: { s: ScannerInfo; current: boolean; saved: boolean; onPick: () => void; onForget: () => void }) {
  const twin = useApp((st) => (s.duplicateOf ? st.scanners.find((x) => x.id === s.duplicateOf)?.name : undefined));
  const sub = s.duplicateOf ? `Same scanner as ${twin ?? "another entry"}` : [s.transport === "sane" ? s.address : s.model || s.address, STATUS[s.status].label].filter(Boolean).join(" · ");
  return (
    <div className="group/row relative flex items-center">
      <button type="button" role="menuitemradio" aria-checked={current} className="menu-item h-auto flex-1 py-1.5" onClick={onPick}>
        <StatusDot status={s.status} />
        <span className="grid min-w-0 flex-1 text-left">
          <span className="truncate">{s.name}</span>
          <span className="truncate text-[11px] text-muted-foreground">{sub}</span>
        </span>
        <TransportBadge s={s} />
        <Check className={cn("!size-3.5", current ? "!text-signal" : "invisible")} />
        {/* Room for the Forget button, which sits outside this menu item. */}
        {saved && <span className="w-6 shrink-0" aria-hidden />}
      </button>
      {saved && (
        <button
          type="button"
          aria-label={`Forget ${s.name}`}
          title="Forget this scanner"
          onClick={onForget}
          className="absolute right-1 grid size-6 place-items-center rounded-[5px] text-muted-foreground/60 transition-colors hover:bg-destructive/10 hover:text-destructive focus-visible:text-destructive"
        >
          <X className="size-3.5" />
        </button>
      )}
    </div>
  );
}

function ScannerPill() {
  const { scanners, prefs, selectScanner, progress, discovering, refreshScanners, setAddScannerOpen, saved, removeScanner, saneNote } = useApp();
  const savedIds = saved.map((x) => x.id);
  const current = scanners.find((s) => s.id === prefs.scannerId);
  const real = scanners.filter((s) => s.transport !== "mock" && !s.duplicateOf);
  const twins = scanners.filter((s) => s.duplicateOf);
  const virtual = scanners.filter((s) => s.transport === "mock");
  // Worth pointing out when the search found nothing real.
  const hint = useHint("add-by-address", "bottom", !discovering && real.length === 0 && scanners.length > 0);
  return (
    <>
    {hint.bubble}
    <span className="sr-only" aria-live="polite">
      {discovering ? "Searching for scanners" : `${plural(real.length, "scanner")} found`}
    </span>
    <Popover
      label="Choose scanner"
      className="w-[340px]"
      trigger={(open) => (
        <button
          ref={hint.ref}
          type="button"
          aria-haspopup="menu"
          aria-expanded={open}
          aria-label={current ? `Scanner: ${current.name}, ${progress ? "scanning" : STATUS[current.status].label}. Choose scanner` : "Choose scanner"}
          title={progress ? "You can switch scanners when this scan is done" : undefined}
          className={cn("capsule gap-2 px-3 text-[13px] transition-colors hover:bg-signal-soft", open && "bg-signal-soft")}
          disabled={!!progress}
        >
          {current ? (
            <>
              <StatusDot status={current.status} busy={!!progress} />
              <span className="max-w-[220px] truncate">{current.name}</span>
              <TransportBadge s={current} />
            </>
          ) : discovering ? (
            <>
              <Loader2 className="size-3.5 animate-spin text-muted-foreground" />
              <span className="text-muted-foreground">Looking for scanners…</span>
            </>
          ) : (
            <span className="text-muted-foreground">No scanner found</span>
          )}
          <ChevronDown className="size-3.5 text-muted-foreground" />
        </button>
      )}
    >
      {(close) => {
        const row = (s: ScannerInfo) => (
          <ScannerRow
            key={s.id}
            s={s}
            current={s.id === prefs.scannerId}
            saved={savedIds.includes(s.id)}
            onPick={() => {
              void selectScanner(s.id);
              close();
            }}
            onForget={() => void removeScanner(s.id)}
          />
        );
        return (
          <>
            <div className="menu-label flex items-center">
              Scanners
              {discovering && <Loader2 className="ml-auto size-3 animate-spin" aria-label="Searching" />}
            </div>
            {real.length ? (
              real.map(row)
            ) : (
              <p className="px-2 py-1.5 text-[12px] leading-snug text-muted-foreground">
                {discovering ? "Searching your network and USB…" : "No network or USB scanner found. Check it's switched on and on the same network, or add it by address."}
              </p>
            )}
            {twins.length > 0 && (
              <>
                <div className="menu-label mt-1">Same scanner, other connection</div>
                {twins.map(row)}
              </>
            )}
            {virtual.length > 0 && (
              <>
                <div className="menu-label mt-1">Try without a scanner</div>
                {virtual.map(row)}
              </>
            )}
            <div className="menu-sep" />
            <button type="button" role="menuitem" className="menu-item" disabled={discovering} onClick={() => void refreshScanners()}>
              <RefreshCw className={cn(discovering && "animate-spin")} /> Search again
            </button>
            <button
              type="button"
              role="menuitem"
              className="menu-item"
              onClick={() => {
                close();
                setAddScannerOpen(true);
              }}
            >
              <Plus /> Add by address…
            </button>
            {saneNote && (
              <p className="px-2 pt-1 pb-0.5 text-[11px] leading-snug text-muted-foreground">
                USB scanners that need a driver aren't available: {saneNote}.
              </p>
            )}
          </>
        );
      }}
    </Popover>
    </>
  );
}

function WhatsNew() {
  const version = useApp((s) => s.version);
  return (
    <Popover
      label="What's new"
      role="dialog"
      className="w-[340px]"
      trigger={(open) => (
        <button type="button" aria-haspopup="dialog" aria-expanded={open} aria-label={`Version ${version}, what's new`} className="rounded-[5px] px-1 font-mono text-[11px] text-muted-foreground hover:bg-signal-soft hover:text-foreground">
          v{version}
        </button>
      )}
    >
      {() => (
        <div className="grid gap-3 p-2">
          {releaseNotes.slice(0, 3).map((r) => (
            <div key={r.version} className="grid gap-1.5">
              <div className="flex items-baseline gap-2">
                <span className="font-heading text-[15px] font-semibold">What's new in {r.version}</span>
                <span className="ml-auto font-mono text-[10.5px] text-muted-foreground">{r.date}</span>
              </div>
              <ul className="grid gap-1 text-[12.5px] leading-snug text-muted-foreground">
                {r.notes.map((n) => (
                  <li key={n} className="flex gap-2">
                    <span className="mt-[7px] size-1 shrink-0 rounded-full bg-signal" />
                    {n}
                  </li>
                ))}
              </ul>
            </div>
          ))}
        </div>
      )}
    </Popover>
  );
}

function ViewMenu() {
  const { prefs, setPref, softwareRendering } = useApp();
  return (
    <Popover
      label="Appearance"
      role="dialog"
      align="right"
      className="w-[300px]"
      trigger={(open) => (
        <button type="button" aria-haspopup="dialog" aria-expanded={open} aria-label="Appearance" className={cn("icon-btn", open && "bg-signal-soft text-foreground")}>
          <Palette className="size-4" />
        </button>
      )}
    >
      {() => (
        <div className="grid gap-2 p-1.5">
          <div className="menu-label px-0.5">Theme</div>
          <SegTrack<Theme>
            label="Theme"
            value={prefs.theme}
            onChange={(v) => setPref("theme", v)}
            options={[
              { value: "system", label: "Auto", icon: <Monitor className="size-3.5" /> },
              { value: "light", label: "Light", icon: <Sun className="size-3.5" /> },
              { value: "dark", label: "Dark", icon: <Moon className="size-3.5" /> },
            ]}
          />
          <div className="menu-label mt-1 px-0.5">Glass effects</div>
          <SegTrack<Glass>
            label="Glass effects"
            value={prefs.glass}
            onChange={(v) => setPref("glass", v)}
            options={[
              { value: "auto", label: "Auto" },
              { value: "full", label: "Full" },
              { value: "reduced", label: "Reduced" },
              { value: "opaque", label: "Opaque" },
            ]}
          />
          <p className="px-0.5 text-[11px] leading-snug text-muted-foreground">
            Auto follows your system's transparency setting
            {softwareRendering ? " and uses reduced glass, because this session renders without the graphics card." : "."}
          </p>
        </div>
      )}
    </Popover>
  );
}

function PresetRow({ p, current, onPick, onDelete }: { p: WorkflowPreset; current: boolean; onPick: () => void; onDelete: () => void }) {
  return (
    <div className="group/row relative flex items-center">
      <button type="button" role="menuitemradio" aria-checked={current} className="menu-item flex-1" onClick={onPick}>
        <Bookmark />
        <span className="min-w-0 flex-1 truncate text-left">{p.name}</span>
        <Check className={cn("!size-3.5", current ? "!text-signal" : "invisible")} />
        <span className="w-6 shrink-0" aria-hidden />
      </button>
      <button
        type="button"
        aria-label={`Delete preset ${p.name}`}
        title="Delete preset"
        onClick={onDelete}
        className="absolute right-1 grid size-6 place-items-center rounded-[5px] text-muted-foreground/0 transition-colors group-hover/row:text-muted-foreground/70 hover:bg-destructive/10 hover:!text-destructive focus-visible:text-destructive"
      >
        <X className="size-3.5" />
      </button>
    </div>
  );
}

function PresetPill() {
  const { presets, prefs, applyPreset, savePreset, deletePreset, progress, openSettings } = useApp();
  const current = presets.find((p) => presetMatches(p, prefs));
  const [naming, setNaming] = useState(false);
  const [name, setName] = useState("");
  const hint = useHint("presets", "bottom");
  return (
    <>
      {hint.bubble}
      <Popover
        label="Presets"
        className="w-[280px]"
        trigger={(open) => (
          <button
            ref={hint.ref}
            type="button"
            aria-haspopup="menu"
            aria-expanded={open}
            aria-label={`Preset: ${current?.name ?? "custom settings"}. Choose preset`}
            disabled={!!progress}
            onClick={() => setNaming(false)}
            className={cn("capsule gap-2 px-3 text-[13px] transition-colors hover:bg-signal-soft disabled:opacity-60", open && "bg-signal-soft")}
          >
            <Bookmark className={cn("size-3.5", current ? "text-signal" : "text-muted-foreground")} />
            <span className={cn("max-w-[160px] truncate", !current && "text-muted-foreground")}>{current?.name ?? "Custom"}</span>
            <ChevronDown className="size-3.5 text-muted-foreground" />
          </button>
        )}
      >
        {(close) => (
          <>
            <div className="menu-label">Presets</div>
            {presets.length ? (
              presets.map((p) => (
                <PresetRow
                  key={p.id}
                  p={p}
                  current={p.id === current?.id}
                  onPick={() => {
                    applyPreset(p);
                    close();
                  }}
                  onDelete={() => void deletePreset(p)}
                />
              ))
            ) : (
              <p className="px-2 py-1.5 text-[12px] text-muted-foreground">No presets yet.</p>
            )}
            <div className="menu-sep" />
            {naming ? (
              <form
                className="flex items-center gap-1.5 p-1"
                onSubmit={(e) => {
                  e.preventDefault();
                  if (!name.trim()) return;
                  void savePreset(name).then(() => {
                    setName("");
                    setNaming(false);
                    close();
                  });
                }}
              >
                <input
                  autoFocus
                  data-menu-focus
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                  placeholder="Preset name"
                  aria-label="Preset name"
                  maxLength={60}
                  className="field h-8 min-w-0 flex-1"
                />
                <button type="submit" disabled={!name.trim()} className="h-8 rounded-[6px] bg-primary px-2.5 text-[12px] font-medium text-primary-foreground disabled:opacity-50">
                  Save
                </button>
              </form>
            ) : (
              <button type="button" role="menuitem" className="menu-item" onClick={() => setNaming(true)}>
                <BookmarkPlus /> Save current settings…
              </button>
            )}
            <button
              type="button"
              role="menuitem"
              className="menu-item"
              onClick={() => {
                close();
                openSettings("scanning");
              }}
            >
              <Settings /> Manage presets
            </button>
          </>
        )}
      </Popover>
    </>
  );
}

function UndoRedo() {
  const { history, undo, redo, progress } = useApp();
  const hint = useHint("undo", "bottom", !!history.undo);
  return (
    <div ref={hint.ref} className="capsule p-0" role="group" aria-label="Undo and redo">
      {hint.bubble}
      <button
        type="button"
        className="grid h-full w-9 place-items-center rounded-l-[inherit] text-muted-foreground transition-colors hover:bg-signal-soft hover:text-foreground disabled:opacity-40 disabled:hover:bg-transparent"
        disabled={!history.undo || !!progress}
        onClick={() => void undo()}
        aria-label={history.undo ? `Undo ${history.undo}` : "Nothing to undo"}
        title={history.undo ? `Undo ${history.undo.toLowerCase()} (Ctrl Z)` : "Nothing to undo"}
      >
        <Undo2 className="size-4" />
      </button>
      <span className="h-4 w-px bg-[var(--hairline)]" aria-hidden />
      <button
        type="button"
        className="grid h-full w-9 place-items-center rounded-r-[inherit] text-muted-foreground transition-colors hover:bg-signal-soft hover:text-foreground disabled:opacity-40 disabled:hover:bg-transparent"
        disabled={!history.redo || !!progress}
        onClick={() => void redo()}
        aria-label={history.redo ? `Redo ${history.redo}` : "Nothing to redo"}
        title={history.redo ? `Redo ${history.redo.toLowerCase()} (Ctrl Shift Z)` : "Nothing to redo"}
      >
        <Redo2 className="size-4" />
      </button>
    </div>
  );
}

function LibraryButton() {
  const { libraryOpen, setLibraryOpen } = useApp();
  const hint = useHint("library", "bottom", !libraryOpen);
  return (
    <>
      {hint.bubble}
      <button
        ref={hint.ref}
        type="button"
        onClick={() => setLibraryOpen(!libraryOpen)}
        aria-pressed={libraryOpen}
        title="Library: every file you exported (Ctrl L)"
        className={cn("mr-1 flex h-8 items-center gap-1.5 rounded-lg border border-[var(--hairline)] px-3 text-[12.5px] transition-colors hover:bg-signal-soft", libraryOpen && "border-signal bg-signal-soft")}
      >
        <Library className="size-3.5 text-signal" /> Library
      </button>
    </>
  );
}

function ExportButton() {
  const { setExportOpen, session, exporting, prefs } = useApp();
  const pages = session?.groups.reduce((n, g) => n + g.pages.length, 0) ?? 0;
  const hint = useHint("quick-export", "bottom", !!prefs.exportFolder);
  return (
    <>
      {hint.bubble}
      <button
        ref={hint.ref}
        type="button"
        onClick={() => setExportOpen(true)}
        disabled={!pages}
        title="Export (Ctrl E) · again to the same folder: Ctrl Shift E"
        className="mr-1 flex h-8 items-center gap-1.5 rounded-lg border border-[var(--hairline)] px-3 text-[12.5px] transition-colors hover:bg-signal-soft disabled:opacity-50"
      >
        {exporting ? <Loader2 className="size-3.5 animate-spin text-signal" /> : <FileDown className="size-3.5 text-signal" />} Export
      </button>
    </>
  );
}

export function Header() {
  const { openSettings, update } = useApp();
  return (
    <header className="frost-chrome relative z-30 grid h-12 shrink-0 grid-cols-[1fr_auto_1fr] items-center gap-3 border-b border-[var(--hairline)] px-3">
      <div className="flex items-center gap-2">
        <LogoMark />
        <span className="font-heading text-[17px] font-semibold tracking-tight">Scannix</span>
        <WhatsNew />
      </div>
      <div className="flex items-center gap-2">
        <ScannerPill />
        <PresetPill />
      </div>
      <div className="flex items-center justify-end gap-1.5">
        <LibraryButton />
        <ExportButton />
        <UndoRedo />
        <ViewMenu />
        <button
          type="button"
          className="icon-btn relative"
          aria-label={update.status === "available" ? `Settings (version ${update.version} available)` : "Settings"}
          title="Settings (Ctrl ,)"
          onClick={() => openSettings(update.status === "available" ? "updates" : "appearance")}
        >
          <Settings className="size-4" />
          {update.status === "available" && <span className="absolute top-1.5 right-1.5 size-1.5 rounded-full bg-signal" aria-hidden />}
        </button>
      </div>
    </header>
  );
}
