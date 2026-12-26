import { createContext, use, useMemo, useState, type ReactNode } from 'react'
import { createPortal } from 'react-dom'

type Hosts = { crumb: Element | null; actions: Element | null; toolbar: Element | null }
type Host = keyof Hosts
type Register = (host: Host) => (element: Element | null) => void

const empty: Hosts = { crumb: null, actions: null, toolbar: null }
const HostsContext = createContext(empty)

export const PageHeaderProvider = ({ children }: { children: (register: Register) => ReactNode }) => {
  const [hosts, setHosts] = useState(empty)
  const refs = useMemo(() => {
    const register: Register = (host) => (element) =>
      setHosts((current) => ({ ...current, [host]: element }))
    return {
      crumb: register('crumb'),
      actions: register('actions'),
      toolbar: register('toolbar'),
    }
  }, [])
  return <HostsContext value={hosts}>{children((host) => refs[host])}</HostsContext>
}

const Fill = ({ host, children }: { host: Host; children: ReactNode }) => {
  const element = use(HostsContext)[host]
  return element && createPortal(children, element)
}

export const PageCrumb = ({ children }: { children: ReactNode }) => <Fill host="crumb">{children}</Fill>
export const PageActions = ({ children }: { children: ReactNode }) => (
  <Fill host="actions">{children}</Fill>
)
export const PageToolbar = ({ children }: { children: ReactNode }) => (
  <Fill host="toolbar">{children}</Fill>
)
