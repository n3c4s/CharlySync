import { Check, Copy, Search, X } from "lucide-react";
import { useState, type ButtonHTMLAttributes, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

/** The blinking terminal caret the brand ends every sentence with. */
export function Caret({ className = "" }: { className?: string }) {
  return <span className={`animate-blink text-spray ${className}`}>_</span>;
}

export function CopyButton({ value, label }: { value: string; label?: string }) {
  const { t } = useTranslation();
  const [copied, setCopied] = useState(false);
  return (
    <button
      onClick={async () => {
        await navigator.clipboard.writeText(value);
        setCopied(true);
        setTimeout(() => setCopied(false), 1500);
      }}
      className="inline-flex items-center gap-1.5 border-2 border-line bg-transparent px-2 py-1 font-mono text-[10px] uppercase tracking-[0.14em] text-fg-dim transition-colors hover:bg-fg hover:text-bg"
      title={t("common.copy")}
    >
      {copied ? <Check size={12} className="text-term" /> : <Copy size={12} />}
      {label ?? (copied ? t("common.copied") : t("common.copy"))}
    </button>
  );
}

export function Card({
  children,
  className = "",
}: {
  children: ReactNode;
  className?: string;
}) {
  return (
    <div className={`border-2 border-line bg-surface ${className}`}>{children}</div>
  );
}

/**
 * A card dressed as a crashed application window. The title bar carries a fake
 * error code because every surface on unsupported.one does.
 */
export function WindowCard({
  code,
  title,
  children,
  tone = "ink",
  className = "",
  onClose,
}: {
  code: string;
  title: string;
  children: ReactNode;
  tone?: "ink" | "spray" | "bsod";
  className?: string;
  onClose?: () => void;
}) {
  const bars: Record<string, string> = {
    ink: "bg-fg text-bg",
    spray: "bg-spray text-white",
    bsod: "bg-bsod text-bsod-fg",
  };
  return (
    <div className={`border-2 border-line bg-surface ${className}`}>
      <div
        className={`flex items-center justify-between gap-3 px-2.5 py-1.5 ${bars[tone]}`}
      >
        <p className="truncate font-mono text-[10px] uppercase tracking-[0.18em]">
          {code} — {title}
        </p>
        <button
          onClick={onClose}
          disabled={!onClose}
          className="shrink-0 disabled:opacity-45"
          aria-label="close"
        >
          <X size={13} />
        </button>
      </div>
      {children}
    </div>
  );
}

/** A scrolling ticker, like the one bolted across the site's sections. */
export function Marquee({ text, className = "" }: { text: string; className?: string }) {
  return (
    <div className={`overflow-hidden whitespace-nowrap ${className}`}>
      <div className="animate-marquee inline-block">
        <span className="font-mono text-[10px] uppercase tracking-[0.18em]">
          {`${text}  ·  `.repeat(8)}
        </span>
        <span className="font-mono text-[10px] uppercase tracking-[0.18em]">
          {`${text}  ·  `.repeat(8)}
        </span>
      </div>
    </div>
  );
}

export function SectionTitle({
  title,
  subtitle,
  action,
  index,
}: {
  title: string;
  subtitle?: string;
  action?: ReactNode;
  /** Mono counter stencilled to the left, e.g. "01". */
  index?: string;
}) {
  return (
    <div className="mb-3 flex items-end justify-between gap-4 border-b-2 border-line pb-2">
      <div className="min-w-0">
        <h2 className="xp-cond flex items-baseline gap-2 text-[22px] text-fg">
          {index && <span className="font-mono text-[11px] tracking-normal text-spray">{index}</span>}
          {title}
        </h2>
        {subtitle && (
          <p className="mt-1 max-w-xl font-mono text-[11px] leading-relaxed text-fg-mute">
            {subtitle}
          </p>
        )}
      </div>
      {action && <div className="shrink-0">{action}</div>}
    </div>
  );
}

type Variant = "primary" | "ghost" | "danger" | "subtle";

const variants: Record<Variant, string> = {
  primary:
    "border-spray bg-spray text-white hover:bg-transparent hover:text-spray",
  ghost:
    "border-line bg-transparent text-fg-dim hover:bg-fg hover:text-bg",
  danger:
    "border-spray bg-transparent text-spray hover:bg-spray hover:text-white",
  subtle:
    "border-line bg-transparent text-fg hover:bg-fg hover:text-bg",
};

export function Button({
  children,
  variant = "primary",
  className = "",
  ...props
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: Variant }) {
  return (
    <button
      className={`inline-flex h-8 shrink-0 items-center justify-center gap-2 whitespace-nowrap border-2 px-3 font-mono text-[11px] uppercase tracking-[0.14em] transition-colors disabled:cursor-not-allowed disabled:opacity-40 disabled:hover:bg-transparent ${variants[variant]} ${className}`}
      {...props}
    >
      {children}
    </button>
  );
}

export function Badge({
  children,
  tone = "slate",
}: {
  children: ReactNode;
  tone?: "slate" | "green" | "amber" | "rose" | "spray";
}) {
  const dots: Record<string, string> = {
    slate: "bg-fg-mute",
    green: "bg-term",
    amber: "bg-warn",
    rose: "bg-spray",
    spray: "bg-spray",
  };
  return (
    <span className="inline-flex items-center gap-1.5 border-2 border-line px-1.5 py-px font-mono text-[10px] uppercase tracking-[0.14em] text-fg-dim">
      <span className={`h-1.5 w-1.5 ${dots[tone]}`} />
      {children}
    </span>
  );
}

export function Input({
  className = "",
  ...props
}: React.InputHTMLAttributes<HTMLInputElement>) {
  return (
    <input
      className={`h-8 w-full border-2 border-line bg-transparent px-2.5 font-mono text-[12px] text-fg placeholder-fg-mute outline-none focus:border-spray ${className}`}
      {...props}
    />
  );
}

export function SearchInput({
  className = "",
  ...props
}: React.InputHTMLAttributes<HTMLInputElement>) {
  return (
    <div className="relative">
      <Search
        size={14}
        className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-fg-mute"
      />
      <Input className={`pl-8 ${className}`} {...props} />
    </div>
  );
}

/** Nothing here yet, announced as a dismissed error rather than a shrug. */
export function EmptyState({
  icon,
  title,
  hint,
  code = "ERR_404",
}: {
  icon: ReactNode;
  title: string;
  hint?: string;
  code?: string;
}) {
  return (
    <WindowCard code={code} title="empty.exe" className="shadow-hard">
      <div className="flex flex-col items-center justify-center px-6 py-10 text-center">
        <div className="mb-3 text-spray">{icon}</div>
        <p className="xp-cond text-[18px] text-fg">{title}</p>
        {hint && (
          <p className="mt-2 max-w-sm font-mono text-[11px] leading-relaxed text-fg-mute">
            {hint}
          </p>
        )}
      </div>
    </WindowCard>
  );
}

export function Skeleton({ className = "" }: { className?: string }) {
  return <div className={`animate-pulse bg-surface-2 ${className}`} />;
}

export function Toggle({
  checked,
  onChange,
  label,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  label?: string;
}) {
  return (
    <button
      onClick={() => onChange(!checked)}
      aria-label={label}
      aria-pressed={checked}
      className={`relative h-6 w-11 shrink-0 border-2 border-line transition-colors ${
        checked ? "bg-spray" : "bg-transparent"
      }`}
    >
      <span
        className={`absolute top-0.5 h-4 w-4 transition-transform ${
          checked ? "translate-x-5 bg-surface" : "translate-x-0.5 bg-fg-mute"
        }`}
      />
    </button>
  );
}
