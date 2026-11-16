export type AdminPrefs = {
  showToksIndicator: boolean
  showChatLogs: boolean
}

const KEY_TOKS = 'estarus_admin_show_toks'
const KEY_CHAT_LOGS = 'estarus_admin_show_chat_logs'

export function readAdminPrefs(): AdminPrefs {
  return {
    showToksIndicator: localStorage.getItem(KEY_TOKS) !== 'false',
    showChatLogs: localStorage.getItem(KEY_CHAT_LOGS) === 'true',
  }
}

export function setShowToksIndicator(enabled: boolean) {
  localStorage.setItem(KEY_TOKS, enabled ? 'true' : 'false')
  window.dispatchEvent(new Event('estarus-admin-prefs'))
}

export function setShowChatLogsPref(enabled: boolean) {
  localStorage.setItem(KEY_CHAT_LOGS, enabled ? 'true' : 'false')
  window.dispatchEvent(new Event('estarus-admin-prefs'))
}
