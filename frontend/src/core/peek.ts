/**
 * Logica purita de la vista rapida (hover preview) de los [[enlaces]]: donde
 * colocar la tarjeta para que quepa en pantalla y la caché de contenidos ya
 * traidos, pa no martillar el puente cada vez que el ratón pasa por encima.
 */

/** Cuanto espera el ratón quieto encima del enlace antes de abrir la tarjeta. */
export const PEEK_DELAY_MS = 350
/** Medidas de la tarjeta (han de cuadrar con el CSS .kb-peek). */
export const PEEK_WIDTH = 320
export const PEEK_HEIGHT = 340

export type PeekRect = { left: number; top: number; bottom: number }

/**
 * Sitia la tarjeta de vista rapida: debaxo del enlace si cabe, ensima si
 * rebosa por abaxo, y siempre dentro del borde de la pantalla.
 */
export function clampPeek(rect: PeekRect, viewportWidth: number, viewportHeight: number, cardWidth = PEEK_WIDTH, cardHeight = PEEK_HEIGHT): { x: number; y: number } {
  let y = rect.bottom + 6
  if (y + cardHeight > viewportHeight - 8) {
    const above = rect.top - 6 - cardHeight
    y = above >= 8 ? above : Math.max(8, viewportHeight - cardHeight - 8)
  }
  let x = Math.max(8, rect.left)
  const maxX = Math.max(8, viewportWidth - cardWidth - 8)
  if (x > maxX) x = maxX
  return { x, y }
}

const cache = new Map<string, string>()

/** Clave normalizada pa la caché: el mismo destino bajo distintas rasguras. */
export function peekKey(raw: string): string {
  return String(raw ?? '').trim().toLowerCase().replace(/\.md$/i, '')
}

/** Guarda el contenido traido de una nota por su destino. */
export function cachePeek(key: string, content: string): void {
  cache.set(key, content)
}

/** Lee la caché; null si ese destino nunca se trajo. */
export function readPeek(key: string): string | null {
  const value = cache.get(key)
  return value === undefined ? null : value
}
