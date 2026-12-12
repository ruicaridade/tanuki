import { useEffect, useRef, useState } from 'react'
import { useMutation, useQuery } from '@tanstack/react-query'
import { Send } from 'lucide-react'
import { botPath, request, client, keys, type Bot } from '../api'
import { Button } from '../ui/Button'
import { Notice } from '../ui/Notice'
type Message = {
  message_id: string
  session_id: string
  status: string
  text: string | null
  reason: string | null
}
type Exchange = { question: string; reply: Message }
export const Chat = ({ bot }: { bot: Bot }) => {
  const [history, setHistory] = useState<Exchange[]>([])
  const [text, setText] = useState('')
  const bottom = useRef<HTMLDivElement>(null)
  const url = botPath(bot) + '/messages'
  const last = history.at(-1)?.reply
  const send = useMutation({
    mutationFn: (question: string) =>
      request<Message>(url, 'POST', { text: question, session_id: last?.session_id }),
    onSuccess: (reply, question) => {
      setHistory((h) => [...h, { question, reply }])
      setText('')
    },
  })
  const result = useQuery({
    queryKey: ['answer', last?.message_id],
    queryFn: () => request<Message>(url + '/' + last?.message_id),
    enabled: last?.status === 'pending',
    refetchInterval: (query) => (query.state.data?.status === 'pending' ? 1200 : false),
  })
  const answer = result.data
  useEffect(() => {
    if (answer && answer.status !== 'pending') {
      setHistory((h) =>
        h.map((item) =>
          item.reply.message_id === answer.message_id ? { ...item, reply: answer } : item,
        ),
      )
      void client.invalidateQueries({ queryKey: keys.turns })
      void client.invalidateQueries({ queryKey: ['memory'] })
    }
  }, [answer])
  useEffect(() => {
    bottom.current?.scrollIntoView({ block: 'nearest' })
  }, [history])
  return (
    <div className="grid gap-3">
      <div className="overflow-auto max-h-[48dvh] min-h-40" aria-live="polite">
        {!history.length && (
          <Notice>
            Start a new conversation with {bot.display_name}. You can find it later in Activity.
          </Notice>
        )}
        {history.map(({ question, reply }) => (
          <div className="grid gap-3 mb-4" key={reply.message_id}>
            <p className="bubble mine">{question}</p>
            <p className="bubble">
              {reply.status === 'pending' ? 'Thinking…' : (reply.text ?? reply.reason ?? 'Done')}
            </p>
          </div>
        ))}
        <div ref={bottom} />
      </div>
      {(send.error || result.error) && (
        <Notice
          error={send.error ?? result.error}
          retry={result.error ? () => void result.refetch() : undefined}
        />
      )}
      <form
        className="flex items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault()
          if (text.trim() && !send.isPending && last?.status !== 'pending') {
            send.mutate(text.trim())
          }
        }}
      >
        <textarea
          aria-label="Message"
          placeholder={'Message ' + bot.display_name + '…'}
          rows={2}
          value={text}
          maxLength={50000}
          disabled={send.isPending}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) {
              e.preventDefault()
              e.currentTarget.form?.requestSubmit()
            }
          }}
        />
        <Button
          size="icon"
          aria-label="Send message"
          disabled={!text.trim() || send.isPending || last?.status === 'pending'}
        >
          <Send />
        </Button>
      </form>
    </div>
  )
}
