import { useEffect, useMemo, useState } from "react";
import { FileDown, FolderOpen, Loader2, Pencil, Sparkles } from "lucide-react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  commands,
  type ExportFormat,
  type ExportMode,
  type ExportOptions,
  type PdfCompression,
  type PlannedName,
} from "@/lib/bindings";
import { cn, plural } from "@/lib/utils";
import { useApp } from "@/store";
import { SegTrack, SettingRow, Slider, Switch } from "./controls";
import { Modal } from "./Modal";
import { useHint } from "./Hint";

const TOKENS: [string, string][] = [
  ["{group}", "Document"],
  ["{YYYY-MM-DD}", "Date"],
  ["{time}", "Time"],
  ["{index}", "Number"],
  ["{page}", "Page"],
];

/** Tokens read from what's written on the pages. */
const SMART_TOKENS: [string, string][] = [
  ["{doc-date}", "Date on it"],
  ["{sender}", "Sender"],
  ["{kind}", "Kind"],
];
const SMART_NAME = "{doc-date} {sender} {kind}";
const usesSmart = (t: string) => SMART_TOKENS.some(([k]) => t.includes(k));

/** One file in the preview; with smart names, its sender can be corrected (and is remembered). */
function PlannedRow({ n, onSender }: { n: PlannedName; onSender: (key: string, name: string) => void }) {
  const [editing, setEditing] = useState(false);
  const [value, setValue] = useState(n.sender ?? "");
  return (
    <li className="grid gap-1">
      <span className="truncate" title={n.file}>
        {n.file}
      </span>
      {n.senderKey && (
        editing ? (
          <form
            className="flex items-center gap-1.5 font-sans"
            onSubmit={(e) => {
              e.preventDefault();
              onSender(n.senderKey!, value);
              setEditing(false);
            }}
          >
            <input autoFocus className="field h-7 min-w-0 flex-1 py-0 text-[12px]" value={value} aria-label="Sender name" onChange={(e) => setValue(e.target.value)} onKeyDown={(e) => e.key === "Escape" && (e.stopPropagation(), setEditing(false))} />
            <button type="submit" className="h-7 rounded-md bg-primary px-2.5 text-[12px] font-medium text-primary-foreground">
              Remember
            </button>
          </form>
        ) : (
          <button type="button" className="flex w-fit items-center gap-1 font-sans text-[11.5px] hover:text-foreground" onClick={() => (setValue(n.sender ?? ""), setEditing(true))}>
            Sender: {n.sender} <Pencil className="size-3" aria-label="Correct the sender" />
          </button>
        )
      )}
    </li>
  );
}

const PAGE_SIZES = [
  ["auto", "Same as the scan"],
  ["a4", "A4"],
  ["letter", "Letter"],
  ["a5", "A5"],
] as const;

function Field({
  label,
  children,
  hint,
}: {
  label: string;
  children: React.ReactNode;
  hint?: React.ReactNode;
}) {
  return (
    <div className="grid gap-1.5">
      <span className="text-[12.5px] font-medium">{label}</span>
      {children}
      {hint && (
        <small className="text-[11.5px] leading-snug text-muted-foreground">
          {hint}
        </small>
      )}
    </div>
  );
}

export function ExportDialog() {
  const {
    exportOpen,
    setExportOpen,
    prefs,
    setPref,
    session,
    selectedPage,
    exporting,
    runExport,
    cancelExport,
    exportGroups,
    ocr,
    learnSender,
  } = useApp();
  const o = prefs.exportOptions;
  const set = (patch: Partial<ExportOptions>) =>
    setPref("exportOptions", { ...o, ...patch });
  const setPdf = (patch: Partial<ExportOptions["pdf"]>) =>
    set({ pdf: { ...o.pdf, ...patch } });
  const [names, setNames] = useState<PlannedName[]>([]);
  const smart = usesSmart(o.filenameTemplate);
  const smartHint = useHint("smart-names", "top", exportOpen && !smart);
  const unread = smart ? names.filter((n) => n.unread).length : 0;
  const canRead = !!ocr?.languages.length;
  const [folder, setFolder] = useState<string | null>(prefs.exportFolder);

  const groups = useMemo(
    () => (exportOpen ? exportGroups() : []),
    [exportOpen, exportGroups, prefs.exportScope, session, selectedPage],
  ); // eslint-disable-line react-hooks/exhaustive-deps
  const pages =
    session?.groups
      .filter((g) => groups.includes(g.id))
      .reduce((n, g) => n + g.pages.length, 0) ?? 0;
  const multi = o.format === "pdf" || o.format === "tiff";
  const current = session?.groups.find(
    (g) => selectedPage && g.pages.includes(selectedPage),
  );

  useEffect(() => {
    if (!exportOpen) return;
    if (!prefs.exportFolder)
      void commands.defaultExportFolder().then((f) => setFolder(f));
    else setFolder(prefs.exportFolder);
  }, [exportOpen, prefs.exportFolder]);

  useEffect(() => {
    if (!exportOpen) return;
    let alive = true;
    const t = window.setTimeout(
      () =>
        void commands.exportPlan(groups, o, prefs.senders).then((n) => alive && setNames(n)),
      120,
    );
    return () => {
      alive = false;
      window.clearTimeout(t);
    };
  }, [exportOpen, groups, o, prefs.senders]);

  const chooseFolder = async () => {
    const picked = await openDialog({
      directory: true,
      defaultPath: folder ?? undefined,
      title: "Export to folder",
    });
    if (typeof picked === "string") setPref("exportFolder", picked);
  };
  const insertToken = (t: string) =>
    set({
      filenameTemplate: (
        o.filenameTemplate +
        (o.filenameTemplate.endsWith("_") || !o.filenameTemplate ? "" : "_") +
        t
      ).slice(0, 120),
    });
  const busy = !!exporting;
  const close = () => !busy && setExportOpen(false);

  return (
    <Modal
      open={exportOpen}
      onClose={close}
      labelledBy="export-title"
      className="relative grid max-h-[calc(100vh-48px)] w-full max-w-[760px] grid-rows-[auto_1fr_auto] overflow-hidden"
    >
      <div className="flex items-start gap-3 px-6 pt-6 pb-4">
        <span className="grid size-10 shrink-0 place-items-center rounded-xl bg-signal-soft text-signal">
          <FileDown className="size-5" />
        </span>
        <div className="grid gap-0.5">
          <h2
            id="export-title"
            className="font-heading text-[22px] leading-tight font-semibold"
          >
            Export <span className="text-signal">{plural(pages, "page")}</span>
          </h2>
          <p className="text-[12.5px] text-muted-foreground">
            Edits are applied at full resolution. Your scans in Scannix stay as
            they are.
          </p>
        </div>
      </div>

      <div
        className="grid gap-4 overflow-y-auto px-6 pb-4"
        onKeyDown={(e) =>
          e.key === "Enter" &&
          (e.ctrlKey || e.metaKey) &&
          !busy &&
          void runExport()
        }
      >
        <div
          className={cn(
            "grid gap-4",
            o.format === "pdf" && "grid-cols-[1fr_1fr] items-start",
          )}
        >
          <div className="grid gap-4">
            <Field label="What">
              <SegTrack
                label="What to export"
                value={
                  prefs.exportScope === "current" && current ? "current" : "all"
                }
                onChange={(v) => setPref("exportScope", v)}
                options={[
                  {
                    value: "all",
                    label: `All documents (${session?.groups.filter((g) => g.pages.length).length ?? 0})`,
                  },
                  {
                    value: "current",
                    label: current ? current.name : "This document",
                    disabled: !current,
                    title: current ? undefined : "Select a page first",
                  },
                ]}
              />
            </Field>

            <Field label="Format">
              <SegTrack<ExportFormat>
                label="Format"
                value={o.format}
                onChange={(format) => set({ format })}
                options={[
                  { value: "pdf", label: "PDF" },
                  { value: "tiff", label: "TIFF" },
                  { value: "png", label: "PNG" },
                  { value: "jpeg", label: "JPEG" },
                  { value: "webp", label: "WebP" },
                ]}
              />
            </Field>

            {multi ? (
              <Field label="Files">
                <SegTrack<ExportMode>
                  label="Files"
                  value={o.mode}
                  onChange={(mode) => set({ mode })}
                  options={[
                    {
                      value: "perGroup",
                      label: "Per document",
                      title: "One file for each document",
                    },
                    {
                      value: "merged",
                      label: "All in one",
                      title: "Every document in one file",
                    },
                    {
                      value: "perPage",
                      label: "Per page",
                      title: "One file for each page",
                    },
                  ]}
                />
              </Field>
            ) : (
              <p className="-mt-1 text-[11.5px] text-muted-foreground">
                {o.format.toUpperCase()} holds one page per file, so every page
                becomes its own image.
              </p>
            )}

            {o.format === "jpeg" && (
              <Field label="JPEG quality">
                <Slider
                  label="JPEG quality"
                  value={o.quality}
                  min={40}
                  max={100}
                  step={5}
                  onChange={(v) => set({ quality: v })}
                  format={(v) => `${v}%`}
                />
              </Field>
            )}
          </div>
          {o.format === "pdf" && (
            <div className="animate-fade grid gap-3 rounded-[10px] border border-[var(--hairline)] p-3.5">
              <Field
                label="Image quality"
                hint={
                  o.pdf.compression === "ccitt"
                    ? "Pure black ink on white, like a fax. Tiny files for text; not for photos."
                    : o.pdf.compression === "lossless"
                      ? "Every pixel kept exactly. Large files."
                      : "Small files that look like the scan."
                }
              >
                <SegTrack<PdfCompression>
                  label="Image quality"
                  value={o.pdf.compression}
                  onChange={(compression) => setPdf({ compression })}
                  options={[
                    { value: "jpeg", label: "Standard" },
                    { value: "lossless", label: "Lossless" },
                    { value: "ccitt", label: "Black & white" },
                  ]}
                />
              </Field>
              {o.pdf.compression === "jpeg" && (
                <Slider
                  label="JPEG quality"
                  value={o.pdf.jpegQuality}
                  min={40}
                  max={100}
                  step={5}
                  onChange={(v) => setPdf({ jpegQuality: v })}
                  format={(v) => `${v}%`}
                />
              )}
              <div className="flex items-center justify-between gap-3">
                <label htmlFor="pdf-size" className="text-[13px]">
                  Page size
                </label>
                <select
                  id="pdf-size"
                  className="field w-40"
                  value={o.pdf.pageSize.kind}
                  onChange={(e) =>
                    setPdf({
                      pageSize: {
                        kind: e.target.value,
                      } as ExportOptions["pdf"]["pageSize"],
                    })
                  }
                >
                  {PAGE_SIZES.map(([v, l]) => (
                    <option key={v} value={v}>
                      {l}
                    </option>
                  ))}
                </select>
              </div>
              {ocr && ocr.languages.length > 0 && (
                <SettingRow
                  title="Searchable text"
                  hint="Reads every page with Tesseract so you can search and copy. Takes longer."
                >
                  <Switch
                    label="Searchable text"
                    checked={o.pdf.ocrTextLayer}
                    onChange={(v) => setPdf({ ocrTextLayer: v })}
                  />
                </SettingRow>
              )}
              {o.mode === "merged" && groups.length > 1 && (
                <SettingRow
                  title="A bookmark per document"
                  hint="Jump between documents in your PDF reader."
                >
                  <Switch
                    label="A bookmark per document"
                    checked={o.pdf.bookmarksPerGroup}
                    onChange={(v) => setPdf({ bookmarksPerGroup: v })}
                  />
                </SettingRow>
              )}
            </div>
          )}
        </div>

        <div className="grid grid-cols-2 items-start gap-4">
          <Field label="File name">
            <input
              className="field font-mono text-[12.5px]"
              value={o.filenameTemplate}
              maxLength={120}
              aria-label="File name template"
              onChange={(e) => set({ filenameTemplate: e.target.value })}
            />
            <div className="flex flex-wrap gap-1.5">
              {TOKENS.map(([t, l]) => (
                <button
                  key={t}
                  type="button"
                  onClick={() => insertToken(t)}
                  className="rounded-full bg-foreground/[0.06] px-2.5 py-1 text-[11.5px] transition-colors hover:bg-signal-soft"
                  title={`Add ${t}`}
                >
                  + {l}
                </button>
              ))}
            </div>
            <div ref={smartHint.ref} className="flex flex-wrap items-center gap-1.5">
              <span className="text-[11.5px] text-muted-foreground">From the text:</span>
              {SMART_TOKENS.map(([t, l]) => (
                <button
                  key={t}
                  type="button"
                  onClick={() => insertToken(t)}
                  className="rounded-full bg-detect/10 px-2.5 py-1 text-[11.5px] transition-colors hover:bg-signal-soft"
                  title={`Add ${t}`}
                >
                  + {l}
                </button>
              ))}
              {o.filenameTemplate !== SMART_NAME && (
                <button
                  type="button"
                  onClick={() => set({ filenameTemplate: SMART_NAME })}
                  className="flex items-center gap-1 rounded-full px-2 py-1 text-[11.5px] text-signal transition-colors hover:bg-signal-soft"
                  title={SMART_NAME}
                >
                  <Sparkles className="size-3" /> Smart name
                </button>
              )}
            </div>
            {smartHint.bubble}
            {smart && (unread > 0 || !canRead) && (
              <p className="text-[11.5px] leading-snug text-muted-foreground">
                {!canRead
                  ? "Smart names read the pages with Tesseract, which isn't installed: they fall back to today's date and “Document”."
                  : `${plural(unread, "file")} ${unread === 1 ? "has" : "have"} no read text yet: the pages are read during the export, so the names below can still change.`}
              </p>
            )}
            {names.length > 0 && (
              <ul
                className="grid gap-0.5 rounded-lg bg-foreground/[0.03] px-2.5 py-2 font-mono text-[11.5px] text-muted-foreground"
                aria-label="Files that will be written"
              >
                {names.slice(0, 3).map((n) => (
                  <PlannedRow key={n.file + (n.sender ?? "")} n={n} onSender={learnSender} />
                ))}
                {names.length > 3 && (
                  <li className="font-sans">
                    and {plural(names.length - 3, "more file")}
                  </li>
                )}
              </ul>
            )}
          </Field>

          <Field
            label="Folder"
            hint="Files with the same name are kept: new ones get a number."
          >
            <div className="flex min-w-0 items-center gap-2">
              <span
                className="field flex min-w-0 flex-1 items-center truncate font-mono text-[12px]"
                title={folder ?? ""}
              >
                {folder ?? "…"}
              </span>
              <button
                type="button"
                onClick={() => void chooseFolder()}
                className="flex h-9 shrink-0 items-center gap-1.5 rounded-lg border border-[var(--hairline)] px-3 text-[12.5px] transition-colors hover:bg-signal-soft"
              >
                <FolderOpen className="size-3.5 text-muted-foreground" />{" "}
                Change…
              </button>
            </div>
          </Field>
        </div>
      </div>

      <div className="flex items-center gap-3 border-t border-[var(--hairline)] bg-foreground/[0.02] px-6 py-3.5">
        {busy ? (
          <>
            <div
              className="grid min-w-0 flex-1 gap-1.5"
              role="status"
              aria-live="polite"
            >
              <span className="text-[12.5px] tabular-nums">
                {exporting!.pages
                  ? `Page ${Math.min(exporting!.done + 1, exporting!.pages)} of ${exporting!.pages}`
                  : "Getting ready…"}
              </span>
              <div className="h-1.5 overflow-hidden rounded-full bg-foreground/[0.08]">
                <div
                  className={cn(
                    "h-full rounded-full bg-signal transition-[width] duration-500",
                    !exporting!.pages && "animate-breathe",
                  )}
                  style={{
                    width: `${exporting!.pages ? Math.max(2, (exporting!.done / exporting!.pages) * 100) : 30}%`,
                  }}
                />
              </div>
            </div>
            <button
              type="button"
              onClick={cancelExport}
              className="flex h-10 items-center rounded-lg border border-[var(--hairline)] px-4 text-sm hover:bg-foreground/[0.05]"
            >
              Stop
            </button>
          </>
        ) : (
          <>
            <span className="hidden flex-1 text-[11.5px] text-muted-foreground sm:block">
              Ctrl Shift E exports again with these settings.
            </span>
            <button
              type="button"
              onClick={close}
              className="ml-auto flex h-10 items-center rounded-lg px-4 text-sm hover:bg-foreground/[0.05]"
            >
              Cancel
            </button>
            <button
              type="button"
              data-autofocus
              disabled={!pages || !folder}
              onClick={() => void runExport()}
              className="cta-glow flex h-10 items-center gap-2 rounded-lg bg-primary px-5 text-sm font-medium text-primary-foreground disabled:opacity-50"
            >
              {busy ? (
                <Loader2 className="size-4 animate-spin" />
              ) : (
                <FileDown className="size-4" />
              )}{" "}
              Export
              <kbd className="rounded-[4px] bg-black/15 px-1.5 py-px font-mono text-[10.5px] font-normal">
                Ctrl ↵
              </kbd>
            </button>
          </>
        )}
      </div>
    </Modal>
  );
}
