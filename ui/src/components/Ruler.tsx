// The ruler under each device header: CSS width with common breakpoints marked.
// It is the one decorative element in the app, and it is information, not ornament.

const BREAKPOINTS = [480, 640, 768, 1024, 1280, 1536, 1920, 2560]

export function Ruler({ cssWidth, scale }: { cssWidth: number; scale: number }) {
  const px = cssWidth * scale
  const step = cssWidth > 1600 ? 200 : cssWidth > 800 ? 100 : 50
  const ticks: number[] = []
  for (let v = step; v < cssWidth; v += step) ticks.push(v)
  const minor = px / (cssWidth / step) > 14
  return (
    <div className="relative h-4 overflow-hidden border-b border-line bg-ink/60" style={{ width: px }} aria-hidden>
      {ticks.map((v) => (
        <span key={v} className="absolute bottom-0 w-px bg-line-strong" style={{ left: v * scale, height: v % (step * 2) === 0 ? 6 : minor ? 3 : 0 }} />
      ))}
      {BREAKPOINTS.filter((b) => b <= cssWidth).map((b) => (
        <span key={b} className="absolute bottom-0 top-0 w-px bg-blueprint/70" style={{ left: Math.min(b * scale, px - 1) }}>
          {b * scale > 28 && <span className="num absolute -left-px top-0 -translate-x-full pr-1 text-[9px] leading-4 text-blueprint/80">{b}</span>}
        </span>
      ))}
    </div>
  )
}
