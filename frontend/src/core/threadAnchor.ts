import { useLayoutEffect, useRef, useState, type RefObject } from 'react'

export const HOLD_THREAD_EVENT = 'estarus:hold-thread'

/** Expand below the toggle and keep the click target under the pointer (Cursor-style). */
export function useExpandAnchor<T extends HTMLElement = HTMLElement>(initial = false): {
  open: boolean
  toggle: () => void
  ref: RefObject<T | null>
} {
  const ref = useRef<T | null>(null)
  const [open, setOpen] = useState(initial)
  const topRef = useRef<number | null>(null)

  const toggle = () => {
    const node = ref.current
    if (node) {
      topRef.current = node.getBoundingClientRect().top
      node.closest('.new-thread')?.dispatchEvent(new CustomEvent(HOLD_THREAD_EVENT, { bubbles: true }))
    }
    setOpen((value) => !value)
  }

  useLayoutEffect(() => {
    const top = topRef.current
    const node = ref.current
    topRef.current = null
    if (top == null || !node) return
    const thread = node.closest('.new-thread') as HTMLElement | null
    if (!thread) return
    const delta = node.getBoundingClientRect().top - top
    if (Math.abs(delta) >= 1) thread.scrollTop += delta
  }, [open])

  return { open, toggle, ref }
}
