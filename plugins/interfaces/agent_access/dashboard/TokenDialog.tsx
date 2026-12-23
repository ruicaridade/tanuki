import { useMutation } from '@tanstack/react-query'
import { useState } from 'react'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { Input } from '@/components/ui/input'
import { SelectItem } from '@/components/ui/select'
import { Dialog } from '@/ui/Dialog'
import { Notice } from '@/ui/Notice'
import { SelectField } from '@/ui/SelectField'
import { createToken, endpoint, expiry, reload, type AgentTokenSecret } from './api'
import { CopyField } from './CopyField'

const lifetimes = [30, 90, 365]

const Secret = ({ secret, close }: { secret: AgentTokenSecret; close: () => void }) => (
  <Dialog title="Copy your token" onClose={close}>
    <div className="grid grid-cols-1 gap-5 text-sm">
      <p className="leading-relaxed text-muted-foreground">
        Tanuki shows this token once. It works until {expiry(secret)} or until you revoke it.
      </p>
      <CopyField label="Token" value={secret.token} />
      <CopyField label="Address" value={endpoint} />
      <CopyField
        label="Claude Code command"
        value={`claude mcp add --scope user --transport http tanuki ${endpoint} --header "Authorization: Bearer ${secret.token}"`}
      />
      <div className="flex justify-end">
        <Button onClick={close}>Done</Button>
      </div>
    </div>
  </Dialog>
)

export const TokenDialog = ({ close }: { close: () => void }) => {
  const [name, setName] = useState('')
  const [days, setDays] = useState('90')
  const [canApprove, setCanApprove] = useState(false)
  const create = useMutation({
    mutationFn: () => createToken(name.trim(), Number(days), canApprove),
    onSuccess: reload,
  })
  if (create.data) {
    return <Secret secret={create.data} close={close} />
  }
  return (
    <Dialog title="Create token" onClose={close}>
      <form
        className="grid gap-5 text-sm"
        onSubmit={(event) => {
          event.preventDefault()
          create.mutate()
        }}
      >
        <label className="grid gap-2 font-medium">
          Name
          <Input
            data-initial-focus
            required
            maxLength={100}
            value={name}
            placeholder="Claude Code on my laptop"
            autoComplete="off"
            onChange={(event) => setName(event.target.value)}
          />
        </label>
        <div className="grid gap-2 font-medium">
          Expires after
          <SelectField aria-label="Expires after" value={days} onValueChange={setDays}>
            {lifetimes.map((lifetime) => (
              <SelectItem key={lifetime} value={String(lifetime)}>
                {lifetime} days
              </SelectItem>
            ))}
          </SelectField>
        </div>
        <label className="flex items-start gap-3">
          <Checkbox
            className="mt-0.5"
            checked={canApprove}
            onCheckedChange={(checked) => setCanApprove(checked === true)}
          />
          <span className="grid gap-1">
            <span className="font-medium">Can answer approvals</span>
            <span className="leading-relaxed text-muted-foreground">
              Approve or refuse a bot’s actions from this app. If the app runs tools without asking you,
              its agent can approve them on its own.
            </span>
          </span>
        </label>
        {create.error && <Notice error={create.error} />}
        <div className="flex justify-end gap-2">
          <Button type="button" variant="ghost" onClick={close}>
            Cancel
          </Button>
          <Button type="submit" disabled={create.isPending}>
            Create token
          </Button>
        </div>
      </form>
    </Dialog>
  )
}
