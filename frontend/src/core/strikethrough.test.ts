import { describe, expect, it } from 'vitest'

import { parseStrikethrough } from './strikethrough'

describe('parseStrikethrough', () => {
  it('un par valido devuelvel contenio', () => {
    expect(parseStrikethrough('~~tachau~~')).toBe('tachau')
    expect(parseStrikethrough('~~con espacio incluido~~')).toBe('con espacio incluido')
  })

  it('el contenio puede lllevar signos viquenes', () => {
    expect(parseStrikethrough('~~==resaltado== ~~')).toBe('==resaltado== ')
    expect(parseStrikethrough('~~=[[Enllaz]]~~')).toBe('=[[Enllaz]]')
  })

  it('ensin par cerrau o abierto nun val', () => {
    expect(parseStrikethrough('~~abierto')).toBeNull()
    expect(parseStrikethrough('zarrado~~')).toBeNull()
    expect(parseStrikethrough('~tilde~')).toBeNull()
  })

  it('tildes dientro del tramo lu invaliden', () => {
    expect(parseStrikethrough('~~a ~ b~~')).toBeNull()
    expect(parseStrikethrough('~~~~~~')).toBeNull()
    expect(parseStrikethrough('~~')).toBeNull()
  })

  it('el vacio y el no-token, null', () => {
    expect(parseStrikethrough('')).toBeNull()
    expect(parseStrikethrough('testo normal')).toBeNull()
    expect(parseStrikethrough('~~dos\nllinies~~')).toBeNull()
  })
})
