import { useEffect, useRef, useState } from "react";
import { AlertCircle, Loader2, Wifi } from "lucide-react";
import { useApp } from "@/store";
import { SettingRow, Switch } from "./controls";

/** Add a network scanner the automatic search didn't find, by IP address or host name. */
export function AddScannerDialog() {
  const { addScannerOpen, cancelAddScanner, addScanner } = useApp();
  const [address, setAddress] = useState("");
  const [selfSigned, setSelfSigned] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const card = useRef<HTMLFormElement>(null);
  const opener = useRef<HTMLElement | null>(null);

  useEffect(() => {
    if (addScannerOpen) {
      setError(null);
      setNote(null);
      setBusy(false);
      opener.current = document.activeElement as HTMLElement | null;
    } else {
      opener.current?.focus();
    }
  }, [addScannerOpen]);

  useEffect(() => {
    if (!addScannerOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") cancelAddScanner();
      if (e.key !== "Tab" || !card.current) return;
      const items = [...card.current.querySelectorAll<HTMLElement>("input, button:not(:disabled)")];
      const [first, last] = [items[0], items.at(-1)];
      if (e.shiftKey && document.activeElement === first) (e.preventDefault(), last?.focus());
      else if (!e.shiftKey && document.activeElement === last) (e.preventDefault(), first?.focus());
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [addScannerOpen, cancelAddScanner]);

  if (!addScannerOpen) return null;

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!address.trim() || busy) return;
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      if (await addScanner(address.trim(), selfSigned)) setAddress("");
    } catch (err) {
      const text = String(err);
      if (/certificate/i.test(text) && !selfSigned) {
        // The user decides: we can't tell a scanner's own certificate from someone in between.
        setNote(
          "The scanner's certificate couldn't be checked. Most scanners use a self-signed one: if this address is your scanner, turn on “Allow a self-signed certificate” and press Add scanner again.",
        );
      } else {
        const sentence = text.charAt(0).toUpperCase() + text.slice(1);
        setError(/[.!?]$/.test(sentence) ? sentence : `${sentence}.`);
      }
      requestAnimationFrame(() => {
        input.current?.focus();
        input.current?.select();
      });
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="dialog-backdrop animate-fade fixed inset-0 z-50 grid place-items-center p-6" onMouseDown={(e) => e.target === e.currentTarget && cancelAddScanner()}>
      <form ref={card} onSubmit={submit} role="dialog" aria-modal aria-labelledby="add-title" aria-busy={busy} className="frost-float dialog-card animate-dialog grid w-full max-w-[420px] gap-4 p-5 text-foreground">
        <div className="flex items-start gap-3">
          <span className="grid size-10 shrink-0 place-items-center rounded-xl bg-signal-soft text-signal">
            <Wifi className="size-5" />
          </span>
          <div className="grid gap-1">
            <h2 id="add-title" className="font-heading text-[20px] leading-tight font-semibold">
              Add a scanner by address
            </h2>
            <p className="text-[13px] text-muted-foreground">
              For network scanners the search doesn't find, such as ones on another subnet. You'll find the address in the scanner's network settings.
            </p>
          </div>
        </div>

        <div className="grid gap-1.5">
          <label htmlFor="scanner-address" className="text-[13px]">
            IP address or host name
          </label>
          <input
            id="scanner-address"
            className="field font-mono"
            placeholder="192.168.1.20"
            autoFocus
            spellCheck={false}
            autoComplete="off"
            ref={input}
            value={address}
            onChange={(e) => {
              setAddress(e.target.value);
              setError(null);
            }}
            readOnly={busy}
            aria-invalid={!!error}
            aria-describedby={error ? "add-error" : undefined}
          />
        </div>

        <SettingRow title="Allow a self-signed certificate" hint="Many scanners use one for HTTPS. The connection is still encrypted.">
          <Switch label="Allow a self-signed certificate" checked={selfSigned} onChange={setSelfSigned} />
        </SettingRow>

        {note && (
          <p role="status" className="animate-fade rounded-[8px] border border-signal/30 bg-signal-soft px-3 py-2 text-[12.5px] leading-snug">
            {note}
          </p>
        )}

        {error && (
          <p id="add-error" role="alert" className="animate-fade flex gap-2 rounded-[8px] border border-destructive/25 bg-destructive/[.06] px-3 py-2 text-[12.5px] leading-snug">
            <AlertCircle className="mt-px size-4 shrink-0 text-destructive" />
            {error}
          </p>
        )}

        <div className="flex items-center justify-end gap-2 pt-1">
          <button
            type="button"
            onClick={cancelAddScanner}
            className="h-9 rounded-lg px-3 text-[13px] text-muted-foreground transition-colors hover:bg-foreground/[.06] hover:text-foreground"
          >
            Cancel
          </button>
          <button
            type="submit"
            disabled={!address.trim() || busy}
            className="cta-glow flex h-10 items-center gap-2 rounded-lg bg-primary px-5 text-sm font-medium text-primary-foreground hover:brightness-110 disabled:opacity-50"
          >
            {busy && <Loader2 className="size-4 animate-spin" />}
            {busy ? "Looking…" : "Add scanner"}
          </button>
        </div>
      </form>
    </div>
  );
}
