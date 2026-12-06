import type { ButtonHTMLAttributes, ReactNode } from "react";

export function cx(...parts: Array<string | false | null | undefined>): string {
  return parts.filter(Boolean).join(" ");
}

export function Button({
  variant = "ghost",
  className,
  type = "button",
  ...props
}: ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: "primary" | "ghost" | "danger" | "quiet";
}) {
  const styles = {
    primary: "border border-brass bg-brass text-ink hover:bg-[#d4b57e] disabled:opacity-40",
    ghost: "border border-rule bg-transparent text-paper hover:border-ruleStrong disabled:opacity-40",
    danger: "border border-clay/50 bg-transparent text-clay hover:border-clay disabled:opacity-40",
    quiet: "border border-transparent bg-transparent text-mist hover:text-paper disabled:opacity-40",
  }[variant];
  return (
    <button
      type={type}
      {...props}
      className={cx(
        "inline-flex items-center justify-center gap-1.5 px-2.5 py-1.5 text-[13px] font-medium leading-none transition-colors disabled:cursor-not-allowed",
        styles,
        className,
      )}
    />
  );
}

export function Badge({ color, children }: { color?: string; children: ReactNode }) {
  return (
    <span
      className="inline-flex items-center border px-1.5 py-px text-[11px] font-medium leading-5"
      style={{
        color: color ?? "#a7ada6",
        borderColor: color ? `${color}66` : "#313842",
        backgroundColor: color ? `${color}16` : "transparent",
      }}
    >
      {children}
    </span>
  );
}

export function Meter({
  label,
  value,
  display,
  tone = "brass",
  hint,
}: {
  label: string;
  value: number | null;
  display: string;
  tone?: "brass" | "sage" | "clay";
  hint?: string;
}) {
  const bounded = value != null && value >= 0 && value <= 1;
  const width = bounded ? `${Math.round(value * 1000) / 10}%` : "0%";
  const bar = tone === "sage" ? "bg-sage" : tone === "clay" ? "bg-clay" : "bg-brass";
  return (
    <div>
      <div className="mb-1 flex items-baseline justify-between gap-3">
        <span className="text-[12px] text-mist">{label}</span>
        <span className="font-mono text-[12px] text-paper">{display}</span>
      </div>
      <div className="h-[3px] bg-rule">
        {bounded && <div className={cx("h-[3px]", bar)} style={{ width }} />}
      </div>
      {hint && <p className="mt-1 text-[11px] leading-snug text-faint">{hint}</p>}
    </div>
  );
}

export function EmptyState({
  title,
  body,
  children,
}: {
  title: string;
  body: string;
  children?: ReactNode;
}) {
  return (
    <div className="mx-auto flex max-w-md flex-col items-start px-6 py-16">
      <h2 className="font-display text-[28px] leading-tight text-paper">{title}</h2>
      <p className="mt-2 text-[14px] leading-relaxed text-mist">{body}</p>
      {children && <div className="mt-4 flex flex-wrap gap-2">{children}</div>}
    </div>
  );
}

export function SectionLabel({ children }: { children: ReactNode }) {
  return <h3 className="text-[12px] font-medium text-mist">{children}</h3>;
}
