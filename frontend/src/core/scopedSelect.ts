/** Ctrl+A scoped to one pane (activity body or chat bubble), never the whole thread. */

export function isSelectAllChord(event: { ctrlKey: boolean; metaKey: boolean; key: string }) {
  return (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'a'
}

export function selectElementContents(host: HTMLElement | null) {
  if (!host) return
  const sel = window.getSelection()
  if (!sel) return
  sel.removeAllRanges()
  const range = document.createRange()
  range.selectNodeContents(host)
  sel.addRange(range)
}

export function resolveScopedSelectHost(from: Element | null): HTMLElement | null {
  if (!from) return null
  const direct = from.closest('.activity-body, .msg-bubble') as HTMLElement | null
  if (direct) return direct
  const row = from.closest('.activity-row') as HTMLElement | null
  if (row) return (row.querySelector('.activity-body') as HTMLElement | null) || null
  const message = from.closest('.new-message') as HTMLElement | null
  if (message) {
    return (
      (message.querySelector('.msg-bubble') as HTMLElement | null)
      || (message.querySelector('.msg-body') as HTMLElement | null)
      || null
    )
  }
  return null
}

function elementFromNode(node: Node | null): Element | null {
  if (!node) return null
  return node.nodeType === Node.ELEMENT_NODE ? (node as Element) : node.parentElement
}

let lastScopedSelectHost: HTMLElement | null = null
let scopedSelectAllBound = false

export function rememberScopedSelectHost(from: Element | null) {
  const host = resolveScopedSelectHost(from)
  if (host) lastScopedSelectHost = host
}

export function ensureScopedSelectAll() {
  if (scopedSelectAllBound || typeof document === 'undefined') return
  scopedSelectAllBound = true
  document.addEventListener('pointerdown', (event) => {
    if (event.target instanceof Element) rememberScopedSelectHost(event.target)
  }, true)
  document.addEventListener('keydown', (event) => {
    if (!isSelectAllChord(event) || event.altKey) return
    const target = event.target
    if (target instanceof HTMLTextAreaElement || target instanceof HTMLInputElement) return

    const sel = window.getSelection()
    const fromSel = elementFromNode(sel?.anchorNode || null)
    const fromTarget = target instanceof Element ? target : null
    const host = resolveScopedSelectHost(fromTarget)
      || resolveScopedSelectHost(fromSel)
      || (lastScopedSelectHost && document.contains(lastScopedSelectHost) ? lastScopedSelectHost : null)

    if (!host) return
    event.preventDefault()
    event.stopPropagation()
    selectElementContents(host)
  }, true)
}
