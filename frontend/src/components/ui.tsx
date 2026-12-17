import { Check, Circle, LoaderCircle } from "lucide-react";
import { motion } from "motion/react";
import type {
  ButtonHTMLAttributes,
  InputHTMLAttributes,
  ReactNode,
  SelectHTMLAttributes,
  TextareaHTMLAttributes,
} from "react";

import { cx } from "../lib/cx";

/* ------------------------------------------------------------------ Button */

export type ButtonVariant = "ketchup" | "ink" | "cream" | "outline" | "ghost";
export type ButtonSize = "sm" | "md" | "lg";

const btnBase =
  "relative inline-flex select-none items-center justify-center gap-2 whitespace-nowrap rounded-[var(--radius-sm)] condensed tracking-[0.01em] transition-[background-color,color,border-color,box-shadow,transform] duration-[var(--duration-fast)] ease-[var(--ease-out)] hov:-translate-y-0.5 prs:translate-y-0 prs:shadow-none disabled:pointer-events-none disabled:opacity-45 [&_svg]:size-[1.15em] [&_svg]:shrink-0";

const btnVariants: Record<ButtonVariant, string> = {
  ketchup:
    "on-red bg-ketchup text-cream hov:bg-ketchup-2 hov:shadow-[var(--shadow-hard-sm)] prs:bg-ketchup-2",
  ink: "on-ink bg-ink text-cream hov:bg-ink-2",
  cream:
    "bg-cream text-ketchup-ink shadow-[0_2px_0_rgb(0_0_0/0.25)] hov:bg-white hov:shadow-[var(--shadow-hard-sm)] prs:bg-bun",
  outline: "border-2 border-ink text-ink hov:bg-ink hov:text-cream",
  ghost: "text-current hov:bg-current/10 hov:translate-y-0",
};

const btnSizes: Record<ButtonSize, string> = {
  sm: "h-9 px-3.5 text-[15px]",
  md: "h-11 px-5 text-[17px]",
  lg: "h-13 px-7 text-[19px]",
};

export function buttonClass(
  variant: ButtonVariant = "ketchup",
  size: ButtonSize = "md",
  className?: string,
) {
  return cx(btnBase, btnVariants[variant], btnSizes[size], className);
}

type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: ButtonVariant;
  size?: ButtonSize;
  loading?: boolean;
  icon?: ReactNode;
  iconRight?: ReactNode;
};

export function Button({
  variant = "ketchup",
  size = "md",
  loading = false,
  icon,
  iconRight,
  className,
  children,
  disabled,
  type = "button",
  ...rest
}: ButtonProps) {
  return (
    <button
      type={type}
      className={buttonClass(variant, size, className)}
      disabled={disabled || loading}
      aria-busy={loading || undefined}
      {...rest}
    >
      {loading ? <LoaderCircle className="animate-spin" aria-hidden /> : icon}
      <span>{children}</span>
      {!loading && iconRight}
    </button>
  );
}

/* ------------------------------------------------------------------ Cards */

export function Card({
  children,
  className,
  tone = "cream",
}: {
  children: ReactNode;
  className?: string;
  tone?: "cream" | "ink" | "ketchup";
}) {
  return (
    <section
      className={cx(
        "rounded-[var(--radius-md)] p-5 shadow-[var(--shadow-card)] sm:p-6",
        tone === "cream" && "bg-white ring-1 ring-[var(--color-line)]",
        tone === "ink" && "on-ink bg-ink text-cream",
        tone === "ketchup" && "on-red bg-ketchup text-cream",
        className,
      )}
    >
      {children}
    </section>
  );
}

export function Badge({
  children,
  tone = "bun",
  className,
}: {
  children: ReactNode;
  tone?: "bun" | "ink" | "ketchup" | "mustard" | "pickle";
  className?: string;
}) {
  return (
    <span
      className={cx(
        "inline-flex h-7 items-center gap-1.5 rounded-[8px] px-2.5 text-[13px] font-semibold whitespace-nowrap [&_svg]:size-3.5",
        tone === "bun" && "bg-bun text-ink",
        tone === "ink" && "bg-ink text-cream",
        tone === "ketchup" && "bg-ketchup text-cream",
        tone === "mustard" && "bg-mustard text-ink",
        tone === "pickle" && "bg-pickle-soft text-pickle",
        className,
      )}
    >
      {children}
    </span>
  );
}

/* ------------------------------------------------------------------ Headings */

export function SectionHeading({
  kicker,
  title,
  body,
  className,
}: {
  kicker?: string;
  title: ReactNode;
  body?: ReactNode;
  className?: string;
}) {
  return (
    <div className={cx("flex flex-col gap-2", className)}>
      {kicker && <p className="condensed text-[15px] text-ketchup-ink">{kicker}</p>}
      <h2 className="display text-[clamp(26px,3.4vw,38px)]">{title}</h2>
      {body && <p className="max-w-[62ch] text-[15px] text-muted">{body}</p>}
    </div>
  );
}

/** Faixa vermelha — a signatura Stackd no topo das páginas. */
export function PageHero({
  kicker,
  title,
  body,
  children,
}: {
  kicker?: string;
  title: ReactNode;
  body?: ReactNode;
  children?: ReactNode;
}) {
  return (
    <section className="on-red relative overflow-hidden rounded-[var(--radius-lg)] bg-ketchup text-cream shadow-[var(--shadow-card)]">
      <div className="relative flex flex-col items-center gap-3 px-6 py-12 text-center sm:py-14">
        {kicker && <p className="condensed text-[16px] sm:text-[18px]">{kicker}</p>}
        <h1 className="display text-[clamp(34px,5.5vw,58px)]">{title}</h1>
        {body && (
          <p className="max-w-[62ch] text-[16px] leading-relaxed text-on-red-muted">{body}</p>
        )}
        {children}
      </div>
    </section>
  );
}

/* ------------------------------------------------------------------ Feedback */

export function Notice({
  tone = "info",
  children,
  className,
}: {
  tone?: "info" | "error" | "success" | "warning";
  children: ReactNode;
  className?: string;
}) {
  return (
    <div
      role={tone === "error" ? "alert" : "status"}
      className={cx(
        "rounded-[var(--radius-sm)] border-2 px-4 py-3 text-[15px]",
        tone === "info" && "border-bun-2 bg-bun",
        tone === "error" && "border-ketchup-ink bg-[#fde6e2] font-semibold text-ketchup-ink",
        tone === "success" && "border-pickle bg-pickle-soft font-semibold text-pickle",
        tone === "warning" && "border-[#e0c56a] bg-[#fff3d1] font-semibold text-[#8a6d00]",
        className,
      )}
    >
      {children}
    </div>
  );
}

export function EmptyState({
  icon,
  title,
  body,
  action,
}: {
  icon: ReactNode;
  title: string;
  body: string;
  action?: ReactNode;
}) {
  return (
    <div className="flex flex-col items-center gap-3 rounded-[var(--radius-lg)] border-2 border-dashed border-bun-2 px-6 py-12 text-center">
      <span className="flex size-16 items-center justify-center rounded-[var(--radius-md)] bg-bun text-ketchup-ink [&_svg]:size-8">
        {icon}
      </span>
      <h3 className="display text-[26px]">{title}</h3>
      <p className="max-w-[400px] text-[15px] text-muted">{body}</p>
      {action && <div className="mt-2">{action}</div>}
    </div>
  );
}

export function Progress({
  value,
  max,
  label,
  tone = "ketchup",
}: {
  value: number;
  max: number;
  label: string;
  tone?: "ketchup" | "mustard" | "pickle";
}) {
  const pct = Math.max(0, Math.min(100, (value / max) * 100));
  return (
    <div
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={max}
      aria-valuenow={Math.round(value)}
      className="h-3 overflow-hidden rounded-full bg-bun-2"
    >
      <motion.div
        className={cx(
          "h-full rounded-full",
          tone === "ketchup" && "bg-ketchup",
          tone === "mustard" && "bg-mustard",
          tone === "pickle" && "bg-pickle",
        )}
        initial={false}
        animate={{ width: `${pct}%` }}
        transition={{ duration: 0.5, ease: [0.22, 1, 0.36, 1] }}
      />
    </div>
  );
}

/* ------------------------------------------------------------------ Formulário */

export function Field({
  label,
  children,
  className,
}: {
  label: string;
  children: ReactNode;
  className?: string;
}) {
  return (
    <label className={cx("flex min-w-0 flex-col gap-1.5 text-[13px] font-semibold text-muted", className)}>
      <span>{label}</span>
      {children}
    </label>
  );
}

const inputBase =
  "h-11 w-full rounded-[var(--radius-sm)] border-2 border-[var(--color-line)] bg-white px-3 text-[15px] font-normal text-ink transition-colors duration-[var(--duration-fast)] focus:border-ketchup focus:outline-none disabled:opacity-50";

export function Input({ className, ...rest }: InputHTMLAttributes<HTMLInputElement>) {
  return <input className={cx(inputBase, className)} {...rest} />;
}

export function Select({
  className,
  children,
  ...rest
}: SelectHTMLAttributes<HTMLSelectElement>) {
  return (
    <select className={cx(inputBase, "cursor-pointer", className)} {...rest}>
      {children}
    </select>
  );
}

export function Textarea({
  className,
  ...rest
}: TextareaHTMLAttributes<HTMLTextAreaElement>) {
  return (
    <textarea
      className={cx(inputBase, "h-auto min-h-[120px] resize-y py-2.5 leading-relaxed", className)}
      {...rest}
    />
  );
}

export function CheckList({ children, className }: { children: ReactNode; className?: string }) {
  return <ul className={cx("flex flex-col gap-2", className)}>{children}</ul>;
}

export function CheckItem({ done, children }: { done: boolean; children: ReactNode }) {
  return (
    <li className="flex items-center gap-2.5 rounded-[var(--radius-sm)] bg-bun px-3.5 py-2.5 text-[14px]">
      <span
        className={cx(
          "flex size-6 shrink-0 items-center justify-center rounded-full",
          done ? "bg-pickle text-white" : "bg-[#fff3d1] text-[#8a6d00]",
        )}
      >
        {done ? <Check className="size-3.5" aria-hidden /> : <Circle className="size-2 fill-current" aria-hidden />}
      </span>
      <span className="min-w-0">{children}</span>
    </li>
  );
}