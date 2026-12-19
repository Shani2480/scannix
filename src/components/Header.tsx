import { Check, ChevronDown, Monitor, Moon, Palette, Sun } from "lucide-react";
import type { ScannerInfo, ScannerStatus } from "@/lib/bindings";
import { releaseNotes } from "@/lib/releaseNotes";
import { cn } from "@/lib/utils";
import { useApp, type Glass, type Theme } from "@/store";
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
  const label = s.transport === "mock" ? "Virtual" : s.transport === "escl" ? "eSCL" : s.transport.toUpperCase();
  return <span className="rounded-[4px] bg-foreground/[.07] px-1.5 py-px font-mono text-[10px] text-muted-foreground">{label}</span>;
}

function ScannerPill() {
  const { scanners, prefs, selectScanner, progress } = useApp();
  const current = scanners.find((s) => s.id === prefs.scannerId);
  return (
    <Popover
      label="Choose scanner"
      trigger={(open) => (
        <button
          type="button"
          aria-haspopup="menu"
          aria-expanded={open}
          className={cn(
            "capsule gap-2 px-3 text-[13px] transition-colors hover:bg-signal-soft",
            open && "bg-signal-soft",
          )}
          disabled={!!progress}
        >
          {current ? (
            <>
              <StatusDot status={current.status} busy={!!progress} />
              <span className="max-w-[220px] truncate">{current.name}</span>
              <TransportBadge s={current} />
            </>
          ) : (
            <span className="text-muted-foreground">No scanner found</span>
          )}
          <ChevronDown className="size-3.5 text-muted-foreground" />
        </button>
      )}
    >
      {(close) => (
        <>
          <div className="menu-label">Scanners</div>
          {scanners.map((s) => (
            <button
              key={s.id}
              type="button"
              role="menuitem"
              className="menu-item h-auto py-1.5"
              onClick={() => {
                void selectScanner(s.id);
                close();
              }}
            >
              <StatusDot status={s.status} />
              <span className="grid min-w-0 flex-1">
                <span className="truncate">{s.name}</span>
                <span className="truncate text-[11px] text-muted-foreground">
                  {s.model} · {STATUS[s.status].label}
                </span>
              </span>
              <TransportBadge s={s} />
              <Check className={cn("!size-3.5", s.id === prefs.scannerId ? "!text-signal" : "invisible")} />
            </button>
          ))}
          <div className="menu-sep" />
          <p className="px-2 py-1 text-[11px] leading-snug text-muted-foreground">
            Network and USB scanners arrive in the next version. The virtual scanners let you try everything now.
          </p>
        </>
      )}
    </Popover>
  );
}

function WhatsNew() {
  const version = useApp((s) => s.version);
  return (
    <Popover
      label="What's new"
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
      align="right"
      className="w-[300px] origin-top-right"
      trigger={(open) => (
        <button type="button" aria-haspopup="menu" aria-expanded={open} aria-label="Appearance" className={cn("icon-btn", open && "bg-signal-soft text-foreground")}>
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

export function Header() {
  return (
    <header className="frost-chrome relative z-30 flex h-12 shrink-0 items-center gap-3 border-b border-[var(--hairline)] px-3">
      <div className="flex items-center gap-2">
        <LogoMark />
        <span className="font-heading text-[17px] font-semibold tracking-tight">Scannix</span>
        <WhatsNew />
      </div>
      <div className="mx-auto">
        <ScannerPill />
      </div>
      <ViewMenu />
    </header>
  );
}
