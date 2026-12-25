(() => {
  const roles =
    'button link checkbox radio switch tab menuitem menuitemcheckbox menuitemradio option combobox textbox searchbox slider spinbutton'
  const interactive = [
    'a[href]',
    'button',
    'input:not([type=hidden])',
    'textarea',
    'select',
    'summary',
    '[contenteditable=""]',
    '[contenteditable=true]',
    '[onclick]',
    ...roles.split(' ').map((role) => `[role=${role}]`),
  ].join(',')
  const skipped = new Set(['SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE', 'HEAD', 'SVG', 'OBJECT', 'EMBED'])
  const inline = /^(inline|contents)/
  const known = (globalThis.known ??= new Map())
  const numbers = (globalThis.numbers ??= new WeakMap())
  const tidy = (text) => (text ?? '').replace(/\s+/g, ' ').trim()
  const cut = (text, limit) => (text.length > limit ? text.slice(0, limit) + '…' : text)

  const nameOf = (element) => {
    const labelled = element
      .getAttribute('aria-labelledby')
      ?.split(/\s+/)
      .map((id) => element.getRootNode().getElementById?.(id)?.textContent)
      .join(' ')
    const candidates = [
      labelled,
      element.getAttribute('aria-label'),
      [...(element.labels ?? [])]
        .flatMap((label) => [...label.childNodes])
        .filter((part) => !part.contains(element))
        .map((part) => part.textContent)
        .join(' '),
      element.matches('input[type=submit], input[type=button], input[type=reset]') ? element.value : '',
      element.matches('select, input, textarea') ? '' : element.innerText,
      element.getAttribute('placeholder'),
      element.getAttribute('title'),
      element.querySelector?.('img[alt]')?.alt,
      element.getAttribute('name'),
    ]
    return cut(tidy(candidates.find((candidate) => tidy(candidate))), 120)
  }

  const kindOf = (element) => {
    const role = element.getAttribute('role')
    if (role) {
      return role
    }
    switch (element.tagName) {
      case 'A':
        return 'link'
      case 'SELECT':
        return 'list'
      case 'TEXTAREA':
        return 'text field'
      case 'INPUT':
        return ['button', 'submit', 'reset', 'image'].includes(element.type)
          ? 'button'
          : ['checkbox', 'radio', 'file'].includes(element.type)
            ? element.type
            : element.type + ' field'
      default:
        return element.isContentEditable ? 'text field' : 'button'
    }
  }

  const stateOf = (element) => {
    const state = []
    if (element.type === 'password') {
      state.push(element.value ? 'filled in' : 'empty')
    } else if (element.tagName === 'SELECT') {
      const options = [...element.options].map((option) => tidy(option.label))
      state.push(`chosen "${cut(tidy(element.selectedOptions[0]?.label), 80)}"`)
      state.push('options: ' + cut(options.join(' | '), 600))
    } else if (element.matches('textarea, input') && !/^(button|submit|reset|image|checkbox|radio|file)$/.test(element.type)) {
      state.push(element.value ? `contains "${cut(tidy(element.value), 200)}"` : 'empty')
    }
    if (element.checked || element.getAttribute('aria-checked') === 'true') {
      state.push('checked')
    }
    if (element.getAttribute('aria-expanded') === 'true') {
      state.push('expanded')
    }
    if (element.getAttribute('aria-selected') === 'true') {
      state.push('selected')
    }
    if (element.disabled || element.getAttribute('aria-disabled') === 'true') {
      state.push('disabled')
    }
    return state.length ? ` (${state.join(', ')})` : ''
  }

  const read = (first, from, limit) => {
    let next = first
    const lines = []
    let line = ''
    const finish = () => {
      if (tidy(line)) {
        lines.push(tidy(line))
      }
      line = ''
    }
    const number = (element) => {
      if (!numbers.has(element)) {
        numbers.set(element, next)
        known.set(next, new WeakRef(element))
        next += 1
      }
      return numbers.get(element)
    }

    const visit = (node, depth) => {
      if (node.nodeType === Node.TEXT_NODE) {
        line += node.data
        return
      }
      if (node.nodeType !== Node.ELEMENT_NODE || depth > 400 || skipped.has(node.tagName.toUpperCase())) {
        return
      }
      const style = getComputedStyle(node)
      if (style.display !== 'contents' && !node.checkVisibility({ visibilityProperty: true, opacityProperty: true })) {
        if (!node.matches('input[type=checkbox], input[type=radio], input[type=file]')) {
          return
        }
      }
      if (node.matches(interactive)) {
        finish()
        lines.push(`[${number(node)}] ${kindOf(node)} "${nameOf(node)}"${stateOf(node)}`)
        return
      }
      if (node.tagName === 'IFRAME') {
        finish()
        let inside
        try {
          inside = node.contentDocument?.body
        } catch {}
        if (inside) {
          visit(inside, depth + 1)
          finish()
        } else if (node.offsetWidth > 20 && node.offsetHeight > 20) {
          lines.push(
            `[${number(node)}] frame "${cut(tidy(node.title || node.src), 160)}" (from another site: take a picture to see it)`,
          )
        }
        return
      }
      if (node.tagName === 'IMG') {
        line += node.alt ? ` (image: ${cut(tidy(node.alt), 120)}) ` : ''
        return
      }
      if (node.tagName === 'BR') {
        finish()
        return
      }
      const block = !inline.test(style.display)
      if (block) {
        finish()
      }
      const heading = /^H([1-6])$/.exec(node.tagName)
      if (heading) {
        line = '#'.repeat(Number(heading[1])) + ' '
      }
      const children =
        node.tagName === 'SLOT' && node.assignedNodes().length
          ? node.assignedNodes({ flatten: true })
          : (node.shadowRoot ?? node).childNodes
      for (const child of children) {
        visit(child, depth + 1)
      }
      if (block) {
        finish()
      } else if (/^T[DH]$/.test(node.tagName)) {
        line += ' '
      }
    }

    if (document.body) {
      visit(document.body, 0)
    }
    finish()
    const whole = lines.join('\n')
    const text = whole.slice(from, from + limit)
    return { text, next: from + limit < whole.length ? from + limit : null, numbered: next }
  }

  const find = (number) => {
    const element = known.get(number)?.deref()
    return element?.isConnected ? element : undefined
  }

  const locate = (number) => {
    const element = find(number)
    if (!element) {
      return null
    }
    element.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' })
    const box = [...element.getClientRects()].find((part) => part.width > 0 && part.height > 0)
    if (!box) {
      return null
    }
    let x = box.x + box.width / 2
    let y = box.y + box.height / 2
    for (let frame = element.ownerDocument.defaultView.frameElement; frame; ) {
      const outer = frame.getBoundingClientRect()
      x += outer.x + frame.clientLeft
      y += outer.y + frame.clientTop
      frame = frame.ownerDocument.defaultView.frameElement
    }
    return { x, y }
  }

  const choose = (number, wanted) => {
    const element = find(number)
    if (!element) {
      return 'gone'
    }
    if (element.tagName !== 'SELECT') {
      element.focus()
      if (element.select) {
        element.select()
      } else if (element.isContentEditable) {
        element.ownerDocument.getSelection().selectAllChildren(element)
      } else {
        return 'fixed'
      }
      return 'ready'
    }
    const same = (text) => tidy(text).toLowerCase() === tidy(wanted).toLowerCase()
    const option = [...element.options].find((option) => same(option.label) || same(option.value))
    if (!option) {
      return 'missing'
    }
    element.value = option.value
    element.dispatchEvent(new Event('input', { bubbles: true }))
    element.dispatchEvent(new Event('change', { bubbles: true }))
    return 'chosen'
  }

  return { read, locate, choose }
})()
