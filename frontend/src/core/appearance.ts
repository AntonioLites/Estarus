import { appBridge } from './bridge'

// Tema por defecto del producto (P4.4): la ÚNICA fuente — App y el splash
// arrancan con el mismo, para que no se note un salto de tema al arrancar
// desde cero. Era 'noche' en el splash y 'calma' en App.
export const DEFAULT_THEME = 'calma'


// Fondo «cristal» de la ventana. El valor manda en el backend (Go lo lee antes
// de crear la ventana), pero guardamos una copia en localStorage para pintar el
// efecto translúcido en cuanto abre Estarus, sin esperar al puente.

type AppearanceBridge = {
  GetAppearance?: () => Promise<{ glass?: boolean; restart_required?: boolean }>
  SetAppearanceGlass?: (on: boolean) => Promise<{ glass?: boolean; restart_required?: boolean }>
}

const STORAGE_KEY = 'estarus_window_glass'

function bridge(): AppearanceBridge | undefined {
  return appBridge<AppearanceBridge>()
}

/** Estado local del cristal (sin esperar al backend). */
export function readWindowGlass(): boolean {
  try {
    return localStorage.getItem(STORAGE_KEY) === '1'
  } catch {
    return false
  }
}

function remember(on: boolean) {
  try {
    localStorage.setItem(STORAGE_KEY, on ? '1' : '0')
  } catch {
    /* almacenamiento no disponible: el efecto simplemente no se recuerda */
  }
}

/** Pinta/quita el modo cristal sobre la interfaz. */
export function applyWindowGlass(on: boolean) {
  if (typeof document === 'undefined') return
  if (on) document.documentElement.dataset.seethrough = '1'
  else delete document.documentElement.dataset.seethrough
  remember(on)
}

/** Estado real: el que usará la ventana al arrancar. */
export async function fetchWindowGlass(): Promise<boolean> {
  try {
    const got = await bridge()?.GetAppearance?.()
    const on = Boolean(got?.glass)
    applyWindowGlass(on)
    return on
  } catch {
    return readWindowGlass()
  }
}

/** Guarda el interruptor. `restart` = hay que reiniciar para ver el escritorio. */
export async function saveWindowGlass(on: boolean): Promise<{ enabled: boolean; restart: boolean }> {
  try {
    const got = await bridge()?.SetAppearanceGlass?.(on)
    const enabled = got ? Boolean(got.glass) : on
    applyWindowGlass(enabled)
    return { enabled, restart: got ? Boolean(got.restart_required) : true }
  } catch {
    applyWindowGlass(on)
    return { enabled: on, restart: true }
  }
}
