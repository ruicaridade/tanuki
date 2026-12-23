import { Checkbox } from '@/components/ui/checkbox'
import { useMutation } from '@tanstack/react-query'
import { useRef } from 'react'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Dialog } from '@/ui/Dialog'
import { Notice } from '@/ui/Notice'
import { request } from '@/api'
import { packages, reload, type SkillPackage } from './api'

type Props = {
  existing?: SkillPackage
  remove?: boolean
  close: () => void
}

export const PackageDialog = ({ existing, remove, close }: Props) => {
  const form = useRef<HTMLFormElement>(null)
  const title = remove ? 'Remove package' : existing ? 'Update GitHub access' : 'Install from GitHub'
  const submit = useMutation({
    mutationFn: async () => {
      const path = packages + '/' + existing?.id
      if (remove) {
        return request(path, 'DELETE')
      }
      if (!form.current) {
        return
      }
      const fields = new FormData(form.current)
      const token = String(fields.get('token')).trim() || null
      if (existing) {
        return request(path + '/refresh', 'POST', { token })
      }
      const repository = String(fields.get('repository'))
        .trim()
        .replace(/^https:\/\/github\.com\//i, '')
        .replace(/\/$/, '')
        .replace(/\.git$/, '')
      if (!/^[\w-]+\/[\w.-]+$/.test(repository)) {
        throw new Error('Use a GitHub repository URL or owner/repository.')
      }
      const directory = String(fields.get('directory')).trim().replace(/^\.\//, '').replace(/\/$/, '')
      return request(packages, 'POST', {
        repository,
        directory,
        token,
        releases_only: fields.has('releases'),
      })
    },
    onSuccess: async () => {
      await reload()
      close()
    },
  })
  return (
    <Dialog title={title} onClose={close}>
      <form
        className="grid gap-5 text-sm"
        ref={form}
        onSubmit={(event) => {
          event.preventDefault()
          submit.mutate()
        }}
      >
        {remove && existing ? (
          <p>
            Remove <strong className="wrap-anywhere">{existing.name ?? existing.repository}</strong> and
            its saved access from this deployment? All bots will lose its enabled skills on their next
            turn.
          </p>
        ) : (
          <>
            {!existing ? (
              <>
                <p className="leading-relaxed text-muted-foreground">
                  Choose a trusted Claude Code or Codex plugin. Tanuki imports skill files only. All
                  skills start disabled.
                </p>
                <label className="grid gap-2 font-medium">
                  GitHub repository
                  <Input
                    data-initial-focus
                    required
                    name="repository"
                    placeholder="owner/repository"
                    autoComplete="off"
                  />
                </label>
                <label className="grid gap-2 font-medium">
                  Plugin folder (optional)
                  <Input name="directory" placeholder="plugins/my-plugin" autoComplete="off" />
                  <span className="font-normal text-muted-foreground">
                    Leave blank to find a single plugin automatically.
                  </span>
                </label>
                <label className="flex items-start gap-3">
                  <Checkbox name="releases" className="mt-0.5" />
                  <span className="grid gap-1">
                    <span className="font-medium">Only follow GitHub Releases</span>
                    <span className="text-muted-foreground">
                      Leave off to follow plugin versions on the default branch, or each commit if no
                      version is declared.
                    </span>
                  </span>
                </label>
              </>
            ) : (
              <p className="wrap-anywhere">{existing.repository}</p>
            )}
            <label className="grid gap-2 font-medium">
              GitHub token{!existing && ' (private repositories only)'}
              <Input
                name="token"
                required={!!existing}
                type="password"
                autoComplete="new-password"
                maxLength={512}
              />
              <span className="font-normal leading-relaxed text-muted-foreground">
                Use a fine-grained token with read-only Contents access to this repository. Tanuki stores
                it encrypted for hourly checks.{existing && ' Saving installs the newest version.'}
              </span>
            </label>
          </>
        )}
        {submit.error && <Notice error={submit.error} />}
        <div className="flex justify-end gap-2">
          <Button type="button" variant="ghost" onClick={close}>
            Cancel
          </Button>
          <Button variant={remove ? 'destructive' : 'default'} type="submit" disabled={submit.isPending}>
            {remove ? 'Remove package' : existing ? 'Save and update' : 'Install package'}
          </Button>
        </div>
      </form>
    </Dialog>
  )
}
