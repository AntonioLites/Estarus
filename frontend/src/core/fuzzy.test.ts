import { describe, expect, it } from 'vitest'
import { fuzzyRank, fuzzyScore } from './fuzzy'

describe('fuzzyScore', () => {
  it('casa subsecuencias y rechaza las que no', () => {
    expect(fuzzyScore('qs', 'quantum stuff')).toBeGreaterThan(0)
    expect(fuzzyScore('qs', 'squirrel')).toBe(-1)
    expect(fuzzyScore('abc', 'ab')).toBe(-1)
    expect(fuzzyScore('', 'cualquier cosa')).toBe(0)
  })
  it('premia la coincidencia exacta por encima de todo', () => {
    expect(fuzzyScore('nota', 'nota')).toBe(1000)
    expect(fuzzyScore('nota', 'nota')).toBeGreaterThan(fuzzyScore('nota', 'xnoatzab'))
  })
  it('premia las coincidencias tempranas y las fronteras de palabra', () => {
    expect(fuzzyScore('qua', 'quantum stuff')).toBeGreaterThan(fuzzyScore('qtm', 'quantum stuff'))
    expect(fuzzyScore('qs', 'quantum stuff')).toBeGreaterThan(fuzzyScore('qs', 'xqy sz'))
  })
})

describe('fuzzyRank', () => {
  it('ordena por puntuación y es estable', () => {
    const items = [{ t: 'Seminario de Quantum Systems' }, { t: 'Quantum Stuff' }, { t: 'Receta' }]
    const ranked = fuzzyRank('qs', items, (item) => item.t)
    expect(ranked[0].t).toBe('Quantum Stuff')
    expect(ranked.map((item) => item.t)).not.toContain('Receta')
  })
  it('con consulta vacía conserva el orden original', () => {
    const items = [{ t: 'B' }, { t: 'A' }]
    expect(fuzzyRank('   ', items, (item) => item.t).map((item) => item.t)).toEqual(['B', 'A'])
  })
})
