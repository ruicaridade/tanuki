import { ListSkeleton } from '@/ui/Loading'
import { useState } from 'react'
import { FolderSearch, Search } from 'lucide-react'
import { useQuery } from '@tanstack/react-query'
import { Button } from '@/components/ui/button'
import { Dialog } from '@/ui/Dialog'
import { Notice } from '@/ui/Notice'
import { SearchInput } from '@/ui/SearchInput'
import { base, botPath, request, type Bot } from '../api'

type Folders = { files: { id: string; name: string }[]; incomplete: boolean }
export const DriveFolders = ({ bot, onSelect }: { bot: Bot; onSelect: (id: string) => void }) => {
  const [open, setOpen] = useState(false)
  const [search, setSearch] = useState('')
  const [term, setTerm] = useState('')
  const folders = useQuery({
    queryKey: ['connections', 'folders', bot.id, term],
    queryFn: () =>
      request<Folders>(
        base + '/google_drive' + botPath(bot) + '/folders?search=' + encodeURIComponent(term),
      ),
    enabled: open,
    gcTime: 0,
    staleTime: 0,
  })
  return (
    <>
      <Button size="sm" type="button" variant="outline" onClick={() => setOpen(true)}>
        <FolderSearch />
        Find folder
      </Button>
      {open && (
        <Dialog title={'Folders available to ' + bot.display_name} onClose={() => setOpen(false)}>
          <form
            className="flex items-center gap-2 mb-4"
            onSubmit={(event) => {
              event.preventDefault()
              setTerm(search.trim())
            }}
          >
            <SearchInput
              aria-label="Folder name"
              placeholder="Search by folder name…"
              maxLength={200}
              value={search}
              onChange={(event) => setSearch(event.target.value)}
            />
            <Button type="submit" size="icon" aria-label="Search folders">
              <Search />
            </Button>
          </form>
          {folders.error || !folders.data ? (
            folders.error ? (
              <Notice error={folders.error} retry={() => void folders.refetch()} />
            ) : (
              <ListSkeleton label="folders" />
            )
          ) : (
            <>
              {!folders.data.files.length && (
                <Notice>No folders found. Check the bot’s shared drive permissions.</Notice>
              )}
              {folders.data.files.map((item) => (
                <button
                  type="button"
                  key={item.id}
                  className="grid w-full gap-1 text-left rounded-lg p-3 hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring"
                  onClick={() => {
                    onSelect(item.id)
                    setOpen(false)
                  }}
                >
                  <strong className="truncate">{item.name}</strong>
                  <small className="break-all">{item.id}</small>
                </button>
              ))}
              {folders.data.incomplete && (
                <p className="text-sm text-muted-foreground">
                  More results may be available. Refine your search.
                </p>
              )}
            </>
          )}
        </Dialog>
      )}
    </>
  )
}
