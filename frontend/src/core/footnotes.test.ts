import { describe, expect, it } from 'vitest'
import { extractFootnoteDefs, footnoteOrder, orderedFootnotes } from './footnotes'

describe('footnotes y cercaos de código (auditoría)', () => {
  it('una definición dientro de cerrado queda nel cuerpo', () => {
    const out = extractFootnoteDefs('```\n[^a]: no es definición\n```\n')
    expect(out.defs.length).toBe(0)
    expect(out.body).toContain('[^a]: no es definición')
  })
  it('una definición ensin uso repetida solo apaece una vez', () => {
    const entries = orderedFootnotes([{ id: 'a', body: 'una' }, { id: 'a', body: 'otra' }], 'ensin referencies')
    expect(entries.length).toBe(1)
    expect(entries[0].body).toBe('otra')
  })
})

describe('extractFootnoteDefs — les definiciones salíen del cuerpo', () => {
  it('una definición estrema y numberada nel cuerpo', () => {
    const out = extractFootnoteDefs('cuerpo[^a] fin\n[^a]: es la nota\n')
    expect(out.defs).toEqual([{ id: 'a', body: 'es la nota' }])
    expect(out.body.trim()).toBe('cuerpo[^a] fin')
  })

  it('les continuaciones indentaes xuntes a la nota', () => {
    const out = extractFootnoteDefs('[^a]: primera\n   segunda\nfinal\n')
    expect(out.defs.length).toBe(1)
    expect(out.defs[0].body).toBe('primera segunda')
    expect(out.body.trim()).toBe('final')
  })

  it('sangría ensin definición anterior queda nel cuerpo', () => {
    const out = extractFootnoteDefs('   suelto\n')
    expect(out.defs.length).toBe(0)
    // El cuerpo reconstruyese llinia a llinia: el salto final del orixe
    // cal ende, que el roundtrip split/join calti fiel.
    expect(out.body).toBe('   suelto\n')
  })

  it('les llinies con saltos de ventana también valen', () => {
    const out = extractFootnoteDefs('a[^b]\r\n[^b]: nota')
    expect(out.defs).toEqual([{ id: 'b', body: 'nota' }])
  })

  it('ensin notes, too queda igual', () => {
    const out = extractFootnoteDefs('ensin nada')
    expect(out.defs).toEqual([])
    expect(out.body).toBe('ensin nada')
  })
})

describe('footnoteOrder + orderedFootnotes — el llisto numerado', () => {
  it('orde de primera apaición, ensin repitir', () => {
    const defs = [{ id: 'a', body: 'uno' }, { id: 'b', body: 'dos' }]
    const refs = footnoteOrder(defs, 'x[^a] y[^a] z[^b]')
    expect(refs).toEqual([{ id: 'a', number: 1 }, { id: 'b', number: 2 }])
  })

  it('les referencies ensin definición nun entren', () => {
    expect(footnoteOrder([], 'p[^z]')).toEqual([])
  })

  it('dos referencies na mesma llinia ofren dos', () => {
    const defs = [{ id: 'x', body: 'X' }, { id: 'y', body: 'Y' }]
    expect(footnoteOrder(defs, 'a[^x]b[^y]c').map((r) => r.number)).toEqual([1, 2])
  })

  it('les no usaes van a la cola col so orde', () => {
    const defs = [{ id: 'a', body: 'A' }, { id: 'b', body: 'B' }, { id: 'c', body: 'C' }]
    const entries = orderedFootnotes(defs, 'usando solo [^b]')
    expect(entries.map((e) => `${e.id}:${e.number}`)).toEqual(['b:1', 'a:2', 'c:3'])
  })
})
