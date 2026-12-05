// Packs device frames into the workspace. Frames keep their CSS aspect ratio;
// only the visual scale changes, never the CSS viewport.

/** Card around each device: padding + header + ruler. */
export const CARD_PAD = 10
export const HEADER_H = 34
export const RULER_H = 16
export const FRAME_CHROME = CARD_PAD * 2 + HEADER_H + RULER_H
export const MIN_CARD_W = 210
export const GAP = 18
export const PAD = 24

export interface Box { id: number; w: number; h: number }
export interface Placed { id: number; x: number; y: number; w: number; h: number; scale: number }

/** Row-wrap layout at a fixed scale. Returns placements and total content size. */
export function flow(boxes: Box[], scale: number, width: number, maxCols = 0) {
  const placed: Placed[] = []
  let x = PAD, y = PAD, rowH = 0, col = 0, maxX = 0
  for (const b of boxes) {
    const w = Math.max(1, Math.round(b.w * scale))
    const h = Math.max(1, Math.round(b.h * scale))
    const frameW = Math.max(w + CARD_PAD * 2, MIN_CARD_W)
    if ((x + frameW > width - PAD && col > 0) || (maxCols > 0 && col >= maxCols)) {
      x = PAD; y += rowH + GAP; rowH = 0; col = 0
    }
    placed.push({ id: b.id, x, y, w, h, scale })
    x += frameW + GAP
    maxX = Math.max(maxX, x)
    rowH = Math.max(rowH, h + FRAME_CHROME)
    col++
  }
  return { placed, contentW: maxX - GAP + PAD, contentH: y + rowH + PAD }
}

/** Largest scale (≤ 1) at which every frame fits without scrolling. */
export function fitScale(boxes: Box[], width: number, height: number, maxCols = 0) {
  if (!boxes.length) return 1
  let lo = 0.03, hi = 1
  if (fits(boxes, hi, width, height, maxCols)) return hi
  for (let i = 0; i < 24; i++) {
    const mid = (lo + hi) / 2
    if (fits(boxes, mid, width, height, maxCols)) lo = mid
    else hi = mid
  }
  return lo
}

function fits(boxes: Box[], s: number, width: number, height: number, maxCols: number) {
  const r = flow(boxes, s, width, maxCols)
  return r.contentH <= height && r.contentW <= width
}
