import { useEffect, useRef } from 'react'

const guards = new Set<symbol>()
const publish = () => { void window.api?.window.setReleaseBlocked?.(guards.size > 0).catch(() => {}) }

export function useWindowReleaseGuard(blocked: boolean) {
  const token = useRef(Symbol('window-release-guard'))
  useEffect(() => {
    const key = token.current
    if (blocked) guards.add(key)
    publish()
    return () => { guards.delete(key); publish() }
  }, [blocked])
}

export function useDialogReleaseGuard() {
  useEffect(() => {
    const key = Symbol('open-dialog')
    const update = () => {
      const blocked = Boolean(document.querySelector('[role="dialog"], [role="alertdialog"]'))
      if (blocked === guards.has(key)) return
      if (blocked) guards.add(key)
      else guards.delete(key)
      publish()
    }
    const observer = new MutationObserver(update)
    observer.observe(document.body, { childList: true, subtree: true })
    update()
    return () => { observer.disconnect(); guards.delete(key); publish() }
  }, [])
}
