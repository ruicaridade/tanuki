import { useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { Brain, Plus } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { ListPageSkeleton } from '@/PageSkeleton'
import type { PageProps } from '@/extensions/types'
import { label } from '../api'
import { go, href } from '../navigation'
import { Dialog } from '../ui/Dialog'
import { Notice } from '../ui/Notice'
import { PageActions, PageToolbar } from '../ui/PageHeader'
import { Row, RowGroup, RowMeta } from '../ui/Rows'
import { SearchInput } from '../ui/SearchInput'
import { ModelForm } from './ModelForm'
import { modelsQuery, providersQuery } from './models'

export const Models = ({ item, action }: PageProps) => {
  const [search, setSearch] = useState('')
  const models = useQuery(modelsQuery)
  const providers = useQuery(providersQuery)
  const error = models.error ?? providers.error
  if (!models.data || !providers.data) {
    return error ? (
      <Notice error={error} retry={() => void Promise.all([models.refetch(), providers.refetch()])} />
    ) : (
      <ListPageSkeleton label="models" />
    )
  }
  const term = search.trim().toLowerCase()
  const shown = models.data.filter((model) =>
    [model.name, model.description, model.provider_model, label(model.runtime)]
      .join(' ')
      .toLowerCase()
      .includes(term),
  )
  const adding = action === 'create'
  const current = adding ? undefined : models.data.find((model) => model.id === item)
  const close = () => go('models')
  return (
    <>
      <PageActions>
        <Button size="sm" asChild>
          <a href={href('models', 'new', 'create')}>
            <Plus />
            Add model
          </a>
        </Button>
      </PageActions>
      <PageToolbar>
        <SearchInput
          className="max-w-64"
          aria-label="Search models"
          placeholder="Search models…"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
        />
      </PageToolbar>
      {error && <Notice error={error} />}
      {shown.length > 0 && (
        <RowGroup title="Models" count={shown.length}>
          {shown.map((model) => (
            <Row key={model.id} href={href('models', model.id)}>
              <Brain aria-hidden className="size-4 shrink-0 text-muted-foreground" />
              <span className="max-w-[45%] shrink-0 truncate font-medium">{model.name}</span>
              <span className="min-w-0 flex-1 truncate text-muted-foreground">{model.description}</span>
              {!model.offered && <Badge variant="outline">Unavailable</Badge>}
              {model.default && <Badge>Default</Badge>}
              <Badge variant="secondary" className="max-sm:hidden">
                {label(model.runtime)}
              </Badge>
              <RowMeta className="w-12 text-right max-sm:hidden">
                {model.bots.length + (model.bots.length === 1 ? ' bot' : ' bots')}
              </RowMeta>
            </Row>
          ))}
        </RowGroup>
      )}
      {!shown.length && (
        <Notice>
          <Brain aria-hidden className="size-7 stroke-[1.5]" />
          {models.data.length ? 'No matching models.' : 'Add a model so your bots can think.'}
        </Notice>
      )}
      {(adding || current) && (
        <Dialog title={current ? 'Edit model' : 'Add model'} onClose={close}>
          <ModelForm key={current?.id} model={current} providers={providers.data} onDone={close} />
        </Dialog>
      )}
    </>
  )
}
