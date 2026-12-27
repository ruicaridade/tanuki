const prefix = '@'

export const teamItem = (team: string) => prefix + team
export const teamOf = (item?: string) =>
  item?.startsWith(prefix) ? item.slice(prefix.length) : undefined
