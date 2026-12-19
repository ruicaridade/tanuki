import { SelectItem } from '@/components/ui/select'
import { SelectField } from '@/ui/SelectField'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Label } from '@/components/ui/label'
import { Textarea } from '@/components/ui/textarea'
import type { CodeStep, Workspace } from './api'
import { matchesPolicy } from './workflow'

type Props = {
  step: CodeStep
  number: number
  runners: Workspace['runners']
  policy: Workspace['workflow_code']
  replace: (step: CodeStep) => void
}

export const CodeFields = ({ step, number, policy, runners, replace }: Props) => {
  const current = runners.find((option) => option.language === step.language)
  const changeLanguage = (language: string) => {
    const next = runners.find((option) => option.language === language)
    if (next) {
      replace({
        ...step,
        language,
        source: step.source === current?.template ? next.template : step.source,
      })
    }
  }
  return (
    <>
      {runners.length > 1 || (!current && runners.length > 0) ? (
        <SelectField
          value={step.language}
          aria-label={'Language for step ' + number}
          onValueChange={changeLanguage}
        >
          {!current && (
            <SelectItem value={step.language} disabled>
              {step.language} unavailable
            </SelectItem>
          )}
          {runners.map((runner) => (
            <SelectItem key={runner.language} value={runner.language}>
              {runner.label}
            </SelectItem>
          ))}
        </SelectField>
      ) : (
        <Label htmlFor={'source-' + step.id}>{current?.label ?? step.language}</Label>
      )}
      <Textarea
        id={'source-' + step.id}
        aria-label={step.language + ' for step ' + number}
        spellCheck={false}
        autoCapitalize="off"
        maxLength={16000}
        value={step.source}
        onChange={(event) => replace({ ...step, source: event.target.value })}
        className="field-sizing-fixed min-h-36 resize-y font-mono text-xs leading-relaxed"
      />
      <p>
        Each input has a <code>step_id</code> and a <code>result</code>. Return text or a result with{' '}
        <code>text</code>, <code>data</code> or <code>files</code>.
      </p>
      {policy ? (
        <div className="space-y-2">
          <div className="flex flex-wrap gap-1">
            <Badge variant="secondary">
              {policy.isolation === 'local' ? 'Local · no isolation' : 'Isolated'}
            </Badge>
            <Badge variant="secondary">{policy.network ? 'Network on' : 'Network off'}</Badge>
            <Badge variant="secondary">{policy.timeout_seconds}s limit</Badge>
          </div>
          <p>
            Only run code you trust.{' '}
            {policy.isolation === 'local' && 'This code runs directly on the host. '}
            Only workspace admins can activate code.
          </p>
          {!matchesPolicy(step, policy) && (
            <>
              <p className="text-destructive">
                Sandbox settings changed. Review them before running this code again.
              </p>
              <Button size="sm" variant="outline" onClick={() => replace({ ...step, policy })}>
                Accept new settings
              </Button>
            </>
          )}
        </div>
      ) : (
        <p className="text-destructive">Code is unavailable for this trigger, deployment or account.</p>
      )}
    </>
  )
}
