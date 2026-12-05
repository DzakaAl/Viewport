import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fitScale, flow, FRAME_CHROME, PAD } from './layout.ts'

const phone = { id: 1, w: 393, h: 852 }
const tablet = { id: 2, w: 744, h: 1133 }
const laptop = { id: 3, w: 1366, h: 768 }

test('fit scale never exceeds 1 and keeps everything inside the area', () => {
  const s = fitScale([phone], 3000, 3000)
  assert.equal(s, 1)
  const boxes = [phone, tablet, laptop]
  const scale = fitScale(boxes, 1000, 800)
  const r = flow(boxes, scale, 1000)
  assert.ok(scale < 1 && scale > 0.05)
  assert.ok(r.contentW <= 1000 && r.contentH <= 800, `${r.contentW}x${r.contentH}`)
})

test('frames keep the CSS aspect ratio at any scale', () => {
  const { placed } = flow([tablet], 0.5, 2000)
  assert.equal(placed[0].w, Math.round(744 * 0.5))
  assert.equal(placed[0].h, Math.round(1133 * 0.5))
  assert.equal(placed[0].x, PAD)
})

test('rows wrap when the next frame does not fit, and column limits apply', () => {
  const wide = flow([laptop, laptop], 1, 1500)
  assert.ok(wide.placed[1].y > wide.placed[0].y, 'second laptop wraps')
  assert.ok(wide.placed[1].y >= wide.placed[0].y + 768 + FRAME_CHROME)
  const cols = flow([phone, phone, phone], 0.2, 5000, 2)
  assert.equal(cols.placed[1].y, cols.placed[0].y)
  assert.ok(cols.placed[2].y > cols.placed[0].y, 'third frame starts a new row')
})
