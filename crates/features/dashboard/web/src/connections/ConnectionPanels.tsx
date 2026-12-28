import { ExtensionSlot } from '@/extensions/ExtensionSlot'
import type { ConnectionProps } from '@/extensions/types'
import { ListSkeleton } from '@/ui/Loading'

export const ConnectionPanels = (context: ConnectionProps) => (
  <ExtensionSlot
    name="connections.panels"
    context={context}
    loading={<ListSkeleton count={1} label="connection details" />}
  />
)
