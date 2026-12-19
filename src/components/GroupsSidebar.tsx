import { useState } from "react";
import { ChevronRight, FileStack, Plus, RotateCcw, SquareDashed, Trash2, X } from "lucide-react";
import { commands, type DocumentGroup, type PageDocument } from "@/lib/bindings";
import { cn, pageUrl } from "@/lib/utils";
import { useApp } from "@/store";

function Thumb({ page, index, selected, onClick }: { page: PageDocument; index: number; selected: boolean; onClick: () => void }) {
  const deletePage = useApp((s) => s.deletePage);
  const scanning = useApp((s) => !!s.progress);
  const portrait = page.edits.quarterTurns % 2 === 0 ? page.heightPx >= page.widthPx : page.widthPx >= page.heightPx;
  return (
    <button
      type="button"
      onClick={onClick}
      title={`Page ${index + 1}${page.side === "back" ? " (back)" : ""}`}
      className={cn(
        "group/thumb relative overflow-hidden rounded-[7px] bg-[var(--viewport)] outline-offset-2 transition-[box-shadow,transform] duration-150",
        "shadow-[0_0_0_1px_var(--hairline)] hover:-translate-y-px",
        selected && "shadow-[0_0_0_2px_var(--signal),0_6px_16px_-8px_var(--signal)]",
        portrait ? "aspect-[210/297]" : "aspect-[297/210]",
      )}
    >
      <img src={pageUrl(page.id, "thumb", page.edits.quarterTurns)} alt={`Page ${index + 1}`} draggable={false} className="animate-blip size-full object-contain" loading="lazy" />
      <span className="absolute bottom-1 left-1 rounded-[4px] bg-black/55 px-1 font-mono text-[10px] leading-4 text-white tabular-nums">{index + 1}</span>
      {!scanning && (
        <span
          role="button"
          tabIndex={-1}
          aria-label={`Delete page ${index + 1}`}
          title="Delete page (Delete)"
          onClick={(e) => {
            e.stopPropagation();
            void deletePage(page.id);
          }}
          className="absolute top-1 right-1 grid size-5 place-items-center rounded-[5px] bg-black/60 text-white opacity-0 transition-opacity group-hover/thumb:opacity-100 hover:bg-red-600"
        >
          <X className="size-3" />
        </span>
      )}
    </button>
  );
}

function GroupCard({ group, active, pages }: { group: DocumentGroup; active: boolean; pages: PageDocument[] }) {
  const { selectedPage, selectPage, edit } = useApp();
  const [open, setOpen] = useState(true);
  const [renaming, setRenaming] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);

  const commit = (name: string) => {
    setRenaming(false);
    if (name.trim() && name.trim() !== group.name) void edit(() => commands.renameGroup(group.id, name));
  };

  return (
    <section
      className={cn(
        "group/card glass-card animate-rise relative overflow-hidden transition-[border-color,box-shadow] duration-150",
        active && "border-[color-mix(in_oklch,var(--signal)_45%,transparent)]",
      )}
    >
      {active && <span className="absolute top-3 bottom-3 left-0 w-[3px] rounded-r-full bg-signal" aria-hidden />}
      <header className="flex h-10 items-center gap-1.5 pr-2 pl-2" onClick={() => !active && void edit(() => commands.setActiveGroup(group.id))}>
        <button
          type="button"
          className="icon-btn size-6"
          aria-label={open ? "Collapse" : "Expand"}
          onClick={(e) => {
            e.stopPropagation();
            setOpen((o) => !o);
          }}
        >
          <ChevronRight className={cn("size-3.5 transition-transform duration-200", open && "rotate-90")} />
        </button>
        {renaming ? (
          <input
            autoFocus
            defaultValue={group.name}
            aria-label="Group name"
            className="field h-7 min-w-0 flex-1 px-1.5"
            onClick={(e) => e.stopPropagation()}
            onBlur={(e) => commit(e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") commit(e.currentTarget.value);
              if (e.key === "Escape") setRenaming(false);
            }}
          />
        ) : (
          <span
            className={cn("min-w-0 flex-1 truncate text-[13px]", active ? "font-medium" : "text-muted-foreground")}
            onDoubleClick={(e) => {
              e.stopPropagation();
              setRenaming(true);
            }}
            title="Double-click to rename"
          >
            {group.name}
          </span>
        )}
        {confirmDelete ? (
          <button
            type="button"
            autoFocus
            onBlur={() => setConfirmDelete(false)}
            onClick={(e) => {
              e.stopPropagation();
              void edit(() => commands.deleteGroup(group.id));
            }}
            className="rounded-[6px] bg-destructive/12 px-2 py-0.5 text-[11.5px] font-medium text-destructive"
          >
            Delete{pages.length ? ` ${pages.length}` : ""}?
          </button>
        ) : (
          <>
            <button
              type="button"
              aria-label={`Delete ${group.name}`}
              title="Delete group"
              onClick={(e) => {
                e.stopPropagation();
                setConfirmDelete(true);
              }}
              className="icon-btn size-6 opacity-0 group-hover/card:opacity-100 focus-visible:opacity-100 hover:!text-destructive"
            >
              <Trash2 className="size-3.5" />
            </button>
            <span className={cn("rounded-full px-2 py-px font-mono text-[11px] tabular-nums", active ? "bg-signal-soft text-foreground" : "bg-foreground/[.06] text-muted-foreground")}>
              {pages.length}
            </span>
          </>
        )}
      </header>
      {open && (
        <div className="px-2.5 pb-2.5">
          {pages.length ? (
            <div className="grid grid-cols-2 gap-2">
              {pages.map((p, i) => (
                <Thumb key={p.id} page={p} index={i} selected={p.id === selectedPage} onClick={() => selectPage(p.id)} />
              ))}
            </div>
          ) : (
            <div className="grid place-items-center gap-1 rounded-[8px] border border-dashed border-[var(--hairline)] py-4 text-center text-[11.5px] text-muted-foreground">
              <FileStack className="size-4 opacity-60" />
              {active ? "New scans land here" : "Empty"}
            </div>
          )}
        </div>
      )}
    </section>
  );
}

function SkippedBlanks({ pages }: { pages: PageDocument[] }) {
  const edit = useApp((s) => s.edit);
  const [open, setOpen] = useState(false);
  if (!pages.length) return null;
  return (
    <section className="glass-card animate-rise overflow-hidden border-dashed">
      <button type="button" className="flex h-10 w-full items-center gap-2 px-3 text-left" onClick={() => setOpen((o) => !o)}>
        <SquareDashed className="size-4 text-muted-foreground" />
        <span className="flex-1 text-[13px] text-muted-foreground">Skipped blanks</span>
        <span className="rounded-full bg-amber-500/15 px-2 py-px font-mono text-[11px] text-amber-700 tabular-nums dark:text-amber-300">{pages.length}</span>
        <ChevronRight className={cn("size-3.5 text-muted-foreground transition-transform duration-200", open && "rotate-90")} />
      </button>
      {open && (
        <div className="grid gap-2 px-2.5 pb-2.5">
          <p className="text-[11px] leading-snug text-muted-foreground">Set aside as blank. Put one back if it isn't.</p>
          <div className="grid grid-cols-2 gap-2">
            {pages.map((p) => (
              <div key={p.id} className="group/blank relative aspect-[210/297] overflow-hidden rounded-[7px] bg-[var(--viewport)] shadow-[0_0_0_1px_var(--hairline)]">
                <img src={pageUrl(p.id, "thumb", p.edits.quarterTurns)} alt={`Blank ${p.side === "back" ? "back" : "front"} side`} className="size-full object-contain opacity-80" draggable={false} />
                <button
                  type="button"
                  onClick={() => void edit(() => commands.restoreBlank(p.id))}
                  className="absolute inset-x-1 bottom-1 flex h-6 items-center justify-center gap-1 rounded-[5px] bg-black/60 text-[11px] text-white transition-colors hover:bg-black/80"
                >
                  <RotateCcw className="size-3" /> Restore
                </button>
              </div>
            ))}
          </div>
        </div>
      )}
    </section>
  );
}

export function GroupsSidebar() {
  const { session, edit } = useApp();
  if (!session) return <aside className="w-[230px] shrink-0" />;
  const byId = new Map(session.pages.map((p) => [p.id, p]));
  const pagesOf = (ids: string[]) => ids.map((id) => byId.get(id)).filter((p): p is PageDocument => !!p);
  return (
    <aside className="flex w-[230px] shrink-0 flex-col gap-2">
      <div className="flex items-center px-1 pt-1">
        <h2 className="eyebrow">Documents</h2>
      </div>
      <div className="-mr-1 flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto pr-1 pb-1">
        {session.groups.map((g) => (
          <GroupCard key={g.id} group={g} active={g.id === session.activeGroup} pages={pagesOf(g.pages)} />
        ))}
        <SkippedBlanks pages={pagesOf(session.skippedBlanks)} />
      </div>
      <button
        type="button"
        onClick={() => void edit(() => commands.createGroup(null))}
        className="glass-card flex h-10 shrink-0 items-center justify-center gap-2 text-[13px] transition-colors hover:border-[color-mix(in_oklch,var(--signal)_45%,transparent)] hover:bg-signal-soft"
        title="New group (Ctrl G)"
      >
        <Plus className="size-4 text-signal" /> New group
      </button>
    </aside>
  );
}
