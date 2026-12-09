import React, { useEffect, useRef, useState } from "react";
import { Check, ChevronDown } from "lucide-react";

export interface CustomSelectOption {
  value: string;
  label: string;
  sublabel?: string;
}

interface CustomSelectProps {
  value: string;
  options: CustomSelectOption[];
  onChange: (value: string) => void;
  placeholder?: string;
  size?: "md" | "sm";
  className?: string;
  menuWidthClass?: string;
  align?: "left" | "right";
  openDirection?: "down" | "up";
}

export const CustomSelect: React.FC<CustomSelectProps> = ({
  value,
  options,
  onChange,
  placeholder = "Pilih...",
  size = "md",
  className = "",
  menuWidthClass = "w-full min-w-[160px]",
  align = "left",
  openDirection = "down",
}) => {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    const onDocDown = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", onDocDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDocDown);
      document.removeEventListener("keydown", onKey);
    };
  }, []);

  const selected = options.find((o) => o.value === value);

  const triggerClasses =
    size === "sm"
      ? "h-7 px-2.5 rounded-lg text-[11px]"
      : "h-9 px-3 rounded-xl text-xs";

  return (
    <div ref={rootRef} className={`relative ${className}`}>
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        className={`w-full flex items-center justify-between gap-2 bg-slate-950/95 hover:bg-slate-900 border transition cursor-pointer ${triggerClasses} ${
          open
            ? "border-cyan-500/65 ring-1 ring-cyan-500/30"
            : "border-slate-700/80 hover:border-slate-600"
        }`}
      >
        <span
          className={`truncate font-medium ${
            selected ? "text-slate-100" : "text-slate-500"
          }`}
        >
          {selected ? selected.label : placeholder}
        </span>
        <ChevronDown
          className={`w-3.5 h-3.5 shrink-0 transition-transform ${
            open ? "rotate-180 text-cyan-300" : "text-slate-400"
          }`}
        />
      </button>

      {open && (
        <div
          className={`absolute ${
            align === "right" ? "right-0" : "left-0"
          } ${
            openDirection === "up" ? "bottom-full mb-1.5" : "top-full mt-1.5"
          } ${menuWidthClass} rounded-2xl bg-[#0b1120]/98 backdrop-blur-xl border border-slate-700/85 shadow-[0_18px_45px_rgba(0,0,0,0.72)] p-1.5 z-50`}
        >
          <div className="max-h-56 overflow-y-auto space-y-0.5">
            {options.map((opt) => {
              const active = opt.value === value;
              return (
                <button
                  key={opt.value}
                  type="button"
                  onClick={() => {
                    onChange(opt.value);
                    setOpen(false);
                  }}
                  className={`w-full text-left px-2.5 py-1.5 rounded-xl flex items-center justify-between gap-2 transition cursor-pointer ${
                    active
                      ? "bg-cyan-500/18 text-cyan-100 border border-cyan-500/35"
                      : "text-slate-200 hover:bg-slate-800/80 border border-transparent"
                  }`}
                >
                  <div className="min-w-0">
                    <div className="text-xs font-medium truncate">{opt.label}</div>
                    {opt.sublabel && (
                      <div className="text-[10px] text-slate-400 truncate">
                        {opt.sublabel}
                      </div>
                    )}
                  </div>
                  {active && <Check className="w-3.5 h-3.5 text-cyan-400 shrink-0" />}
                </button>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
};
