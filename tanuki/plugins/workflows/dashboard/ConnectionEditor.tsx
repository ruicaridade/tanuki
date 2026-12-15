import { useState } from 'react'
import { Unplug } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { SelectItem } from '@/components/ui/select'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { Dialog } from '@/ui/Dialog'
import { SelectField } from '@/ui/SelectField'
import { label, type ConnectionCondition, type WorkflowStep } from './api'
import { comparisons } from './connectionLabels'
import { disconnect, setCondition, type Connection } from './graph'

type Props = {
  steps: WorkflowStep[]
  connection: Connection
  update: (steps: WorkflowStep[]) => void
  close: () => void
}
type Operator = ConnectionCondition['operator']
type ValueKind = 'text' | 'number' | 'boolean' | 'presence'
const operators: Record<ValueKind, [Operator, ...Operator[]]> = {
  text: ['equals', 'not_equals', 'contains', 'starts_with'],
  number: ['equals', 'not_equals', 'greater_than', 'at_least', 'less_than', 'at_most'],
  boolean: ['equals', 'not_equals'],
  presence: ['exists', 'missing'],
}

export const ConnectionEditor = ({ steps, connection, update, close }: Props) => {
  const source = steps.find((s) => s.id === connection.source)
  const target = steps.find((s) => s.id === connection.target)
  if (!source || !target || target.kind === 'trigger') {
    return null
  }
  const title = (step: WorkflowStep) => label(step.kind) + ' #' + (steps.indexOf(step) + 1)
  const fixed =
    source.kind === 'trigger'
      ? 'Set filters on the trigger to choose when this workflow starts.'
      : target.kind === 'output' && target.delivery === 'origin'
        ? 'The first agent replies automatically. Choose a different delivery to use a condition.'
        : null
  const fallback = steps.find(
    (step) =>
      step.kind !== 'trigger' &&
      step !== target &&
      step.input_conditions?.[source.id]?.operator === 'otherwise',
  )
  return (
    <Dialog title={title(source) + ' → ' + title(target)} onClose={close}>
      <RuleForm
        condition={target.input_conditions?.[source.id]}
        fixed={fixed}
        fallback={fallback && title(fallback)}
        textOnly={source.kind === 'agent'}
        apply={(condition) => update(setCondition(steps, connection, condition))}
        remove={() => update(disconnect(steps, connection))}
        close={close}
      />
    </Dialog>
  )
}

type RuleProps = {
  condition?: ConnectionCondition
  fixed: string | null
  fallback?: string
  textOnly: boolean
  apply: (condition?: ConnectionCondition) => void
  remove: () => void
  close: () => void
}

const RuleForm = ({ condition, fixed, fallback, textOnly, apply, remove, close }: RuleProps) => {
  const [mode, setMode] = useState(
    !condition ? 'always' : condition.operator === 'otherwise' ? 'otherwise' : 'when',
  )
  const [field, setField] = useState(condition?.field?.startsWith('data') ? 'data' : 'text')
  const [path, setPath] = useState(condition?.field?.slice(5) ?? '')
  const [kind, setKind] = useState<ValueKind>(
    condition?.operator === 'exists' || condition?.operator === 'missing'
      ? 'presence'
      : typeof condition?.value === 'number'
        ? 'number'
        : typeof condition?.value === 'boolean'
          ? 'boolean'
          : 'text',
  )
  const [operator, setOperator] = useState<Operator>(
    condition && condition.operator !== 'otherwise' ? condition.operator : 'equals',
  )
  const [value, setValue] = useState(String(condition?.value ?? ''))
  const changeKind = (next: ValueKind) => {
    setKind(next)
    setOperator(operators[next][0])
    setValue(next === 'boolean' ? 'true' : '')
  }
  const save = () => {
    if (mode === 'always') {
      return apply()
    }
    if (mode === 'otherwise') {
      return apply({ operator: 'otherwise' })
    }
    apply({
      field: field === 'data' && path ? 'data.' + path : field,
      operator,
      value:
        kind === 'presence'
          ? null
          : kind === 'number'
            ? Number(value)
            : kind === 'boolean'
              ? value === 'true'
              : value,
    })
  }
  return (
    <form
      className="grid min-w-0 gap-4"
      onSubmit={(event) => {
        event.preventDefault()
        save()
      }}
    >
      {fixed ? (
        <p className="text-sm text-muted-foreground">{fixed}</p>
      ) : (
        <>
          <Tabs value={mode} onValueChange={setMode}>
            <TabsList className="w-full" aria-label="Pass result">
              <TabsTrigger value="always">Always</TabsTrigger>
              <TabsTrigger value="when">When</TabsTrigger>
              <TabsTrigger value="otherwise" disabled={!!fallback}>
                Otherwise
              </TabsTrigger>
            </TabsList>
          </Tabs>
          {mode === 'when' && (
            <>
              {!textOnly && (
                <Label>
                  Check
                  <SelectField
                    aria-label="Check"
                    value={field}
                    onValueChange={(next) => {
                      setField(next)
                      changeKind('text')
                    }}
                  >
                    <SelectItem value="text">Result text</SelectItem>
                    <SelectItem value="data">Structured data</SelectItem>
                  </SelectField>
                </Label>
              )}
              {field === 'data' && (
                <>
                  <Label>
                    Data field
                    <Input
                      placeholder="e.g. ci.status"
                      value={path}
                      onChange={(event) => setPath(event.target.value)}
                      maxLength={195}
                      pattern={String.raw`[a-zA-Z0-9_\-]+(\.[a-zA-Z0-9_\-]+)*`}
                      title="Use dots between field names, like ci.status"
                    />
                    <span className="text-xs font-normal text-muted-foreground">
                      Use dots for nested fields. Leave blank to check the whole data value.
                    </span>
                  </Label>
                  <Label>
                    Value type
                    <SelectField
                      aria-label="Value type"
                      value={kind}
                      onValueChange={(next) => changeKind(next as ValueKind)}
                    >
                      <SelectItem value="text">Text</SelectItem>
                      <SelectItem value="number">Number</SelectItem>
                      <SelectItem value="boolean">True or false</SelectItem>
                      <SelectItem value="presence">Presence</SelectItem>
                    </SelectField>
                  </Label>
                </>
              )}
              <Label>
                {field === 'text' ? 'Result text' : 'Comparison'}
                <SelectField
                  aria-label="Comparison"
                  value={operator}
                  onValueChange={(next) => setOperator(next as Operator)}
                >
                  {operators[kind].map((key) => (
                    <SelectItem key={key} value={key}>
                      {comparisons[key]}
                    </SelectItem>
                  ))}
                </SelectField>
              </Label>
              {kind !== 'presence' && (
                <Label>
                  Value
                  {kind === 'boolean' ? (
                    <SelectField aria-label="Value" value={value} onValueChange={setValue}>
                      <SelectItem value="true">True</SelectItem>
                      <SelectItem value="false">False</SelectItem>
                    </SelectField>
                  ) : (
                    <Input
                      type={kind}
                      step="any"
                      value={value}
                      onChange={(event) => setValue(event.target.value)}
                      maxLength={500}
                      required
                      placeholder={kind === 'number' ? 'e.g. 80' : 'e.g. passed'}
                    />
                  )}
                </Label>
              )}
            </>
          )}
          <div className="grid gap-1 text-sm text-muted-foreground">
            <p>
              {mode === 'always'
                ? 'Pass every result from this step.'
                : mode === 'otherwise'
                  ? 'Pass the result when no other condition on this step matches. Unconditional paths still run.'
                  : 'Every matching path receives the result.' +
                    (kind === 'text' ? ' Text comparisons are case-sensitive.' : '')}
            </p>
            {fallback && <p>Otherwise already goes to {fallback}.</p>}
          </div>
        </>
      )}
      <div className="flex flex-wrap items-center justify-end gap-2 border-t pt-4">
        <Button
          type="button"
          variant="ghost"
          className="mr-auto text-destructive hover:text-destructive"
          size="sm"
          onClick={remove}
        >
          <Unplug className="max-sm:hidden" />
          Disconnect
        </Button>
        <Button type="button" variant="outline" size="sm" onClick={close}>
          Cancel
        </Button>
        {!fixed && (
          <Button type="submit" size="sm">
            Apply
          </Button>
        )}
      </div>
    </form>
  )
}
