import { test } from 'node:test'
import assert from 'node:assert/strict'
import { matchesQuery } from './search.ts'

const dev = (name: string, w: number, h: number, manufacturer = '') => ({ name, manufacturer, viewport: { width: w, height: h } })
const q = (s: string) => s.toLowerCase().split(/\s+/).filter(Boolean)

test('numbers match whole words, not digits inside sizes', () => {
  assert.ok(matchesQuery(dev('Pixel 9', 412, 923, 'Google'), q('pixel 9')))
  assert.ok(!matchesQuery(dev('Pixel 7', 412, 915, 'Google'), q('pixel 9')))
})

test('sizes match exactly in either notation', () => {
  assert.ok(matchesQuery(dev('iPhone 14', 390, 844), q('390x844')))
  assert.ok(matchesQuery(dev('iPhone 14', 390, 844), q('390×844')))
  assert.ok(!matchesQuery(dev('iPhone 15', 393, 852), q('390x844')))
  assert.ok(matchesQuery(dev('Desktop', 1920, 1080), q('1920')))
})

test('words match brand and name in any order', () => {
  assert.ok(matchesQuery(dev('Galaxy S24 Ultra', 384, 832, 'Samsung'), q('ultra samsung')))
  assert.ok(!matchesQuery(dev('Galaxy S24', 384, 832, 'Samsung'), q('ultra samsung')))
})
