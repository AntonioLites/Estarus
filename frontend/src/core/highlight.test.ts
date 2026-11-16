import { describe, expect, it } from 'vitest'

import { parseHighlight } from './highlight'

describe('parseHighlight', () => {
  it('un par valido devuelve\'l contenío', () => {
    expect(parseHighlight('==marco==')).toBe('marco')
    expect(parseHighlight('==con espacio y too==')).toBe('con espacio y too')
  })

  it('el contenío puede lllevar signos viquenes', () => {
    expect(parseHighlight('==[[Enllaz]] y **negrita**==')).toBe('[[Enllaz]] y **negrita**')
    expect(parseHighlight('==cantida: 3,14==')).toBe('cantida: 3,14')
  })

  it('los tramos ensin par cerrau nun valen', () => {
    expect(parseHighlight('==abierto')).toBeNull()
    expect(parseHighlight('zarrado==')).toBeNull()
    expect(parseHighlight('=iguales=')).toBeNull()
  })

  it('equals dientro del tramo también lu invaliden', () => {
    expect(parseHighlight('==a = b==')).toBeNull()
    expect(parseHighlight('=====')).toBeNull()
    expect(parseHighlight('==')).toBeNull()
  })

  it('el vacio y el no-token, null', () => {
    expect(parseHighlight('')).toBeNull()
    expect(parseHighlight('testo normal')).toBeNull()
  })

  it('una llinia entera con salto nun es token de una sola llinia', () => {
    expect(parseHighlight('==dos\nllinies==')).toBeNull()
  })
})
