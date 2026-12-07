import type { ReactNode } from "react";
import { useStudio, type ViewId } from "../studio";
import { VIEWS } from "../studio";
import { cx } from "./ui";

function Icon({ children }: { children: ReactNode }) {
  return (
    <svg viewBox="0 0 24 24" className="h-4 w-4" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden>
      {children}
    </svg>
  );
}

function ViewIcon({ id }: { id: ViewId }) {
  if (id === "graph") {
    return (
      <Icon>
        <circle cx="6" cy="16" r="2" />
        <circle cx="17" cy="7" r="2" />
        <circle cx="17" cy="17" r="1.6" />
        <path d="M8 15.2 15.2 8.4M8.2 16.4 15.4 16.8" />
      </Icon>
    );
  }
  if (id === "capture") {
    return (
      <Icon>
        <rect x="4" y="5" width="16" height="12" />
        <path d="M8 20h8" />
      </Icon>
    );
  }
  if (id === "debt") {
    return (
      <Icon>
        <path d="M5 16V8M12 16V5M19 16v-4" />
        <path d="M4 19h16" />
      </Icon>
    );
  }
  if (id === "path") {
    return (
      <Icon>
        <circle cx="6" cy="6" r="1.6" />
        <circle cx="12" cy="12" r="1.6" />
        <circle cx="18" cy="18" r="1.6" />
        <path d="M7.2 7.2 10.6 10.6M13.4 13.4 16.6 16.6" />
      </Icon>
    );
  }
  return (
    <Icon>
      <path d="M6 7h12M6 12h12M6 17h8" />
    </Icon>
  );
}

export function Rail() {
  const { view, setView } = useStudio();
  const item = (id: ViewId, label: string, vertical: boolean) => {
    const active = view === id;
    return (
      <button
        key={id}
        type="button"
        aria-current={active ? "page" : undefined}
        onClick={() => setView(id)}
        className={cx(
          "flex items-center gap-2 text-[12px] font-medium",
          vertical ? "w-full flex-col gap-1 px-1 py-2.5" : "min-w-0 flex-1 justify-center px-1 py-2",
          active ? "text-brass" : "text-mist hover:text-paper",
        )}
      >
        <ViewIcon id={id} />
        {label}
      </button>
    );
  };

  return (
    <>
      <nav className="flex shrink-0 overflow-x-auto border-b border-rule bg-graphite md:hidden" aria-label="Views">
        {VIEWS.map((entry) => item(entry.id, entry.label, false))}
      </nav>
      <nav className="hidden w-[76px] shrink-0 flex-col border-r border-rule bg-graphite py-2 md:flex" aria-label="Views">
        {VIEWS.map((entry) => (
          <div key={entry.id} className={cx("border-l-2", view === entry.id ? "border-brass" : "border-transparent")}>
            {item(entry.id, entry.label, true)}
          </div>
        ))}
      </nav>
    </>
  );
}
