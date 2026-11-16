// Autoguardáo nel editor de la biblioteca: si el usuario deja la nota en
// edición ensin tocar nada un rato, la versión na pantalla bázase sola a
// la bóveda, como hace Obsidian. La decisión es pura pa poder probeala ensin
// reloj ni React.

/** Pausase mínima (nol milisegundos) ensin teclear enantes de autoguardar. */
export const AUTO_SAVE_IDLE_MS = 20000
/** Frecuencia del repás del cron. */
export const AUTO_SAVE_TICK_MS = 4000

export type AutoSaveState = {
  // El editor está abierto nesta nota.
  editing: boolean
  // Hay un guardado en curso (nol se pisa).
  saving: boolean
  // Milisegundos dende la postrima tecla; -1 si nun se tecló nada nesti
  // está de edición (nun hay nada que guardar).
  msSinceChange: number
  // Milisegundos dende el último guardado esitoso. Si es MAYOR que
  // msSinceChange, lo último que pasó foi teclar: la pantalla va per
  // delantre de lo guardado.
  msSinceSave: number
  // Umbral de pausanza.
  idleMs: number
}

/** ¿Toca autoguardar ya? */
export function shouldAutoSave(state: AutoSaveState): boolean {
  if (!state.editing || state.saving) return false
  if (state.msSinceChange < 0) return false // nun hay cambios nesta sesión
  return state.msSinceChange >= state.idleMs && state.msSinceChange < state.msSinceSave
}
