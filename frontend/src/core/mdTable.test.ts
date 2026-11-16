import { describe, expect, it } from 'vitest'
import { detectTables, isTableSeparatorRow, tableCells } from './mdTable'

describe('tableCells — estrayer les celdes d una llinia GFM', () => {
  it('con les barras estrema y ensin elles', () => {
    expect(tableCells('| uno | dos |')).toEqual(['uno', 'dos'])
    expect(tableCells('uno | dos')).toEqual(['uno', 'dos'])
  })

  it('el \\| es una barra lliteral, no separtor', () => {
    expect(tableCells('| a \\| b | c |')).toEqual(['a | b', 'c'])
  })

  it('el pipe final escapáo forma parte de la celda', () => {
    expect(tableCells('a \\|')).toEqual(['a |'])
    expect(tableCells('| fin \\|')).toEqual(['fin |'])
  })

  it('ensin barra nun es fila de tabla', () => {
    expect(tableCells('ensin tabla')).toBe(null)
    expect(tableCells('')).toBe(null)
  })
})

describe('isTableSeparatorRow — la llinia que antecede al cuerpo', () => {
  it('reconoz colones, dos puntos y mezclas', () => {
    expect(isTableSeparatorRow('| --- | :-: |')).toBe(true)
    expect(isTableSeparatorRow('| - |')).toBe(true)
  })

  it('rechaza celdes con testo y llinies ensin barra', () => {
    expect(isTableSeparatorRow('| a | b |')).toBe(false)
    expect(isTableSeparatorRow('---')).toBe(false)
  })
})

describe('detectTables — bloques de tabla con cabecera valida', () => {
  it('cabecera + separadora + dos files de cuerpo', () => {
    const blocks = detectTables(['| uno | dos |', '| --- | --- |', '| a | b |', '| c | d |', ''])
    expect(blocks.length).toBe(1)
    expect(blocks[0].start).toBe(0)
    expect(blocks[0].end).toBe(4)
    expect(blocks[0].rows.length).toBe(3)
    expect(blocks[0].rows[1]).toEqual(['a', 'b'])
  })

  it('una fila con otro númbero de celdes zarra el bloque', () => {
    const blocks = detectTables(['| a | b |', '| --- | --- |', '| x |', ''])
    expect(blocks.length).toBe(1)
    expect(blocks[0].rows.length).toBe(1)
    expect(blocks[0].end).toBe(2)
  })

  it('ensin separadora nun hay tabla', () => {
    expect(detectTables(['| a | b |', 'testo', '']).length).toBe(0)
  })

  it('dos tabloques separaos por un blanco', () => {
    const blocks = detectTables(['| u | v |', '| --- | --- |', '', '| w | x |', '| --- | --- |'])
    expect(blocks.length).toBe(2)
    expect(blocks[1].start).toBe(3)
  })

  it('cabecera sola también es tabla', () => {
    const blocks = detectTables(['| a | b |', '| --- | --- |', 'fin'])
    expect(blocks.length).toBe(1)
    expect(blocks[0].rows.length).toBe(1)
    expect(blocks[0].end).toBe(2)
  })
})
