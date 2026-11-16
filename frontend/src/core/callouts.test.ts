import { describe, expect, it } from 'vitest'

import { calloutIcon, detectCalloutBlocks, parseCallout } from './callouts'

describe('callouts', () => {
  it('cabecera simple con título', () => {
    expect(parseCallout('> [!nota] Titulo')).toEqual({ kind: 'nota', title: 'Titulo' })
  })

  it('sangrado, ensin espacio y marcador de plegado', () => {
    expect(parseCallout('  >[!WARNING]- plegable')).toEqual({ kind: 'warning', title: 'plegable' })
  })

  it('ensin título, título vacio', () => {
    expect(parseCallout('> [!tip]')).toEqual({ kind: 'tip', title: '' })
  })

  it('no-callout da null', () => {
    expect(parseCallout('> nota normal')).toBeNull()
    expect(parseCallout('> [!] ensin tipo')).toBeNull()
    expect(parseCallout('testo normal')).toBeNull()
    expect(parseCallout('')).toBeNull()
  })

  it('bloque con cuerpo fasta la primer no-cita', () => {
    const blocks = detectCalloutBlocks(['> [!ejemplo] Cabo', '> primero', '> segundo', 'normal'])
    expect(blocks).toEqual([{ header: { kind: 'ejemplo', title: 'Cabo' }, body: ['primero', 'segundo'], start: 0, end: 3 }])
  })

  it('anidamiento cal tal cual nel cuerpo (quitase un solo >)', () => {
    const blocks = detectCalloutBlocks(['> [!nota]', '> > nido'])
    expect(blocks[0].body).toEqual(['> nido'])
  })

  it('dos callouts siguíos son dos bloques', () => {
    const blocks = detectCalloutBlocks(['> [!a] uno', '> [!b] dos'])
    expect(blocks.length).toBe(2)
    expect(blocks[0].start).toBe(0)
    expect(blocks[0].end).toBe(1)
    expect(blocks[1].start).toBe(1)
    expect(blocks[1].end).toBe(2)
  })

  it('bloque ensin cuerpo', () => {
    const blocks = detectCalloutBlocks(['> [!info]', '', 'fin'])
    expect(blocks[0].body).toEqual([])
    expect(blocks[0].end).toBe(1)
  })

  it('iconos conocidos y comodín', () => {
    expect(calloutIcon('tip')).toBe('✦')
    expect(calloutIcon('NOTE')).toBe('✎')
    expect(calloutIcon('desconocío')).toBe('◆')
  })
})
