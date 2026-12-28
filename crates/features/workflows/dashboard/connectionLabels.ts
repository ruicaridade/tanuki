import type { ConnectionCondition } from './api'

export const comparisons = {
  equals: 'is',
  not_equals: 'is not',
  contains: 'contains',
  starts_with: 'starts with',
  greater_than: 'is greater than',
  less_than: 'is less than',
  at_least: 'is at least',
  at_most: 'is at most',
  exists: 'is present',
  missing: 'is missing',
  otherwise: 'Otherwise',
}

export const describeCondition = ({ field, operator, value }: ConnectionCondition) => {
  if (operator === 'otherwise') {
    return 'Otherwise'
  }
  const name = field === 'text' ? 'Text' : field?.replace(/^data\./, '') || 'Data'
  return [name, comparisons[operator], value].join(' ').trim()
}

export const shortCondition = (condition: ConnectionCondition) => {
  const { operator, value } = condition
  const symbol = {
    equals: '=',
    not_equals: '≠',
    greater_than: '>',
    less_than: '<',
    at_least: '≥',
    at_most: '≤',
    contains: 'Has',
    starts_with: 'Starts',
    exists: 'Present',
    missing: 'Missing',
    otherwise: 'Otherwise',
  }[operator]
  const text = [symbol, value].join(' ').trim()
  return text.length > 9 ? text.slice(0, 8) + '…' : text
}
