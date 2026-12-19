import { Sparkles } from "lucide-react";
import { releaseNotes } from "@/lib/releaseNotes";
import { newerThan } from "@/lib/utils";
import { useApp } from "@/store";
import { Modal } from "./Modal";

/** Shown once after an update: the notes of every version since the one last seen. */
export function WhatsNewDialog() {
  const { whatsNewSince, closeWhatsNew, version } = useApp();
  const notes = whatsNewSince ? releaseNotes.filter((r) => newerThan(r.version, whatsNewSince)) : [];
  return (
    <Modal open={!!whatsNewSince && notes.length > 0} onClose={closeWhatsNew} labelledBy="whatsnew-title" className="relative grid w-full max-w-[480px] gap-4 overflow-hidden p-6">
      <span className="pointer-events-none absolute -top-24 -right-16 size-60 rounded-full bg-signal opacity-[.10] blur-3xl" aria-hidden />
      <div className="flex items-start gap-3">
        <span className="grid size-10 shrink-0 place-items-center rounded-xl bg-signal-soft text-signal">
          <Sparkles className="size-5" />
        </span>
        <div className="grid gap-0.5">
          <span className="eyebrow">Updated to {version}</span>
          <h2 id="whatsnew-title" className="font-heading text-[24px] leading-tight font-semibold">
            What's <span className="text-signal">new</span>
          </h2>
        </div>
      </div>
      <div className="grid max-h-[50vh] gap-4 overflow-y-auto pr-1">
        {notes.map((r, i) => (
          <div key={r.version} className="animate-rise grid gap-1.5" style={{ animationDelay: `${i * 40}ms` }}>
            {notes.length > 1 && <span className="font-heading text-[14px] font-semibold">{r.version}</span>}
            <ul className="grid gap-1.5 text-[13px] leading-snug">
              {r.notes.map((n) => (
                <li key={n} className="flex gap-2.5">
                  <span className="mt-[7px] size-1.5 shrink-0 rounded-full bg-signal" />
                  {n}
                </li>
              ))}
            </ul>
          </div>
        ))}
      </div>
      <button type="button" data-autofocus onClick={closeWhatsNew} className="cta-glow ml-auto flex h-10 items-center rounded-lg bg-primary px-5 text-sm font-medium text-primary-foreground">
        Got it
      </button>
    </Modal>
  );
}
