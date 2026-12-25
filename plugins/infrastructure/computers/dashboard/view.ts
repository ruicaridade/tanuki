import { botPath, request, type Bot } from '@/api'
import { root, type ComputerState } from './api'

type Tab = { id: number; title: string; address: string; active: boolean }
export type Screen = {
  tabs: Tab[]
  dialog: string | null
  width: number
  height: number
  loading: boolean
}
export type Holder = 'nobody' | 'you' | 'someone_else'
export type Ending = 'closed' | 'refused' | 'unavailable' | 'time_up' | 'lost'
type Update =
  | { kind: 'waking'; state: ComputerState }
  | ({ kind: 'screen' } & Screen)
  | { kind: 'control'; holder: Holder }
  | { kind: 'ended'; reason: Ending }

export type Input =
  | { kind: 'take'; width: number; height: number }
  | { kind: 'return' }
  | {
      kind: 'pointer'
      action: 'move' | 'down' | 'up' | 'scroll'
      x: number
      y: number
      clicks?: number
      right?: boolean
      across?: number
      down?: number
    }
  | { kind: 'key'; key: string; control?: boolean; alt?: boolean; shift?: boolean }
  | { kind: 'text'; text: string }
  | { kind: 'open'; address: string }
  | { kind: 'go'; to: 'back' | 'forward' | 'reload' }
  | { kind: 'tab'; tab: number; close: boolean }

type Shown = {
  phase: 'idle' | 'connecting' | 'live' | 'ended'
  waking?: ComputerState
  screen?: Screen
  holder: Holder
  ending?: Ending
  error?: Error
}

const idle: Shown = { phase: 'idle', holder: 'nobody' }
const controlLasts = 60_000
const mostRetries = 5

export class BrowserView {
  onFrame?: (frame: Blob) => void
  private readonly listeners = new Set<() => void>()
  private readonly bot: Bot
  private shown = idle
  private socket?: WebSocket
  private attempt = 0
  private retries = 0
  private retry?: number
  private wanted?: { width: number; height: number; until: number }

  constructor(bot: Bot) {
    this.bot = bot
  }

  subscribe = (listener: () => void) => {
    this.listeners.add(listener)
    return () => this.listeners.delete(listener)
  }

  read = () => this.shown

  private show(change: Partial<Shown>) {
    this.shown = { ...this.shown, ...change }
    this.listeners.forEach((listener) => listener())
  }

  start = () => {
    this.retries = 0
    void this.connect()
  }

  stop = () => {
    if (this.shown.holder === 'you') {
      this.giveBack()
    }
    this.wanted = undefined
    this.disconnect()
    this.show({ ...idle, waking: undefined, screen: undefined, ending: undefined, error: undefined })
  }

  take = (width: number, height: number) => {
    this.wanted = { width, height, until: Infinity }
    if (this.shown.phase === 'live') {
      this.send({ kind: 'take', width, height })
    } else {
      this.start()
    }
  }

  giveBack = () => {
    this.wanted = undefined
    this.send({ kind: 'return' })
  }

  send = (input: Input) => {
    if (this.socket?.readyState === WebSocket.OPEN) {
      this.socket.send(JSON.stringify(input))
    }
  }

  private disconnect() {
    this.attempt += 1
    clearTimeout(this.retry)
    this.socket?.close()
    this.socket = undefined
  }

  private async connect() {
    this.disconnect()
    const attempt = this.attempt
    this.show({
      phase: 'connecting',
      holder: 'nobody',
      waking: undefined,
      ending: undefined,
      error: undefined,
    })

    try {
      const path = root + botPath(this.bot) + '/browser'
      const { ticket } = await request<{ ticket: string }>(path + '/tickets', 'POST')
      if (attempt !== this.attempt) {
        return
      }
      const address = new URL(path + '/view', location.href)
      address.protocol = address.protocol.replace('http', 'ws')
      address.searchParams.set('ticket', ticket)
      this.listen(new WebSocket(address), attempt)
    } catch (error) {
      if (attempt === this.attempt) {
        this.show({ phase: 'ended', error: error as Error })
      }
    }
  }

  private listen(socket: WebSocket, attempt: number) {
    let ending: Ending = 'lost'
    this.socket = socket
    socket.binaryType = 'blob'
    socket.onmessage = ({ data }: MessageEvent<Blob | string>) => {
      if (attempt !== this.attempt) {
        return
      }
      if (typeof data !== 'string') {
        this.onFrame?.(data)
        return
      }
      const update = JSON.parse(data) as Update
      if (update.kind === 'ended') {
        ending = update.reason
      } else {
        this.follow(update)
      }
    }
    socket.onclose = () => {
      if (attempt === this.attempt) {
        this.end(ending)
      }
    }
  }

  private follow(update: Exclude<Update, { kind: 'ended' }>) {
    if (update.kind === 'waking') {
      this.show({ waking: update.state })
    } else if (update.kind === 'control') {
      if (this.shown.holder === 'you' && update.holder !== 'you') {
        this.wanted = undefined
      }
      this.show({ holder: update.holder })
    } else {
      const first = this.shown.phase !== 'live'
      this.show({ phase: 'live', waking: undefined, screen: update })
      this.retries = 0
      if (first && this.wanted && Date.now() < this.wanted.until) {
        this.send({ kind: 'take', width: this.wanted.width, height: this.wanted.height })
      }
    }
  }

  private end(ending: Ending) {
    if (this.wanted && this.shown.holder === 'you') {
      this.wanted.until = Date.now() + controlLasts
    }
    if (ending === 'lost' && this.retries < mostRetries) {
      this.show({ phase: 'connecting', holder: 'nobody' })
      this.retry = window.setTimeout(() => void this.connect(), 1000 * 2 ** this.retries)
      this.retries += 1
      return
    }
    this.wanted = undefined
    this.show({ phase: 'ended', holder: 'nobody', ending })
  }
}
