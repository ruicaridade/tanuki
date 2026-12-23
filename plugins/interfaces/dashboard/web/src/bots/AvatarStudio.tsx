import { Skeleton } from '@/components/ui/skeleton'
import { Loading } from '@/ui/Loading'
import { useState } from 'react'
import { Dices, RotateCcw } from 'lucide-react'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { AvatarOptions } from './AvatarOptions'
import { label, type Avatar } from '../api'
import { Notice } from '../ui/Notice'
import { AvatarPreview } from './AvatarPreview'
import { groups, shuffleAvatar, type Layer } from './avatars'

type Props = {
  initial: Avatar
  layers?: Layer[]
  error: Error | null
  retry: () => void
  onApply: (avatar: Avatar) => void
  onClose: () => void
}

export const AvatarStudio = ({ initial, layers, error, retry, onApply, onClose }: Props) => {
  const [avatar, setAvatar] = useState(initial)
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) {
          onClose()
        }
      }}
    >
      <DialogContent className="grid h-[min(43rem,92dvh)] sm:h-[min(37rem,92dvh)] grid-cols-1 grid-rows-[auto_minmax(0,1fr)_auto] gap-0 overflow-hidden p-0 sm:max-w-3xl">
        <DialogHeader className="gap-1 px-5 py-4 text-left">
          <DialogTitle>Edit avatar</DialogTitle>
          <DialogDescription className="sr-only">
            Choose an animal, face, accessories and backdrop, then apply it to the profile.
          </DialogDescription>
        </DialogHeader>
        {layers ? (
          <div className="grid min-h-0 grid-cols-1 grid-rows-[auto_minmax(0,1fr)] border-y sm:grid-cols-[35%_1fr] sm:grid-rows-1">
            <div className="flex items-center justify-center gap-4 border-b bg-muted/50 p-3 sm:flex-col sm:border-r sm:border-b-0 sm:p-4">
              <div className="size-20 shrink-0 rounded-2xl shadow-sm sm:aspect-square sm:h-auto sm:w-full sm:max-w-[min(12rem,32dvh)] sm:rounded-[26%]">
                <AvatarPreview avatar={avatar} layers={layers} />
              </div>
              <div className="grid gap-2 sm:justify-items-center sm:gap-4">
                <p className="font-semibold sm:text-lg" aria-live="polite">
                  {label(avatar.animal)}
                </p>
                <div className="flex gap-2">
                  <Button variant="outline" size="sm" onClick={() => setAvatar(shuffleAvatar(layers))}>
                    <Dices /> Shuffle
                  </Button>
                  <Button
                    variant="outline"
                    size="icon-sm"
                    aria-label="Reset avatar"
                    title="Reset avatar"
                    onClick={() => setAvatar(initial)}
                  >
                    <RotateCcw />
                  </Button>
                </div>
              </div>
            </div>
            <Tabs defaultValue="Animal" className="min-h-0 min-w-0 gap-0">
              <TabsList
                aria-label="Avatar options"
                className="mx-3 mt-3 w-auto shrink-0 sm:mx-5 sm:mt-5"
              >
                {groups.map(({ title }) => (
                  <TabsTrigger
                    key={title}
                    value={title}
                    className="px-0.5 text-[11px] min-[380px]:text-xs sm:px-2 sm:text-sm"
                  >
                    {title}
                  </TabsTrigger>
                ))}
              </TabsList>
              {groups.map((group) => (
                <TabsContent
                  key={group.title}
                  value={group.title}
                  className="min-h-0 overflow-y-auto overscroll-contain p-3 sm:px-5 sm:py-4"
                >
                  {group.layers.map((field) => (
                    <AvatarOptions
                      key={field}
                      field={field}
                      avatar={avatar}
                      layers={layers}
                      grouped={group.layers.length > 1}
                      onChange={setAvatar}
                    />
                  ))}
                </TabsContent>
              ))}
            </Tabs>
          </div>
        ) : error ? (
          <Notice error={error} retry={retry} />
        ) : (
          <Loading
            label="avatar options"
            className="grid min-h-0 content-start grid-cols-4 gap-3 overflow-hidden border-y p-5 sm:grid-cols-6"
            count={18}
          >
            <Skeleton className="aspect-square rounded-2xl" />
          </Loading>
        )}
        <div className="flex justify-end gap-2 px-4 py-3">
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button disabled={!layers} onClick={() => onApply(avatar)}>
            Use avatar
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  )
}
