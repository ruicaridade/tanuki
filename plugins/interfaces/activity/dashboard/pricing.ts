const dollars = new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD' })
const fractional = new Intl.NumberFormat('en-US', {
  style: 'currency',
  currency: 'USD',
  maximumFractionDigits: 5,
})

export const formatCost = (value: string | number | null) => {
  if (value === null) {
    return '—'
  }
  const amount = Number(value)
  if (amount > 0 && amount < 0.00001) {
    return '<$0.00001'
  }
  return amount < 1 ? fractional.format(amount) : dollars.format(amount)
}

export const periods = [
  { value: '1', label: 'Last 24 hours' },
  { value: '7', label: 'Last 7 days' },
  { value: '30', label: 'Last 30 days' },
]

export const averageCost = (usage: { priced: number; cost_usd: string | null }) =>
  usage.priced && usage.cost_usd !== null ? formatCost(Number(usage.cost_usd) / usage.priced) : '—'
