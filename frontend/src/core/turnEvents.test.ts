import { describe, expect, it } from 'vitest'
import { acceptsTurnEvent } from './turnEvents'

describe('acceptsTurnEvent', () => {
  it('accepts only the active session and turn', () => {
    expect(acceptsTurnEvent(
      { session_id: 'session-b', turn_id: 'turn-b' },
      'session-b',
      'turn-b',
    )).toBe(true)
    expect(acceptsTurnEvent(
      { session_id: 'session-a', turn_id: 'turn-a' },
      'session-b',
      'turn-b',
    )).toBe(false)
    expect(acceptsTurnEvent(
      { session_id: 'session-b', turn_id: 'turn-old' },
      'session-b',
      'turn-b',
    )).toBe(false)
  })

  it('keeps backward-compatible global events without identity', () => {
    expect(acceptsTurnEvent({}, 'session-b', 'turn-b')).toBe(true)
    expect(acceptsTurnEvent({}, '', '')).toBe(true)
  })

  it('R54: without an active session, tagged events belong here only if the turn is the one we launched', () => {
    // Chat nuevo: los deltas del turno viejo revivían en la pantalla vacía.
    expect(acceptsTurnEvent(
      { session_id: 'session-a', turn_id: 'turn-a' },
      '',
      '',
    )).toBe(false)
    // La ventana arrancó ESTE turno (expectedTurn ya registrado) → vale.
    expect(acceptsTurnEvent(
      { session_id: 'session-a', turn_id: 'turn-a' },
      '',
      'turn-a',
    )).toBe(true)
    // Y aunque espere otro turno, la sesión manda: si no es la nuestra, fuera.
    expect(acceptsTurnEvent(
      { session_id: 'session-a', turn_id: 'turn-a' },
      '',
      'turn-otro',
    )).toBe(false)
  })
})

