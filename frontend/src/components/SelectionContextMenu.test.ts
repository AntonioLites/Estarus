import { describe, expect, it } from 'vitest'
import { composerCopyPayload } from './SelectionContextMenu'

describe('composer copy menu', () => {
  it('copies the selection when there is one', () => {
    expect(composerCopyPayload('trozo', 'todo el prompt')).toBe('trozo')
  })

  it('copies the whole prompt when nothing is selected', () => {
    expect(composerCopyPayload('', 'Haz una pagoda')).toBe('Haz una pagoda')
    expect(composerCopyPayload('   ', 'Haz una pagoda')).toBe('Haz una pagoda')
  })
})
