import { describe, expect, it } from 'vitest'

import { parseBulletLine } from './bullets'

describe('parseBulletLine', () => {
  it('los tres tinteros de viñeta', () => {
    expect(parseBulletLine('- uno')).toEqual({ marker: '-', text: 'uno', indent: 0 })
    expect(parseBulletLine('* dos')).toEqual({ marker: '*', text: 'dos', indent: 0 })
    expect(parseBulletLine('+ tres')).toEqual({ marker: '+', text: 'tres', indent: 0 })
  })

  it('sangrado igual a nivel de anidamiento', () => {
    expect(parseBulletLine('  - nido')).toEqual({ marker: '-', text: 'nido', indent: 2 })
    expect(parseBulletLine('    - fondo')).toEqual({ marker: '-', text: 'fondo', indent: 4 })
  })

  it('numberaos col marcador preservado', () => {
    expect(parseBulletLine('1. primero')).toEqual({ marker: '1.', text: 'primero', indent: 0 })
    expect(parseBulletLine('  012. güeyo')).toEqual({ marker: '012.', text: 'güeyo', indent: 2 })
  })

  it('esixe espacio tres del marcador', () => {
    expect(parseBulletLine('-x')).toBeNull()
    expect(parseBulletLine('1.x')).toBeNull()
  })

  it('no-viñetes, null', () => {
    expect(parseBulletLine('testo normal')).toBeNull()
    expect(parseBulletLine('# título')).toBeNull()
    expect(parseBulletLine('---')).toBeNull()
    expect(parseBulletLine('')).toBeNull()
  })

  it('collapso de espacios trupos del testo', () => {
    expect(parseBulletLine('-   munchos    espacius   ')).toEqual({ marker: '-', text: 'munchos espacius', indent: 0 })
  })

  it('testo vacio tres del marcador nun val', () => {
    expect(parseBulletLine('-   ')).toBeNull()
  })
})
