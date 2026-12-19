import { createContext, useContext } from 'react'
import type { Workspace } from '@/api'

export const WorkspaceContext = createContext<Workspace | null>(null)
export const useWorkspace = () => {
  const workspace = useContext(WorkspaceContext)
  if (!workspace) {
    throw new Error('Workspace unavailable outside the dashboard')
  }
  return workspace
}
