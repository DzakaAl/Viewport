import type { ButtonHTMLAttributes, ReactNode } from 'react'

export function IconButton({ label, children, active, className = '', ...rest }:
  ButtonHTMLAttributes<HTMLButtonElement> & { label: string; active?: boolean; children: ReactNode }) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      className={`inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-muted transition-colors hover:bg-raised hover:text-fg disabled:pointer-events-none disabled:opacity-35 ${active ? 'bg-raised text-fg' : ''} ${className}`}
      {...rest}
    >
      {children}
    </button>
  )
}

export function Button({ children, variant = 'ghost', className = '', ...rest }:
  ButtonHTMLAttributes<HTMLButtonElement> & { variant?: 'primary' | 'ghost' | 'outline'; children: ReactNode }) {
  const styles = {
    primary: 'bg-blueprint text-ink hover:bg-[#a6c0ff] font-medium',
    outline: 'border border-line-strong text-fg hover:bg-raised',
    ghost: 'text-muted hover:bg-raised hover:text-fg',
  }[variant]
  return (
    <button type="button" className={`inline-flex h-7 items-center gap-1.5 rounded-md px-2.5 text-[12.5px] transition-colors disabled:pointer-events-none disabled:opacity-40 ${styles} ${className}`} {...rest}>
      {children}
    </button>
  )
}

export function Toggle({ checked, onChange, label }: { checked: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <label className="flex cursor-pointer items-center justify-between gap-3 py-1 text-[12.5px]">
      <span>{label}</span>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        onClick={() => onChange(!checked)}
        className={`relative h-4 w-7 rounded-full transition-colors ${checked ? 'bg-blueprint' : 'bg-line-strong'}`}
      >
        <span className={`absolute top-0.5 h-3 w-3 rounded-full bg-ink transition-[left] ${checked ? 'left-3.5' : 'left-0.5'}`} />
      </button>
    </label>
  )
}

export function Kbd({ children }: { children: ReactNode }) {
  return <kbd className="num rounded border border-line px-1 text-2xs text-faint">{children}</kbd>
}
