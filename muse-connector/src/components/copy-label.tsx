import type { ReactNode } from "react";
import { Check } from "lucide-react";
import { cn } from "@/lib/utils";

/**
 * Zero-layout-shift copy button content: both idle and copied states share one
 * CSS grid cell so the button width stays fixed to the wider label across all
 * locales and never shifts sibling controls when toggling.
 */
export function CopyLabel({
  copied,
  icon,
  label,
  copiedLabel,
  gapClassName = "gap-1.5",
  className,
}: {
  copied: boolean;
  icon: ReactNode;
  label: string;
  copiedLabel: string;
  gapClassName?: string;
  className?: string;
}) {
  return (
    <span className={cn("inline-grid items-center", className)}>
      <span
        className={cn(
          "col-start-1 row-start-1 inline-flex items-center justify-center",
          gapClassName,
          copied && "invisible",
        )}
        aria-hidden={copied || undefined}
      >
        {icon}
        <span>{label}</span>
      </span>
      <span
        className={cn(
          "col-start-1 row-start-1 inline-flex items-center justify-center",
          gapClassName,
          !copied && "invisible",
        )}
        aria-hidden={!copied || undefined}
      >
        <Check className="size-4 shrink-0" />
        <span>{copiedLabel}</span>
      </span>
    </span>
  );
}
