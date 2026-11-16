import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { UPDATE_POLL_INTERVAL_MS, UPDATE_POLL_MIN_GAP_MS, startUpdatePoller } from './updatePoll'

// Controles del ciclo bajo prueba: disparos de intervalo, foco y reloj.
function makeHarness(check: () => Promise<unknown>) {
  let now = 10_000
  const timers = new Map<number, () => void>()
  let focusCb: (() => void) | null = null
  let nextId = 1
  const stop = startUpdatePoller({
    check,
    now: () => now,
    every: (tick) => {
      const id = nextId++
      timers.set(id, tick)
      return id
    },
    stopInterval: (id) => {
      timers.delete(id)
    },
    onRefocus: (trigger) => {
      focusCb = trigger
      return () => {
        if (focusCb === trigger) focusCb = null
      }
    },
  })
  return {
    fireTick: () => {
      for (const fn of timers.values()) fn()
    },
    fireFocus: () => focusCb?.(),
    stop: () => stop(),
    advance: (ms: number) => {
      now += ms
    },
  }
}

// Flush de microtareas: deja cerrar la promesa del check en curso.
async function settle() {
  await vi.runOnlyPendingTimersAsync()
}

describe('startUpdatePoller — la pildora vive sin cerrar la app', () => {
  beforeEach(() => {
    vi.useFakeTimers()
  })
  afterEach(() => {
    vi.useRealTimers()
  })

  it('comprueba por el intervalo, no por rachas de foco', async () => {
    const check = vi.fn(async () => ({}))
    const h = makeHarness(check)

    expect(check).not.toHaveBeenCalled()

    // primer intervalo: una comprobacion, y cada intervalo repite
    h.advance(UPDATE_POLL_INTERVAL_MS)
    h.fireTick()
    await settle()
    expect(check).toHaveBeenCalledTimes(1)

    h.advance(UPDATE_POLL_INTERVAL_MS)
    h.fireTick()
    await settle()
    expect(check).toHaveBeenCalledTimes(2)
  })

  it('el foco solo comprueba si ya hace tiempo de la ultima', async () => {
    const check = vi.fn(async () => ({}))
    const h = makeHarness(check)

    // foco inmediato tras el arranque: hace menos del minimo, no taladra el canal
    h.fireFocus()
    await settle()
    expect(check).toHaveBeenCalledTimes(0)

    h.advance(UPDATE_POLL_MIN_GAP_MS)
    h.fireFocus()
    h.fireFocus()
    await settle()
    // una sola comprobacion: la primera entra, la solapada no (sigue el umbral)
    expect(check).toHaveBeenCalledTimes(1)
  })

  it('un fallo del canal no rompe el ciclo', async () => {
    const check = vi
      .fn()
      .mockRejectedValueOnce(new Error('el canal respondio 503'))
      .mockResolvedValue({})
    const h = makeHarness(check)

    h.advance(UPDATE_POLL_INTERVAL_MS)
    h.fireTick()
    await settle()
    expect(check).toHaveBeenCalledTimes(1)

    // sigue vivo: el proximo intervalo vuelve a intentar
    h.advance(UPDATE_POLL_INTERVAL_MS)
    h.fireTick()
    await settle()
    expect(check).toHaveBeenCalledTimes(2)
  })

  it('una comprobacion en vuelo bloquea las solapadas', async () => {
    let resolveCheck: (v: unknown) => void = () => undefined
    const check = vi.fn(() => new Promise((r) => { resolveCheck = r }))
    const h = makeHarness(check)

    h.advance(UPDATE_POLL_INTERVAL_MS)
    h.fireTick()
    await settle()
    expect(check).toHaveBeenCalledTimes(1)

    // segundo disparo con la primera aun en vuelo: no hay dos HTTP abiertas
    h.advance(UPDATE_POLL_MIN_GAP_MS)
    h.fireTick()
    h.fireFocus()
    await settle()
    expect(check).toHaveBeenCalledTimes(1)

    resolveCheck({})
    await settle()

    // libre ya: el proximo intervalo entra
    h.advance(UPDATE_POLL_INTERVAL_MS)
    h.fireTick()
    await settle()
    expect(check).toHaveBeenCalledTimes(2)
  })

  it('stop limpia intervalos y foco sin dejar rastros', async () => {
    const check = vi.fn(async () => ({}))
    const h = makeHarness(check)
    h.stop()

    h.advance(UPDATE_POLL_INTERVAL_MS)
    h.fireTick()
    h.advance(UPDATE_POLL_MIN_GAP_MS)
    h.fireFocus()
    await settle()
    expect(check).not.toHaveBeenCalled()
  })
})
