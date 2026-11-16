import { describe, expect, it } from 'vitest'
import { cachePeek, clampPeek, peekKey, readPeek } from './peek'

describe('clampPeek', () => {
  it('la pone debaxo del enlace cuando cabe', () => {
    expect(clampPeek({ left: 100, top: 100, bottom: 120 }, 1200, 800)).toEqual({ x: 100, y: 126 })
  })

  it('la vueltia p-arriba si rebosa por abaxo', () => {
    // En un monitor de 800 altos, debaxo de un enlace a 722 no caben 340 px.
    expect(clampPeek({ left: 100, top: 700, bottom: 722 }, 1200, 800)).toEqual({ x: 100, y: 354 })
  })

  it('si tampoco cabe p-arriba, se queda pegada al borde de enrisa', () => {
    expect(clampPeek({ left: 100, top: 20, bottom: 40 }, 1200, 200)).toEqual({ x: 100, y: 8 })
  })

  it('no la deja saliése de la pantalla por la derecha ni por la izquiera', () => {
    expect(clampPeek({ left: 1100, top: 100, bottom: 120 }, 1200, 800).x).toBe(872)
    expect(clampPeek({ left: 2, top: 100, bottom: 120 }, 1200, 800).x).toBe(8)
  })
})

describe('caché de vistas rapidas', () => {
  it('distingue destinos normalizados y no se pisa por mayúsculas', () => {
    expect(readPeek(peekKey('TodaviaNoCacheada'))).toBeNull()
    cachePeek(peekKey('Hermes'), 'Asistente de Estarus')
    expect(readPeek(peekKey('HERMES '))).toBe('Asistente de Estarus')
    expect(readPeek(peekKey('Notas/Hermes.MD'))).toBeNull()
  })
})
