import { useEffect, useMemo, useRef, useState } from "react";
import { ArchiveX, ArrowLeft, FolderOpen, Library, Search, X } from "lucide-react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { toast } from "sonner";
import { commands, type LibraryEntry } from "@/lib/bindings";
import { cn, plural } from "@/lib/utils";
import { useApp } from "@/store";
import { useHint } from "./Hint";

/** Kinds in the order of the filter chips, with their category colour. */
const KINDS: { kind: string; label: string; colour: string }[] = [
  { kind: "Invoice", label: "Invoices", colour: "var(--signal)" },
  { kind: "Receipt", label: "Receipts", colour: "oklch(0.74 0.15 75)" },
  { kind: "Letter", label: "Letters", colour: "var(--detect)" },
  { kind: "Photo", label: "Photos", colour: "oklch(0.66 0.16 300)" },
  { kind: "Document", label: "Documents", colour: "oklch(0.62 0.02 250)" },
];
const colourOf = (kind: string) => KINDS.find((k) => k.kind === kind)?.colour ?? KINDS[4].colour;

const thumbUrl = (id: string) => convertFileSrc(`library/${id}`, "scannix");

const fmt = (d: Date) => (Number.isNaN(d.getTime()) ? "" : d.toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" }));

/** The date on the document when one was read, else the day it was saved (marked as such). */
function dateLine(e: LibraryEntry): { text: string; title: string } {
  const saved = fmt(new Date(e.exported));
  if (e.docDate) return { text: fmt(new Date(`${e.docDate}T12:00:00`)), title: `Date on the document · saved ${saved}` };
  return { text: `Saved ${saved}`, title: `Exported on ${saved}` };
}

/** The part of the file name that tells it apart: without the title it starts with. */
function nameTail(name: string, title: string) {
  if (name.toLowerCase().startsWith(title.toLowerCase()) && name.length > title.length + 1) return name.slice(title.length).replace(/^[\s_-]+/, "");
  return name;
}

/** The snippet with the search words marked. */
function Marked({ text, words }: { text: string; words: string[] }) {
  if (!words.length) return <>{text}</>;
  const re = new RegExp(`(${words.map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|")})`, "gi");
  return (
    <>
      {text.split(re).map((part, i) =>
        i % 2 ? (
          <mark key={i} className="rounded-sm bg-signal-soft text-foreground">
            {part}
          </mark>
        ) : (
          part
        ),
      )}
    </>
  );
}

function Card({ e, index, words, onForget }: { e: LibraryEntry; index: number; words: string[]; onForget: (e: LibraryEntry) => void }) {
  const title = e.sender ?? e.document;
  const date = dateLine(e);
  const open = () => void commands.libraryOpen(e.id).catch((err) => toast.error(String(err)));
  const reveal = () => void commands.libraryReveal(e.id).catch((err) => toast.error(String(err)));
  const [broken, setBroken] = useState(false);
  return (
    <li className="animate-rise group relative" style={{ animationDelay: `${Math.min(index, 12) * 30}ms` }}>
      <button
        type="button"
        onClick={open}
        className="glass-card grid w-full gap-2.5 rounded-2xl p-2.5 text-left transition-[transform,box-shadow] hover:-translate-y-0.5 focus-visible:-translate-y-0.5"
        title={`Open ${e.name}`}
      >
        <span className="relative grid aspect-[4/3] place-items-center overflow-hidden rounded-xl bg-foreground/[0.05]">
          {!broken ? (
            <img src={thumbUrl(e.id)} alt="" loading="lazy" className="size-full object-cover object-top" onError={() => setBroken(true)} draggable={false} />
          ) : (
            <Library className="size-6 text-muted-foreground" aria-hidden />
          )}
          {e.pages > 1 && <span className="frost-float absolute right-1.5 bottom-1.5 rounded-md px-1.5 py-0.5 text-[10.5px] tabular-nums">{e.pages} pages</span>}
        </span>
        <span className="grid min-w-0 gap-1 px-0.5">
          <span className="flex items-center gap-1.5 text-[11px] text-muted-foreground">
            <span className="size-[0.55rem] shrink-0 rounded-full" style={{ background: colourOf(e.kind), boxShadow: `0 0 0 3px color-mix(in oklch, ${colourOf(e.kind)} 18%, transparent)` }} aria-hidden />
            {e.kind !== "Document" && <span className="ml-0.5">{e.kind}</span>}
            <span className="ml-auto tabular-nums" title={date.title}>
              {date.text}
            </span>
          </span>
          <span className="truncate text-[13px] font-medium" title={e.name}>
            {title}
          </span>
          <span className="truncate font-mono text-[11px] text-muted-foreground" title={e.path}>
            {nameTail(e.name, title)}
          </span>
          {e.snippet && (
            <span className="line-clamp-2 text-[11.5px] leading-snug text-muted-foreground">
              <Marked text={e.snippet} words={words} />
            </span>
          )}
        </span>
      </button>
      <span className="absolute top-4 right-4 flex gap-2 opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100">
        <button type="button" className="frost-float grid size-7 place-items-center rounded-lg" title="Show in folder" aria-label={`Show ${e.name} in its folder`} onClick={reveal}>
          <FolderOpen className="size-3.5" />
        </button>
        <button type="button" className="frost-float grid size-7 place-items-center rounded-lg" title="Take out of the library (the file stays)" aria-label={`Take ${e.name} out of the library`} onClick={() => onForget(e)}>
          <ArchiveX className="size-3.5" />
        </button>
      </span>
    </li>
  );
}

function Empty({ searching, kindLabel, onClear, onBack }: { searching: boolean; kindLabel: string | null; onClear: () => void; onBack: () => void }) {
  return (
    <div className="grid flex-1 place-items-center">
      <div className="animate-rise grid max-w-sm justify-items-center gap-4 text-center">
        <svg width="148" height="104" viewBox="0 0 148 104" aria-hidden className="text-muted-foreground">
          {[0, 1, 2].map((i) => (
            <g key={i} transform={`translate(${18 + i * 40} ${i === 1 ? 10 : 22})`}>
              <rect width="34" height="46" rx="6" fill="var(--card)" stroke="var(--hairline)" />
              <rect x="7" y="9" width="18" height="3" rx="1.5" fill="currentColor" opacity="0.35" />
              <rect x="7" y="16" width="20" height="2.5" rx="1.25" fill="currentColor" opacity="0.25" />
              <rect x="7" y="22" width="14" height="2.5" rx="1.25" fill="currentColor" opacity="0.25" />
              <circle cx="27" cy="38" r="3" fill={KINDS[i].colour} />
            </g>
          ))}
          <rect x="14" y="84" width="120" height="5" rx="2.5" fill="var(--signal)" className="animate-breathe" />
        </svg>
        <div className="grid gap-1.5">
          <h2 className="font-heading text-2xl font-semibold text-balance">
            {searching ? (
              kindLabel ? `No ${kindLabel.toLowerCase()} match` : "Nothing matches"
            ) : (
              <>
                Your <span className="text-signal">exports</span> land here.
              </>
            )}
          </h2>
          <p className="text-sm text-muted-foreground">
            {searching
              ? "Try fewer or other words: the library searches file names, senders, kinds and the text read from the pages."
              : "Every file you export is kept in this list with its text, sender and date, so you can find it again. The files stay where you saved them."}
          </p>
        </div>
        <button type="button" onClick={searching ? onClear : onBack} className="flex h-9 items-center gap-1.5 rounded-lg border border-[var(--hairline)] px-3 text-[12.5px] transition-colors hover:bg-signal-soft">
          {searching ? (
            <>
              <X className="size-3.5 text-muted-foreground" /> {kindLabel ? "Clear the search and show all kinds" : "Clear the search"}
            </>
          ) : (
            <>
              <ArrowLeft className="size-3.5 text-muted-foreground" /> Back to scanning
            </>
          )}
        </button>
      </div>
    </div>
  );
}

/** Every exported file: search, filter by kind, open or show in its folder (Ctrl L). */
export function LibraryView() {
  const { setLibraryOpen } = useApp();
  const [query, setQuery] = useState("");
  const [kind, setKind] = useState<string | null>(null);
  const [all, setAll] = useState<LibraryEntry[] | null>(null);
  const search = useRef<HTMLInputElement>(null);
  const hint = useHint("library-search", "bottom", !!all?.length);

  useEffect(() => {
    let alive = true;
    const t = window.setTimeout(() => {
      void commands.libraryList(query, null).then(
        (r) => alive && setAll(r),
        (e) => toast.error(String(e)),
      );
    }, query ? 160 : 0);
    return () => {
      alive = false;
      window.clearTimeout(t);
    };
  }, [query]);

  useEffect(() => {
    search.current?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (document.querySelector("[role=dialog]")) return;
      if (e.key === "Escape") {
        e.preventDefault();
        // The first Esc clears a search, the next goes back.
        if (search.current && document.activeElement === search.current && search.current.value) {
          setQuery("");
          return;
        }
        setLibraryOpen(false);
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
        e.preventDefault();
        search.current?.focus();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [setLibraryOpen]);

  const counts = useMemo(() => {
    const c: Record<string, number> = {};
    for (const e of all ?? []) c[e.kind] = (c[e.kind] ?? 0) + 1;
    return c;
  }, [all]);
  // Forgotten files leave the list at once; they're only dropped when the Undo toast closes.
  const [hidden, setHidden] = useState<string[]>([]);
  const shown = (all ?? []).filter((e) => (!kind || e.kind === kind) && !hidden.includes(e.id));
  const words = query.split(/\s+/).filter(Boolean);
  const kindsPresent = KINDS.filter((k) => counts[k.kind] || k.kind === kind);
  const clear = () => {
    setQuery("");
    setKind(null);
    search.current?.focus();
  };

  const forget = (e: LibraryEntry) => {
    setHidden((h) => [...h, e.id]);
    let undone = false;
    toast(`${e.name} is out of the library`, {
      description: "The file itself stays where it is.",
      action: {
        label: "Undo",
        onClick: () => {
          undone = true;
          setHidden((h) => h.filter((x) => x !== e.id));
        },
      },
      onAutoClose: () => void drop(),
      onDismiss: () => void drop(),
    });
    async function drop() {
      if (undone) return;
      try {
        await commands.libraryForget(e.id);
        setAll((a) => a?.filter((x) => x.id !== e.id) ?? null);
      } catch (err) {
        toast.error(String(err));
      } finally {
        setHidden((h) => h.filter((x) => x !== e.id));
      }
    }
  };

  return (
    <main className="glass-card animate-fade relative flex min-w-0 flex-1 flex-col gap-4 overflow-hidden rounded-2xl border border-[var(--hairline)] p-5">
      <div className="flex flex-wrap items-end gap-x-6 gap-y-3">
        <div className="grid gap-1">
          <span className="eyebrow">Library</span>
          <h1 className="font-heading text-3xl font-semibold">
            <span className="tabular-nums">{all ? plural(shown.length, "file") : "…"}</span>
            {query && <span className="text-muted-foreground"> found</span>}
          </h1>
        </div>
        <label ref={hint.ref} className="field library-search ml-auto flex h-10 w-full max-w-md items-center gap-2 px-3">
          <Search className="size-4 shrink-0 text-muted-foreground" aria-hidden />
          <input
            ref={search}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Search names, senders and text"
            aria-label="Search the library"
            className="min-w-0 flex-1 bg-transparent text-sm outline-none"
          />
          {query && (
            <button type="button" className="icon-btn size-6" aria-label="Clear the search" onClick={() => (setQuery(""), search.current?.focus())}>
              <X className="size-3.5" />
            </button>
          )}
        </label>
        {hint.bubble}
        <button type="button" onClick={() => setLibraryOpen(false)} className="flex h-10 items-center gap-1.5 rounded-lg border border-[var(--hairline)] px-3 text-[12.5px] transition-colors hover:bg-signal-soft" title="Back to scanning (Esc)">
          <ArrowLeft className="size-3.5 text-muted-foreground" /> Back to scanning
        </button>
      </div>

      {kindsPresent.length > 1 && (
        <div className="flex flex-wrap gap-1.5" role="group" aria-label="Show only">
          {[{ kind: null as string | null, label: "All", colour: "" }, ...kindsPresent].map((k) => {
            const on = kind === k.kind;
            return (
              <button
                key={k.label}
                type="button"
                aria-pressed={on}
                onClick={() => setKind(k.kind)}
                className={cn("flex items-center gap-1.5 rounded-full px-2.5 py-1 text-xs transition-colors", on ? "bg-signal-soft font-medium text-foreground" : "bg-foreground/[0.05] text-muted-foreground hover:bg-signal-soft")}
              >
                {k.colour && <span className="size-2 rounded-full" style={{ background: k.colour }} aria-hidden />}
                {k.label}
                <span className="tabular-nums opacity-70">{k.kind ? (counts[k.kind] ?? 0) : all!.length}</span>
              </button>
            );
          })}
        </div>
      )}

      {all && shown.length === 0 ? (
        <Empty searching={!!query || !!kind} kindLabel={KINDS.find((k) => k.kind === kind)?.label ?? null} onClear={clear} onBack={() => setLibraryOpen(false)} />
      ) : (
        <ul className="grid min-h-0 flex-1 auto-rows-max grid-cols-[repeat(auto-fill,minmax(200px,1fr))] gap-3 overflow-y-auto pr-1 pb-2" aria-label="Exported files">
          {shown.map((e, i) => (
            <Card key={e.id} e={e} index={i} words={words} onForget={forget} />
          ))}
        </ul>
      )}
    </main>
  );
}
