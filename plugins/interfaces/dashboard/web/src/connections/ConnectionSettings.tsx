import { ConnectionSkeleton } from './ConnectionSkeleton'
import { useState } from 'react'
import { useMutation } from '@tanstack/react-query'
import { Check, Radio, Trash2 } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { Dialog } from '@/ui/Dialog'
import { Notice } from '@/ui/Notice'
import { dateTime, label, request, type Workspace } from '../api'
import { go } from '../navigation'
import { AssignedBots } from './Assignments'
import { ConnectionForm } from './ConnectionForm'
import { ConnectionPanels } from './ConnectionPanels'
import { ConnectionIcon } from './ConnectionIcon'
import {
  connectionPath,
  refresh,
  useResource,
  type Detail as ConnectionDetail,
  type Provider,
} from './api'

export const ConnectionSettings = ({
  workspace,
  provider,
  name,
}: {
  workspace: Workspace
  provider: Provider
  name: string
}) => {
  const path = connectionPath({ plugin: provider.plugin, name })
  const query = useResource<ConnectionDetail>(path)
  const [removing, setRemoving] = useState(false)
  const [tab, setTab] = useState('access')
  const remove = useMutation({
    mutationFn: () => request(path, 'DELETE'),
    onSuccess: async () => {
      go('connections')
      await refresh()
    },
  })
  const check = useMutation({ mutationFn: () => request(path + '/check', 'POST') })
  const connection = query.data
  if (!connection) {
    return query.error ? (
      <Notice error={query.error} retry={() => void query.refetch()} />
    ) : (
      <ConnectionSkeleton />
    )
  }
  return (
    <div className="grid gap-6">
      <div className="flex flex-wrap items-center gap-4">
        <ConnectionIcon plugin={provider.plugin} />
        <div className="min-w-0 flex-1">
          <h2 className="truncate text-xl">{name}</h2>
          <p className="text-sm text-muted-foreground">
            {label(provider.plugin)} · Updated {dateTime(connection.updated_at)}
          </p>
        </div>
        {provider.checkable && (
          <Button variant="outline" size="sm" disabled={check.isPending} onClick={() => check.mutate()}>
            {check.isSuccess ? <Check className="text-success" /> : <Radio />}
            {check.isPending ? 'Checking…' : check.isSuccess ? 'Check again' : 'Test connection'}
          </Button>
        )}
      </div>
      {check.error && <Notice error={check.error} />}
      {check.isSuccess && (
        <p role="status" className="text-sm text-success">
          Access verified at {dateTime(new Date(check.submittedAt).toISOString())}.
        </p>
      )}
      <Tabs value={tab} onValueChange={setTab} className="gap-6">
        <TabsList variant="line" aria-label="Connection settings">
          <TabsTrigger value="access">Bot access</TabsTrigger>
          <TabsTrigger value="settings">Settings</TabsTrigger>
        </TabsList>
        <TabsContent value="access" className="grid gap-7 data-[state=inactive]:hidden">
          <AssignedBots workspace={workspace} connection={connection} />
          <ConnectionPanels workspace={workspace} connection={connection} />
        </TabsContent>
        <TabsContent value="settings" className="grid gap-8 data-[state=inactive]:hidden">
          <ConnectionForm
            workspace={workspace}
            provider={provider}
            existing={connection}
            onSaved={() => {
              check.reset()
            }}
          />
          <section className="flex flex-wrap items-center justify-between gap-3 rounded-xl border bg-card p-4">
            <p className="text-sm text-muted-foreground">
              {connection.bots.length
                ? 'Disconnect all bots before deleting.'
                : 'Delete this connection and its credentials.'}
            </p>
            <Button
              variant="outline"
              className="text-destructive"
              disabled={!!connection.bots.length}
              onClick={() => setRemoving(true)}
            >
              <Trash2 />
              Delete connection
            </Button>
          </section>
        </TabsContent>
      </Tabs>
      {removing && (
        <Dialog title="Delete connection?" onClose={() => setRemoving(false)}>
          <p className="mb-5 text-sm">This permanently removes {name} from Tanuki.</p>
          {remove.error && <Notice error={remove.error} />}
          <div className="flex justify-end gap-2">
            <Button variant="ghost" onClick={() => setRemoving(false)}>
              Cancel
            </Button>
            <Button variant="destructive" onClick={() => remove.mutate()} disabled={remove.isPending}>
              Delete
            </Button>
          </div>
        </Dialog>
      )}
    </div>
  )
}
