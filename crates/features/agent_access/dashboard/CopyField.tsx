import { useState } from 'react'
import { Check, Copy } from 'lucide-react'
import { Button } from '@/components/ui/button'

export const CopyField = ({ label, value }: { label: string; value: string }) => {
  const [status, setStatus] = useState<'copied' | 'failed'>()
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(value)
      setStatus('copied')
      setTimeout(() => setStatus(undefined), 1500)
    } catch {
      setStatus('failed')
    }
  }
  return (
    <div className="grid gap-2">
      <div className="flex items-center justify-between gap-2">
        <span className="font-medium">{label}</span>
        <Button type="button" size="sm" variant="ghost" onClick={() => void copy()}>
          {status === 'copied' ? <Check /> : <Copy />}
          {status === 'copied' ? 'Copied' : 'Copy'}
          <span className="sr-only">{label}</span>
        </Button>
      </div>
      <code className="rounded-lg border bg-muted p-3 text-xs leading-relaxed break-all select-all">
        {value}
      </code>
      {status === 'failed' && (
        <span role="alert">Couldn’t copy. Select the text to copy it manually.</span>
      )}
    </div>
  )
}
