/**
 * Comprobacion de actualizaciones en segundo plano.
 *
 * La píldora «Actualizar» vivía solo del CheckForUpdates del arranque
 * (App.tsx), así que una versión publicada con la app abierta no se enteraba
 * hasta el proximo cierre — ZCode no depende de eso. Este módulo añade el
 * ciclo: cada UPDATE_POLL_INTERVAL_MS revisa el canal, y si la ventana vuelve
 * al foco se revisa solo cuando ya hace tiempo de la última (al menos
 * UPDATE_POLL_MIN_GAP_MS), para no taladrar el canal con cada Alt+Tab.
 * Una comprobación a la vez; si el canal se cae, silencio y ya: la píldora
 * conserva la última verdad, igual que hacía el catch del arranque.
 */

export const UPDATE_POLL_INTERVAL_MS = 30 * 60 * 1000
export const UPDATE_POLL_MIN_GAP_MS = 5 * 60 * 1000

export type UpdatePollDeps = {
  /** App.CheckForUpdates: consulta el canal y puede rechazar sin drama.
   *  unknown porque el binding puede no estar y devolver undefined. */
  check: () => unknown
  now: () => number
  every: (tick: () => void, ms: number) => number
  stopInterval: (id: number) => void
  /** Llama al trigger cuando la ventana vuelve al foco; devuelve su alta. */
  onRefocus: (trigger: () => void) => () => void
}

/**
 * Dispara trigger en «otra vez mirable»: foco de ventana y volver de
 * minimizado (visibilitychange). Sin document (tests node) se queda en nada.
 */
export function onWindowRefocus(trigger: () => void): () => void {
  if (typeof window === 'undefined') return () => undefined
  const onFocus = () => trigger()
  const onVisible = () => {
    if (typeof document === 'undefined' || !document.hidden) trigger()
  }
  window.addEventListener('focus', onFocus)
  if (typeof document !== 'undefined') document.addEventListener('visibilitychange', onVisible)
  return () => {
    window.removeEventListener('focus', onFocus)
    if (typeof document !== 'undefined') document.removeEventListener('visibilitychange', onVisible)
  }
}

/** Crea el ciclo y lo arranca; devuelve la pata de cierre. */
export function startUpdatePoller(deps: UpdatePollDeps): () => void {
  let lastCheckAt = deps.now()
  let inFlight = false
  let stopped = false

  const checkOnce = () => {
    if (stopped || inFlight) return
    inFlight = true
    let settle: unknown
    try {
      settle = deps.check()
    } catch {
      // El binding del bridge puede aun no estar y su?.throwar al encadenar;
      // eso no puede dejar inFlight clavado para siempre.
      settle = undefined
    }
    // El bridge puede devolver undefined si el binding aún no está; eso no
    // es un fallo, y no debe quedar el ciclo colgado esperando un Promise.
    Promise.resolve(settle)
      .then(() => undefined, () => undefined)
      .then(() => {
        inFlight = false
        lastCheckAt = deps.now()
      })
  }

  const timer = deps.every(() => checkOnce(), UPDATE_POLL_INTERVAL_MS)
  const offFocus = deps.onRefocus(() => {
    if (stopped) return
    if (deps.now() - lastCheckAt < UPDATE_POLL_MIN_GAP_MS) return
    checkOnce()
  })
  return () => {
    stopped = true
    deps.stopInterval(timer)
    offFocus()
  }
}
