import type { DevicePreset } from './types'

/**
 * Device search: words match anywhere in name/brand/category; a bare number matches a whole
 * word ("9" finds "Pixel 9", not "915") or the exact width/height; "390x844" matches the size.
 */
export function matchesQuery(d: Pick<DevicePreset, 'name' | 'manufacturer' | 'viewport'>, tokens: string[], categoryLabel = ''): boolean {
  const words = `${d.name} ${d.manufacturer ?? ''} ${categoryLabel}`.toLowerCase()
  const size = `${d.viewport.width}x${d.viewport.height}`
  return tokens.every((t) => {
    if (/^\d+\s*[x×]\s*\d+$/.test(t)) return size === t.replace(/\s/g, '').replace('×', 'x')
    if (/^\d+$/.test(t)) return new RegExp(`(^|[^\\d])${t}([^\\d]|$)`).test(words) || String(d.viewport.width) === t || String(d.viewport.height) === t
    return words.includes(t)
  })
}
