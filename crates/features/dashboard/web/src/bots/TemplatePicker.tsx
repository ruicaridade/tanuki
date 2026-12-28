import type { ReactNode } from 'react'
import { useMutation, useQuery } from '@tanstack/react-query'
import { Plus } from 'lucide-react'
import { Skeleton } from '@/components/ui/skeleton'
import { Loading } from '@/ui/Loading'
import { client, type Workspace } from '../api'
import { Notice } from '../ui/Notice'
import { AvatarPreview } from './AvatarPreview'
import { avatarLayers } from './avatars'
import type { ProfileDraft } from './Profile'
import { draftFrom, templateQuery, templatesQuery } from './templates'

const grid = 'grid grid-cols-1 gap-2 @xl:grid-cols-2 @4xl:grid-cols-3'

type ChoiceProps = {
  icon: ReactNode
  title: string
  description: string
  disabled: boolean
  onClick: () => void
}

const Choice = ({ icon, title, description, disabled, onClick }: ChoiceProps) => (
  <button
    type="button"
    disabled={disabled}
    className="flex min-w-0 items-start gap-3 rounded-xl border bg-card p-3.5 text-left transition-colors duration-75 hover:bg-muted/60 focus-visible:-outline-offset-2 disabled:opacity-60"
    onClick={onClick}
  >
    <span className="grid size-10 shrink-0 place-items-center rounded-[28%] bg-muted text-muted-foreground">
      {icon}
    </span>
    <span className="grid min-w-0 gap-0.5 text-sm">
      <span className="font-medium">{title}</span>
      <span className="leading-snug text-muted-foreground">{description}</span>
    </span>
  </button>
)

type Props = { workspace: Workspace; onPick: (draft: ProfileDraft) => void }

export const TemplatePicker = ({ workspace, onPick }: Props) => {
  const templates = useQuery(templatesQuery)
  const layers = useQuery(avatarLayers)
  const pick = useMutation({
    mutationFn: (name: string) => client.fetchQuery(templateQuery(name)),
    onSuccess: (template) => onPick(draftFrom(template, workspace)),
  })
  const error = templates.error ?? pick.error
  return (
    <div className="@container mx-auto w-full max-w-5xl px-4 py-6 md:px-8 md:py-8">
      <h2 className="mb-4 text-base">Start from</h2>
      {error && <Notice error={error} />}
      <div className={grid}>
        <Choice
          icon={<Plus className="size-4.5" />}
          title="Blank bot"
          description="Write everything yourself."
          disabled={pick.isPending}
          onClick={() => onPick({})}
        />
        {templates.data?.map(({ name, display_name, description, avatar }) => (
          <Choice
            key={name}
            icon={layers.data && <AvatarPreview avatar={avatar} layers={layers.data} />}
            title={display_name}
            description={description}
            disabled={pick.isPending}
            onClick={() => pick.mutate(name)}
          />
        ))}
      </div>
      {templates.isPending && (
        <Loading label="templates" className={grid + ' mt-2'}>
          {Array.from({ length: 6 }, (_, index) => (
            <Skeleton key={index} className="h-18 rounded-xl" />
          ))}
        </Loading>
      )}
    </div>
  )
}
