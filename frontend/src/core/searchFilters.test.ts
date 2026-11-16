import { describe, expect, it } from 'vitest'
import { folderMatch, parseSearchOperators, tagMatch } from './searchFilters'

describe('parseSearchOperators — departir operadores de busca llibre', () => {
  it('ensin operadores, too es testo', () => {
    const ops = parseSearchOperators('mapa de leads')
    expect(ops.text).toBe('mapa de leads')
    expect(ops.tag).toBe('')
    expect(ops.folder).toBe('')
  })
  it('estraye tag: y deja el resto en testo', () => {
    const ops = parseSearchOperators('herm tag:ia')
    expect(ops.tag).toBe('ia')
    expect(ops.text).toBe('herm')
  })
  it('folder: y l`alias carpeta: son la mesma puerta', () => {
    expect(parseSearchOperators('folder:IA/x').folder).toBe('IA/x')
    expect(parseSearchOperators('carpeta:IA/x').folder).toBe('IA/x')
  })
  it('el guión delantre escluye', () => {
    const ops = parseSearchOperators('-tag:nul -carpeta:Notas resta')
    expect(ops.notTag).toBe('nul')
    expect(ops.notFolder).toBe('Notas')
    expect(ops.text).toBe('resta')
  })
  it('operador balien o repetío vuelve a ser testo', () => {
    expect(parseSearchOperators('tag:').text).toBe('tag:')
    const ops = parseSearchOperators('tag:ia tag:otra')
    expect(ops.tag).toBe('ia')
    expect(ops.text).toBe('tag:otra')
  })
})

describe('tagMatch y folderMatch — casar con raiga', () => {
  it('etiqueta exacta o de raíz, no de calaver', () => {
    expect(tagMatch('ia', 'ia')).toBe(true)
    expect(tagMatch('IA', 'ia')).toBe(true)
    expect(tagMatch('ia/sub', 'ia')).toBe(true)
    expect(tagMatch('ians', 'ia')).toBe(false)
    expect(tagMatch('cualaquier', '')).toBe(true)
  })
  it('raíz: la casa de los dos nomes', () => {
    expect(folderMatch('.', 'raíz')).toBe(true)
    expect(folderMatch('', 'raiz')).toBe(true)
    expect(folderMatch('IA', '.')).toBe(false)
  })
  it('carpeta exacta o debaxo', () => {
    expect(folderMatch('IA', 'ia')).toBe(true)
    expect(folderMatch('IA/x', 'ia')).toBe(true)
    expect(folderMatch('IANS', 'ia')).toBe(false)
    expect(folderMatch('Notas', '')).toBe(true)
  })
})
