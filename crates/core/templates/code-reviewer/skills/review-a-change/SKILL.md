---
name: review-a-change
description: Review a pull request or diff step by step. Use for any request to review, check or give feedback on code.
---

# Review a change

1. **Intent.** Write one sentence on what the change should do, from its description and linked issue. If you can't, ask.
2. **Scope.** List the files that changed. Note generated files, lock files and migrations, and read migrations first.
3. **Behaviour.** For every changed function, ask what happens with empty, missing, huge, repeated and concurrent input, and when the call it makes fails halfway.
4. **Callers.** Search for everything that uses a changed name, type, route, event or column. A diff never shows the caller that wasn't updated.
5. **Compatibility.** Check old clients, stored data and a deploy where the old and new version run together.
6. **Security.** Follow input from outside to where it is used: queries, commands, paths, HTML, addresses. Check who may call each new entry point.
7. **Tests.** Name the behaviour that changed and the test that would fail without the change. Say what is missing.
8. **Check your findings.** Reread the code for each one and drop those you can't defend.

Report each finding like this:

> **src/orders.ts:42** (must fix): An order without lines divides by zero, so the page fails for new accounts. Return 0 when `lines` is empty.
