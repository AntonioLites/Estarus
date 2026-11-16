// Perfil de usuario: tipo compartido + helpers de persistencia (localStorage).
// El editor visual vive en ProfileEditor.tsx; este módulo solo guarda los
// datos que comparten App, Settings y el propio editor.

export type UserProfile = {
  name: string
  color: string
  photo: string
}

const colors = ['#14b8a6', '#3b82f6', '#22c55e', '#f43f5e', '#a855f7', '#f59e0b']

export function readUserProfile(): UserProfile {
  try {
    const raw = localStorage.getItem('estarus_profile')
    if (raw) return JSON.parse(raw) as UserProfile
  } catch { /* ignore */ }
  return { name: 'AntonioLites', color: colors[0], photo: '' }
}

export function saveUserProfile(profile: UserProfile) {
  localStorage.setItem('estarus_profile', JSON.stringify(profile))
}
