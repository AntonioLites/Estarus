import { describe, expect, it } from 'vitest'

import { codeCopyText, detectFencedBlocks } from './codefences'

describe('detectFencedBlocks', () => {
  it('bloque simple de traces puños', () => {
    const blocks = detectFencedBlocks(['```', 'let a = 1', '```'])
    expect(blocks.length).toBe(1)
    expect(blocks[0]).toEqual({ lang: '', lines: ['let a = 1'], start: 0, end: 3 })
  })

  it('nome del llinguaxe preservado', () => {
    const blocks = detectFencedBlocks(['```ts', 'const a = 1', '```'])
    expect(blocks[0].lang).toBe('ts')
  })

  it('info con espacios: solo la primer pallabra', () => {
    const blocks = detectFencedBlocks(['```python tabsize=4', 'x = 1', '```'])
    expect(blocks[0].lang).toBe('python')
  })

  it('cerque de tildes igual val', () => {
    const blocks = detectFencedBlocks(['~~~', 'echo 1', '~~~'])
    expect(blocks[0].lines).toEqual(['echo 1'])
  })

  it('carácter distintivo nun cierres', () => {
    const blocks = detectFencedBlocks(['~~~', '```', 'sigue', '~~~'])
    expect(blocks[0].lines).toEqual(['```', 'sigue'])
    expect(blocks[0].end).toBe(4)
  })

  it('cerrar con más puños de los que abren', () => {
    const blocks = detectFencedBlocks(['```', 'x', '````'])
    expect(blocks[0].lines).toEqual(['x'])
    expect(blocks[0].end).toBe(3)
  })

  it('llinia con info dientro cal contenío, no cierre', () => {
    const blocks = detectFencedBlocks(['```', 'a', '```js', 'b', '```'])
    expect(blocks[0].lines).toEqual(['a', '```js', 'b'])
  })

  it('ensin cerrar llega fasta al final', () => {
    const blocks = detectFencedBlocks(['```', 'a', 'b'])
    expect(blocks[0].lines).toEqual(['a', 'b'])
    expect(blocks[0].end).toBe(3)
  })

  it('bloque vacio', () => {
    const blocks = detectFencedBlocks(['```', '```'])
    expect(blocks[0].lines).toEqual([])
    expect(blocks[0].end).toBe(2)
  })

  it('les llinies de fuera nun se toquen', () => {
    const blocks = detectFencedBlocks(['testo', '```', 'código', '```', 'más testo'])
    expect(blocks.length).toBe(1)
    expect(blocks[0].start).toBe(1)
    expect(blocks[0].end).toBe(4)
  })
})

describe('codeCopyText — el testo que va al portapapeles', () => {
  it('llinia única, ensin adornos', () => {
    expect(codeCopyText(['única'])).toBe('única')
  })
  it('les llinies xuntes con salto de llinia', () => {
    expect(codeCopyText(['uno', 'dos', 'tres'])).toBe('uno\ndos\ntres')
  })
  it('llista válida da testo balío', () => {
    expect(codeCopyText([])).toBe('')
  })
})
