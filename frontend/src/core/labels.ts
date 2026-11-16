/**
 * Modo «solo iconos». Con el interruptor activado, los botones de la barra,
 * las pestañas del panel lateral y los conectores muestran únicamente el icono;
 * el nombre aparece al pasar el puntero por encima (burbuja CSS, sin mover
 * nada de sitio). Apagado = todo igual que siempre: icono + nombre.
 */

const STORAGE_KEY = 'estarus_icon_labels'

export function readIconLabels(): boolean {
  return localStorage.getItem(STORAGE_KEY) === 'icons'
}

/** Pone el modo en el <html> para que decida el CSS. */
export function applyIconLabels(on: boolean): void {
  if (on) document.documentElement.dataset.labels = 'icons'
  else delete document.documentElement.dataset.labels
}

export function saveIconLabels(on: boolean): void {
  if (on) localStorage.setItem(STORAGE_KEY, 'icons')
  else localStorage.removeItem(STORAGE_KEY)
  applyIconLabels(on)
}
