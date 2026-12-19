import { useState } from "react";
import { ArrowLeft, ArrowRight, Check, Download, Loader2, Plus, RefreshCw, Sparkles, Wand2 } from "lucide-react";
import type { ScannerInfo } from "@/lib/bindings";
import { cn } from "@/lib/utils";
import { useApp, type Glass } from "@/store";
import { LogoMark } from "./LogoMark";
import { Modal } from "./Modal";
import { LookPicker, SegTrack, SettingRow, Switch } from "./controls";

const STEPS = ["Look", "Scanner", "Extras"] as const;

function Stepper({ step }: { step: number }) {
  return (
    <ol className="flex items-center gap-1" aria-label="Setup steps">
      {STEPS.map((name, i) => (
        <li key={name} className="flex items-center gap-1" aria-current={i === step ? "step" : undefined}>
          {i > 0 && <span className={cn("h-px w-6 transition-colors duration-300", i <= step ? "bg-signal/60" : "bg-[var(--hairline)]")} aria-hidden />}
          <span className={cn("flex items-center gap-1.5 rounded-full py-0.5 pr-2.5 pl-0.5 text-[12px] transition-colors", i === step ? "bg-signal-soft text-foreground" : "text-muted-foreground")}>
            <span
              className={cn(
                "grid size-6 place-items-center rounded-full font-mono text-[11px] transition-colors",
                i === step ? "bg-signal text-primary-foreground" : i < step ? "bg-signal/20 text-signal" : "bg-foreground/[.07]",
              )}
            >
              {i < step ? <Check className="size-3.5" /> : i + 1}
            </span>
            {name}
          </span>
        </li>
      ))}
    </ol>
  );
}

function ScannerChoice({ s, chosen, onPick }: { s: ScannerInfo; chosen: boolean; onPick: () => void }) {
  const kind = s.transport === "mock" ? "Virtual, for trying Scannix" : s.transport === "escl" ? (s.address?.startsWith("USB") ? "USB" : "Network") : "USB driver";
  return (
    <button
      type="button"
      role="radio"
      aria-checked={chosen}
      onClick={onPick}
      className={cn(
        "flex items-center gap-3 rounded-xl border p-3 text-left transition-[border-color,background-color] duration-150",
        chosen ? "border-signal bg-signal-soft" : "border-[var(--hairline)] hover:bg-foreground/[.03]",
      )}
    >
      <span className={cn("grid size-9 shrink-0 place-items-center rounded-lg transition-colors", chosen ? "bg-signal text-primary-foreground" : "bg-foreground/[.06] text-muted-foreground")}>
        {chosen ? <Check className="size-4" /> : <span className="size-2 rounded-full bg-current" />}
      </span>
      <span className="grid min-w-0 flex-1">
        <span className="truncate text-[13.5px]">{s.name}</span>
        <span className="truncate text-[11.5px] text-muted-foreground">{s.model && s.transport !== "mock" ? `${kind} · ${s.model}` : kind}</span>
      </span>
    </button>
  );
}

function LookStep() {
  const { prefs, setPref, softwareRendering } = useApp();
  return (
    <div className="grid gap-4">
      <div className="grid gap-2">
        <span className="text-[13px]">Theme</span>
        <LookPicker value={prefs.theme} onChange={(v) => setPref("theme", v)} />
      </div>
      <div className="grid gap-2">
        <span className="text-[13px]">Glass effects</span>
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
        <small className="text-[11.5px] leading-snug text-muted-foreground">
          {softwareRendering ? "Auto uses reduced glass here, because this session draws without the graphics card." : "Auto follows your system's transparency setting."}
        </small>
      </div>
    </div>
  );
}

function ScannerStep() {
  const { scanners, prefs, selectScanner, discovering, refreshScanners, setAddScannerOpen } = useApp();
  const real = scanners.filter((s) => s.transport !== "mock" && !s.duplicateOf);
  const virtual = scanners.filter((s) => s.transport === "mock");
  return (
    <div className="grid gap-3">
      <div className="flex items-center gap-2">
        <span className="text-[13px]">{discovering ? "Looking on your network and USB…" : real.length ? "Found nearby" : "No scanner found nearby"}</span>
        <button type="button" onClick={() => void refreshScanners()} disabled={discovering} className="ml-auto flex h-7 items-center gap-1.5 rounded-[6px] px-2 text-[12px] text-muted-foreground transition-colors hover:bg-signal-soft hover:text-foreground disabled:opacity-60">
          {discovering ? <Loader2 className="size-3.5 animate-spin" /> : <RefreshCw className="size-3.5" />} Search again
        </button>
      </div>
      <div role="radiogroup" aria-label="Scanner" className="grid max-h-[210px] gap-2 overflow-y-auto pr-0.5">
        {real.map((s) => (
          <ScannerChoice key={s.id} s={s} chosen={s.id === prefs.scannerId} onPick={() => void selectScanner(s.id)} />
        ))}
        {!real.length && !discovering && (
          <p className="rounded-xl border border-dashed border-[var(--hairline)] p-3 text-[12px] leading-snug text-muted-foreground">
            Make sure it's switched on and on the same network, or add it by its address. You can also start with a virtual scanner and pick a real one later from the top bar.
          </p>
        )}
        {virtual.map((s) => (
          <ScannerChoice key={s.id} s={s} chosen={s.id === prefs.scannerId} onPick={() => void selectScanner(s.id)} />
        ))}
      </div>
      <button type="button" onClick={() => setAddScannerOpen(true)} className="flex h-8 w-fit items-center gap-1.5 rounded-lg border border-[var(--hairline)] px-3 text-[12.5px] transition-colors hover:bg-signal-soft">
        <Plus className="size-3.5 text-signal" /> Add by address…
      </button>
    </div>
  );
}

function ExtrasStep() {
  const { settings, updateSettings } = useApp();
  return (
    <div className="grid gap-2.5">
      <div className="rounded-xl border border-[var(--hairline)] p-3">
        <SettingRow title={<span className="flex items-center gap-2"><Sparkles className="size-3.5 text-signal" />Tips for new features</span>} hint="Small “New: …” notes next to features you may not know yet. One at a time.">
          <Switch label="Tips for new features" checked={settings.hintsEnabled} onChange={(v) => updateSettings({ hintsEnabled: v })} />
        </SettingRow>
      </div>
      <div className="rounded-xl border border-[var(--hairline)] p-3">
        <SettingRow title={<span className="flex items-center gap-2"><Download className="size-3.5 text-signal" />Check for updates</span>} hint="Looks for a newer version when Scannix starts. Nothing installs without you.">
          <Switch label="Check for updates" checked={settings.checkUpdates} onChange={(v) => updateSettings({ checkUpdates: v })} />
        </SettingRow>
      </div>
      <div className="rounded-xl border border-[var(--hairline)] p-3">
        <SettingRow
          title={<span className="flex items-center gap-2"><Wand2 className="size-3.5 text-[var(--detect)]" />Optional AI models</span>}
          hint="Lets Scannix download small extra models for hard pages. Straightening and splitting photos work without them. Off: nothing is ever downloaded."
        >
          <Switch label="Optional AI models" checked={settings.aiModels} onChange={(v) => updateSettings({ aiModels: v })} />
        </SettingRow>
      </div>
      <p className="px-0.5 text-[11.5px] text-muted-foreground">Your scans never leave this computer. All of this can be changed later in Settings.</p>
    </div>
  );
}

export function SetupDialog() {
  const { setupOpen, finishSetup } = useApp();
  const [step, setStep] = useState(0);
  const titles = ["Welcome to Scannix", "Which scanner?", "A few extras"];
  const intros = [
    "Three quick choices, and you're scanning. Each one has a sensible default.",
    "Scannix looks for network and USB scanners by itself. Pick the one you'll use most.",
    "These are on or off as shown unless you change them.",
  ];
  return (
    <Modal open={setupOpen} labelledBy="setup-title" className="grid w-full max-w-[560px] gap-5 overflow-hidden p-0">
      <div className="relative grid gap-4 px-6 pt-6">
        <span className="pointer-events-none absolute -top-24 -right-20 size-64 rounded-full bg-signal opacity-[.10] blur-3xl" aria-hidden />
        <div className="flex items-center gap-3">
          <LogoMark />
          <Stepper step={step} />
        </div>
        <div key={step} className="animate-rise grid gap-1">
          <h2 id="setup-title" className="font-heading text-[26px] leading-[1.1] font-semibold text-balance">
            {step === 0 ? (
              <>
                Welcome to <span className="text-signal">Scannix</span>
              </>
            ) : (
              titles[step]
            )}
          </h2>
          <p className="text-[13px] text-muted-foreground">{intros[step]}</p>
        </div>
      </div>
      <div key={`b${step}`} className="animate-rise min-h-[250px] px-6">
        {step === 0 && <LookStep />}
        {step === 1 && <ScannerStep />}
        {step === 2 && <ExtrasStep />}
      </div>
      <div className="flex items-center gap-2 border-t border-[var(--hairline)] bg-foreground/[.02] px-6 py-3.5">
        <button type="button" onClick={finishSetup} className="h-9 rounded-lg px-2.5 text-[13px] text-muted-foreground transition-colors hover:bg-foreground/[.06] hover:text-foreground">
          Skip setup
        </button>
        <div className="ml-auto flex gap-2">
          {step > 0 && (
            <button type="button" onClick={() => setStep(step - 1)} className="flex h-10 items-center gap-1.5 rounded-lg border border-[var(--hairline)] px-4 text-[13px] transition-colors hover:bg-signal-soft">
              <ArrowLeft className="size-4" /> Back
            </button>
          )}
          <button
            type="button"
            data-autofocus
            onClick={() => (step < STEPS.length - 1 ? setStep(step + 1) : finishSetup())}
            className="cta-glow flex h-10 items-center gap-2 rounded-lg bg-primary px-5 text-sm font-medium text-primary-foreground transition-[filter] hover:brightness-110"
          >
            {step < STEPS.length - 1 ? (
              <>
                Next <ArrowRight className="size-4" />
              </>
            ) : (
              <>
                <Check className="size-4" /> Start scanning
              </>
            )}
          </button>
        </div>
      </div>
    </Modal>
  );
}
