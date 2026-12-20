import { useMemo, useState } from "react";
import { Brush, Check, Copy, Crop, Eye, EyeOff, FileText, Images, Loader2, PenLine, RotateCcw, ScanSearch, ScanText, Sparkles, SunMedium, Wand2, X } from "lucide-react";
import { toast } from "sonner";
import type { ItemKind } from "@/lib/bindings";
import { fullEdits, isPristine, restoreIsOn, toneIsNeutral } from "@/lib/edits";
import { cn, plural } from "@/lib/utils";
import { useApp } from "@/store";
import { Card, SegTrack, SettingRow, Slider, Switch } from "./controls";
import { useHint } from "./Hint";

const btn =
  "flex h-8 items-center gap-1.5 rounded-lg border border-[var(--hairline)] px-3 text-[12.5px] whitespace-nowrap transition-colors hover:bg-signal-soft disabled:pointer-events-none disabled:opacity-50 [&_svg]:size-3.5 [&_svg]:text-muted-foreground";

const KIND_LABEL: Record<ItemKind, string> = { photo: "Photo", receipt: "Receipt", card: "Card", document: "Document", unknown: "Item" };

function usePage() {
  const { session, selectedPage, draft } = useApp();
  const doc = session?.pages.find((p) => p.id === selectedPage) ?? null;
  const edits = useMemo(() => (doc ? (draft?.page === doc.id ? draft.edits : fullEdits(doc.edits)) : null), [doc, draft]);
  return { doc, edits };
}

function Spinner({ on, children }: { on: boolean; children: React.ReactNode }) {
  return on ? <Loader2 className="animate-spin" /> : <>{children}</>;
}

function GeometryCard() {
  const { doc, edits } = usePage();
  const { straighten, setEdits, setCropping, cropping, resetEdits, working, progress } = useApp();
  const hint = useHint("straighten", "left", !!doc);
  if (!doc || !edits) return null;
  const busy = !!working || !!progress;
  const changed = Math.abs(edits.deskewDeg) >= 0.01 || !!edits.crop;
  const c = edits.crop;
  const w = c ? Math.round(((c.width * (edits.quarterTurns % 2 ? doc.heightPx : doc.widthPx)) / doc.dpi) * 25.4) : 0;
  const h = c ? Math.round(((c.height * (edits.quarterTurns % 2 ? doc.widthPx : doc.heightPx)) / doc.dpi) * 25.4) : 0;
  return (
    <Card
      title="Straighten & crop"
      icon={<Crop />}
      action={
        changed && (
          <button type="button" className="text-[11.5px] text-muted-foreground hover:text-foreground" onClick={() => void resetEdits("geometry")} disabled={busy}>
            Reset
          </button>
        )
      }
    >
      {hint.bubble}
      <div className="flex flex-wrap gap-2">
        <button ref={hint.ref} type="button" className={btn} onClick={() => void straighten()} disabled={busy}>
          <Spinner on={working === "straighten"}>
            <Wand2 />
          </Spinner>
          Straighten
        </button>
        <button type="button" className={cn(btn, cropping && "border-signal bg-signal-soft")} aria-pressed={cropping} onClick={() => setCropping(!cropping)} disabled={busy && !cropping}>
          <Crop /> {cropping ? "Cropping…" : "Crop"}
        </button>
      </div>
      <div className="grid gap-1">
        <span className="text-[11.5px] text-muted-foreground">Tilt</span>
        <Slider
          label="Tilt"
          value={edits.deskewDeg}
          min={-15}
          max={15}
          step={0.1}
          onChange={(v) => setEdits({ deskewDeg: Math.abs(v) < 0.05 ? 0 : v }, "Tilt")}
          format={(v) => `${v > 0 ? "+" : v < 0 ? "−" : ""}${Math.abs(v).toFixed(1)}°`}
        />
      </div>
      {c && (
        <span className="animate-fade flex h-7 w-fit items-center gap-1.5 rounded-full bg-signal-soft pr-1 pl-2.5 text-[11.5px]">
          <Crop className="size-3 text-signal" aria-hidden />
          Cropped to <span className="font-mono tabular-nums">{w}×{h} mm</span>
          <button type="button" aria-label="Remove the crop" title="Remove the crop" className="grid size-5 place-items-center rounded-full hover:bg-foreground/10" onClick={() => setEdits({ crop: null }, "Remove crop")}>
            <X className="size-3" />
          </button>
        </span>
      )}
      {cropping && <span className="text-[11.5px] leading-snug text-muted-foreground">Drag the corners on the page, then press Enter. Esc keeps the page as it was.</span>}
    </Card>
  );
}

function ToneCard() {
  const { doc, edits } = usePage();
  const { setEdits, resetEdits, working, progress } = useApp();
  const photo = doc?.kind === "photo";
  const reviveHint = useHint("revive", "left", !!doc && photo && !!edits && edits.revive < 1e-3);
  const cleanHint = useHint("clean-document", "left", !!doc && !photo && !!edits && !edits.cleanDocument);
  if (!doc || !edits) return null;
  const busy = !!working || !!progress;
  const paper = edits.cleanDocument ? "clean" : edits.whiten ? "whiten" : "off";
  const reviveOn = edits.revive > 1e-3;
  // Photos lead with colour; documents with paper (Revive stays, last, for colour prints).
  const revive = (
    <div ref={reviveHint.ref} className="grid gap-2">
      <SettingRow title="Revive colour" hint={photo ? "Brings back the colour and contrast of a faded photo." : "For faded colour prints and photos."}>
        <Switch label="Revive colour" checked={reviveOn} onChange={(v) => setEdits({ revive: v ? 0.7 : 0 }, v ? "Revive colour" : "Undo revive colour")} />
      </SettingRow>
      {reviveOn && (
        <div className="animate-rise grid gap-1 border-l-2 border-[var(--hairline)] pl-3">
          <span className="text-[11.5px] text-muted-foreground">How much</span>
          <Slider label="Revive strength" value={edits.revive} min={0.1} max={1} step={0.05} onChange={(v) => setEdits({ revive: v }, "Revive strength")} format={(v) => `${Math.round(v * 100)}%`} />
        </div>
      )}
    </div>
  );
  const signed = (v: number) => `${v > 0 ? "+" : v < 0 ? "−" : ""}${Math.round(Math.abs(v) * 100)}`;
  return (
    <Card
      title="Tone"
      icon={<SunMedium />}
      action={
        !toneIsNeutral(edits) && (
          <button type="button" className="text-[11.5px] text-muted-foreground hover:text-foreground" onClick={() => void resetEdits("tone")} disabled={busy}>
            Reset
          </button>
        )
      }
    >
      {reviveHint.bubble}
      {cleanHint.bubble}
      {photo && revive}
      <div ref={cleanHint.ref} className="grid gap-1.5">
        <span className="text-[13px]">Paper</span>
        <SegTrack
          label="Paper"
          value={paper}
          onChange={(v) =>
            setEdits(
              { whiten: v === "whiten", cleanDocument: v === "clean" },
              v === "clean" ? "Clean document" : v === "whiten" ? "Whiten paper" : "Paper as scanned",
            )
          }
          options={[
            { value: "off", label: "As scanned" },
            { value: "whiten", label: "Whiten", title: "Turns grey paper white and lifts the scanner's cast" },
            { value: "clean", label: "Clean", title: "White paper, crisp text: removes shadows, stains and text showing through" },
          ]}
        />
        <small className="text-[11.5px] leading-snug text-muted-foreground">
          {paper === "clean"
            ? "White paper, crisp text. Removes shadows, stains and text showing through."
            : paper === "whiten"
              ? "Grey paper turns white; the scanner's colour cast goes."
              : "Whiten for grey paper, Clean for shadows and stains."}
        </small>
      </div>
      {!photo && revive}
      {(
        [
          ["Brightness", "brightness", -1, 1, 0.02, signed],
          ["Contrast", "contrast", -1, 1, 0.02, signed],
          ["Midtones", "gamma", 0.4, 2.5, 0.05, (v: number) => v.toFixed(2)],
        ] as const
      ).map(([label, key, min, max, step, format]) => (
        <div key={key} className="grid gap-1">
          <span className="text-[11.5px] text-muted-foreground">{label}</span>
          <Slider label={label} value={edits[key]} min={min} max={max} step={step} onChange={(v) => setEdits({ [key]: v }, label)} format={format} />
        </div>
      ))}
    </Card>
  );
}

function ItemsCard() {
  const { doc } = usePage();
  const { split, findItems, applySplit, cancelSplit, removeItem, working, progress, prefs, setPref } = useApp();
  const hint = useHint("find-items", "left", !!doc && !split);
  if (!doc) return null;
  const busy = !!working || !!progress;
  const mine = split?.page === doc.id ? split : null;
  return (
    <Card title="Items on the glass" icon={<Images />}>
      {hint.bubble}
      {!mine ? (
        <>
          <span className="text-[11.5px] leading-snug text-muted-foreground">Several photos or receipts in one scan? Find them and give each its own straight page.</span>
          <button ref={hint.ref} type="button" className={cn(btn, "w-fit")} onClick={() => void findItems()} disabled={busy}>
            <Spinner on={working === "detect"}>
              <ScanText />
            </Spinner>
            Find items
          </button>
        </>
      ) : (
        <>
          <ul className="grid gap-1" aria-label="Items found">
            {mine.items.map((r, i) => (
              <li key={r.id} className="group/item flex h-8 items-center gap-2 rounded-lg px-2 text-[12.5px] hover:bg-foreground/[0.04]">
                <span className="grid size-5 place-items-center rounded-full bg-detect/15 font-mono text-[10.5px] text-detect tabular-nums">{i + 1}</span>
                <span>{KIND_LABEL[r.kind]}</span>
                <span className="font-mono text-[11px] text-muted-foreground tabular-nums">
                  {Math.abs(r.angleDeg ?? 0) < 0.1 ? "straight" : `${(r.angleDeg ?? 0) > 0 ? "+" : "−"}${Math.abs(r.angleDeg ?? 0).toFixed(1)}°`}
                </span>
                <button
                  type="button"
                  aria-label={`Leave out item ${i + 1}`}
                  title="Leave this one out"
                  onClick={() => removeItem(r.id)}
                  className="ml-auto grid size-6 place-items-center rounded-md text-muted-foreground opacity-0 group-hover/item:opacity-100 hover:bg-foreground/10 hover:text-foreground focus-visible:opacity-100"
                >
                  <X className="size-3.5" />
                </button>
              </li>
            ))}
          </ul>
          <SettingRow title="A group per kind" hint="Photos, Receipts … instead of in place of this page.">
            <Switch label="A group per kind" checked={prefs.splitByKind} onChange={(v) => setPref("splitByKind", v)} />
          </SettingRow>
          <span className="text-[11.5px] leading-snug text-muted-foreground">Drag a frame to fix it, or its handle to turn it.</span>
          <div className="flex gap-2">
            <button
              type="button"
              onClick={() => void applySplit()}
              disabled={busy}
              className="cta-glow flex h-9 flex-1 items-center justify-center gap-1.5 rounded-lg bg-primary px-3 text-[13px] font-medium text-primary-foreground disabled:opacity-50"
            >
              {working === "split" ? <Loader2 className="size-4 animate-spin" /> : <Check className="size-4" />} Split into {plural(mine.items.length, "page")}
            </button>
            <button type="button" className={btn + " h-9"} onClick={cancelSplit} disabled={busy}>
              Cancel
            </button>
          </div>
        </>
      )}
    </Card>
  );
}

/** Dust & scratch removal: found by itself, touched up with a brush. */
function RestoreCard() {
  const { doc, edits } = usePage();
  const { setEdits, restoring, setRestoring, working, progress, aiStatus, openSettings } = useApp();
  const photo = doc?.kind === "photo";
  const aiReady = aiStatus?.state === "ready";
  const hint = useHint("dust-scratches", "left", !!doc && photo && !!edits && !restoreIsOn(edits));
  if (!doc || !edits) return null;
  const busy = !!working || !!progress;
  const on = edits.restore > 1e-3;
  const strokes = edits.restoreStrokes.length;
  return (
    <Card
      title="Dust & scratches"
      icon={<Sparkles />}
      action={
        restoreIsOn(edits) && (
          <button type="button" className="text-[11.5px] text-muted-foreground hover:text-foreground" disabled={busy} onClick={() => (setRestoring(false), setEdits({ restore: 0, restoreStrokes: [], restoreAi: false }, "Undo dust & scratches"))}>
            Reset
          </button>
        )
      }
    >
      {hint.bubble}
      <div ref={hint.ref} className="grid gap-2">
        <SettingRow title="Remove dust and scratches" hint={photo ? "Finds specks, hairs and scratches on old photos and fills them in from around them." : "For specks and scratches on scanned photos and slides."}>
          <Switch label="Remove dust and scratches" checked={on} onChange={(v) => setEdits({ restore: v ? 0.5 : 0 }, v ? "Remove dust & scratches" : "Undo dust & scratches")} />
        </SettingRow>
        {on && (
          <div className="animate-rise grid gap-1 border-l-2 border-[var(--hairline)] pl-3">
            <span className="text-[11.5px] text-muted-foreground">How closely to look</span>
            <Slider label="How closely to look" value={edits.restore} min={0.1} max={1} step={0.05} onChange={(v) => setEdits({ restore: v }, "Dust & scratches strength")} format={(v) => (v < 0.35 ? "Obvious" : v < 0.7 ? "Normal" : "Fine")} />
            {aiReady ? (
              <SettingRow
                title={
                  <span className="flex items-center gap-1.5">
                    <Wand2 className="size-3.5 text-[var(--detect)]" /> Use AI
                  </span>
                }
                hint="Also finds cracks and tears, and fills everything in with realistic detail. Takes a few seconds."
              >
                <Switch label="Use AI" checked={edits.restoreAi} onChange={(v) => setEdits({ restoreAi: v }, v ? "AI photo restore" : "Undo AI photo restore")} />
              </SettingRow>
            ) : (
              photo && (
                <button type="button" className="justify-self-start text-left text-[11.5px] text-muted-foreground underline decoration-[var(--hairline)] underline-offset-2 hover:text-foreground" onClick={() => openSettings("scanning")}>
                  Cracks or tears? Optional AI photo restore can mend them…
                </button>
              )
            )}
          </div>
        )}
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <button type="button" className={cn(btn, restoring && "border-signal bg-signal-soft")} aria-pressed={restoring} disabled={busy} onClick={() => setRestoring(!restoring)}>
          <Brush /> {restoring ? "Touching up…" : "See & touch up"}
        </button>
        {strokes > 0 && <span className="text-[11.5px] text-muted-foreground">{plural(strokes, "touch-up")}</span>}
      </div>
      <span className="text-[11.5px] leading-snug text-muted-foreground">
        {restoring ? "Orange shows what gets filled in. Paint Fix over anything missed, Keep over detail that should stay." : "Hold “compare” to see the photo before. The scan itself stays untouched."}
      </span>
    </Card>
  );
}

const FOUND_LABEL: Record<string, string> = { bsn: "BSN", iban: "Bank number", email: "Email", phone: "Phone", birthDate: "Date of birth", manual: "Area" };

/** Hide a part of the page in every export: found sensitive text, or boxes drawn by hand. */
function RedactCard() {
  const { doc, edits } = usePage();
  const { ocr, redacting, setRedacting, findSensitive, redactFound, addRedactions, removeRedactions, skipFound, working, progress } = useApp();
  const hint = useHint("redact", "left", !!doc);
  if (!doc || !edits) return null;
  const busy = !!working || !!progress;
  const found = redactFound?.page === doc.id ? redactFound.items : [];
  const n = edits.redactions.length;
  const canFind = !!ocr?.languages.length;
  return (
    <Card
      title="Black out"
      icon={<EyeOff />}
      action={
        n > 0 ? (
          <button type="button" className="text-[11.5px] text-muted-foreground hover:text-foreground" onClick={() => void removeRedactions("all")}>
            Remove all
          </button>
        ) : undefined
      }
    >
      {hint.bubble}
      <div ref={hint.ref} className="flex flex-wrap items-center gap-2">
        <button
          type="button"
          className={btn}
          onClick={() => void findSensitive()}
          disabled={busy || !canFind}
          title={canFind ? "Look for a BSN, bank number, email address, phone number or date of birth" : "Needs Tesseract to read the page"}
        >
          <Spinner on={working === "redact-find"}>
            <ScanSearch />
          </Spinner>
          Find sensitive text
        </button>
        <button type="button" className={cn(btn, redacting && "border-signal bg-signal-soft")} aria-pressed={redacting} onClick={() => setRedacting(!redacting)} disabled={busy}>
          <PenLine /> {redacting ? "Drawing…" : "Draw boxes"}
        </button>
      </div>
      {found.length > 0 && (
        <div className="animate-rise grid gap-1.5 rounded-lg bg-signal-soft/60 p-2">
          <ul className="grid gap-1">
            {found.map((f) => (
              <li key={f.id} className="flex items-center gap-2 text-[12px]">
                <span className="w-24 shrink-0 text-muted-foreground">{FOUND_LABEL[f.kind]}</span>
                <span className="min-w-0 flex-1 truncate font-mono text-[11.5px]" title={f.text ?? ""}>
                  {f.text}
                </span>
                <button type="button" className="icon-btn size-6" title="Black this out" aria-label={`Black out ${FOUND_LABEL[f.kind]}`} onClick={() => void addRedactions([f])}>
                  <Check className="size-3.5" />
                </button>
                <button type="button" className="icon-btn size-6" title="Leave it" aria-label={`Leave ${FOUND_LABEL[f.kind]} visible`} onClick={() => skipFound(f.id)}>
                  <X className="size-3.5" />
                </button>
              </li>
            ))}
          </ul>
          <div className="flex justify-end gap-2">
            <button type="button" className="h-7 rounded-md px-2 text-[12px] hover:bg-signal-soft" onClick={() => skipFound("all")}>
              Leave all
            </button>
            <button type="button" className="h-7 rounded-md bg-primary px-2.5 text-[12px] font-medium text-primary-foreground" onClick={() => void addRedactions(found, found.length > 1 ? "Black out found text" : "Black out")}>
              Black out {found.length > 1 ? `all ${found.length}` : "it"}
            </button>
          </div>
        </div>
      )}
      <span className="text-[11.5px] leading-snug text-muted-foreground">
        {n > 0
          ? `${plural(n, "area")} blacked out. Exports have them painted over and leave them out of the searchable text; Undo still brings them back here.`
          : "Painted over in every export and left out of the searchable text. The scan itself stays untouched."}
      </span>
    </Card>
  );
}

function TextCard() {
  const { doc } = usePage();
  const { ocr, readText, turnUpright, working, progress, prefs, setPref } = useApp();
  const [copied, setCopied] = useState(false);
  const hint = useHint("read-text", "left", !!doc && !!ocr && !doc.ocrText);
  if (!doc || ocr === undefined) return null;
  const busy = !!working || !!progress;
  if (!ocr || (!ocr.languages.length && !ocr.orientation))
    return (
      <Card title="Text" icon={<FileText />}>
        <span className="text-[11.5px] leading-snug text-muted-foreground">
          To read text from pages, install Tesseract (package <span className="font-mono">tesseract</span> and a language such as <span className="font-mono">tesseract-data-eng</span>). It runs on this computer; nothing is uploaded.
        </span>
      </Card>
    );
  const lang = prefs.ocrLanguage && ocr.languages.includes(prefs.ocrLanguage) ? prefs.ocrLanguage : (ocr.languages.find((l) => l === "eng") ?? ocr.languages[0]);
  const copy = async () => {
    await navigator.clipboard.writeText(doc.ocrText ?? "");
    setCopied(true);
    toast.success("Text copied");
    window.setTimeout(() => setCopied(false), 1600);
  };
  return (
    <Card title="Text" icon={<FileText />}>
      {hint.bubble}
      <div className="flex flex-wrap items-center gap-2">
        {ocr.languages.length > 0 && (
          <button ref={hint.ref} type="button" className={btn} onClick={() => void readText()} disabled={busy}>
            <Spinner on={working === "ocr"}>
              <ScanText />
            </Spinner>
            {doc.ocrText != null ? "Read again" : "Read text"}
          </button>
        )}
        {ocr.languages.length > 1 && (
          <select aria-label="Language of the text" className="field h-8 w-auto min-w-0 py-0 font-mono text-[12px]" value={lang} onChange={(e) => setPref("ocrLanguage", e.target.value)}>
            {ocr.languages.map((l) => (
              <option key={l} value={l}>
                {l}
              </option>
            ))}
          </select>
        )}
        {ocr.orientation && (
          <button type="button" className={btn} onClick={() => void turnUpright()} disabled={busy} title="Turn the page so its text reads upright">
            <Spinner on={working === "orient"}>
              <RotateCcw />
            </Spinner>
            Turn upright
          </button>
        )}
      </div>
      {doc.ocrText != null &&
        (doc.ocrText ? (
          <div className="animate-fade relative">
            <pre className="max-h-48 overflow-y-auto rounded-lg border border-[var(--hairline)] bg-background/50 p-2.5 pr-9 font-sans text-[12px] leading-relaxed whitespace-pre-wrap">{doc.ocrText}</pre>
            <button type="button" onClick={() => void copy()} className="icon-btn absolute top-1 right-1" aria-label="Copy text" title="Copy text">
              {copied ? <Check className="size-3.5 text-signal" /> : <Copy className="size-3.5" />}
            </button>
          </div>
        ) : (
          <span className="text-[11.5px] text-muted-foreground">No text found on this page.</span>
        ))}
      {!ocr.languages.length && <span className="text-[11.5px] leading-snug text-muted-foreground">Add a Tesseract language to read text.</span>}
    </Card>
  );
}

export function PagePanel() {
  const { doc, edits } = usePage();
  const { setComparing, comparing } = useApp();
  const splitting = useApp((s) => !!s.split && s.split.page === doc?.id);
  const hint = useHint("compare", "left", !!edits && !isPristine(edits));
  if (!doc || !edits)
    return <p className="px-2 py-6 text-center text-[12.5px] text-muted-foreground">Select a page to straighten, crop or clean it up.</p>;
  return (
    <>
      {!isPristine(edits) && (
        <>
          {hint.bubble}
          <button
            ref={hint.ref}
            type="button"
            className={cn(btn, "animate-fade w-full shrink-0 justify-center", comparing && "border-signal bg-signal-soft")}
            onPointerDown={() => setComparing(true)}
            onPointerUp={() => setComparing(false)}
            onPointerLeave={() => comparing && setComparing(false)}
            onKeyDown={(e) => (e.key === " " || e.key === "Enter") && !e.repeat && setComparing(true)}
            onKeyUp={(e) => (e.key === " " || e.key === "Enter") && setComparing(false)}
            title="Hold to see the scan as it came (\\)"
          >
            <Eye /> Hold to compare with the original
          </button>
        </>
      )}
      {splitting && <ItemsCard />}
      <GeometryCard />
      <ToneCard />
      <RestoreCard />
      {!splitting && <ItemsCard />}
      <RedactCard />
      <TextCard />
    </>
  );
}
