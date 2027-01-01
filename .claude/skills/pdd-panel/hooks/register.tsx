// open-pdd control panel for Claude Code: a pane beside the chat, a band
// above the prompt and a status line entry, drawn from
// agents/tools/pdd_panel.py (the agent-neutral core) and acting through it.
//
// Approval, sign-off and change-request decisions run only from a person's
// press on this pane's Buttons, through `pdd_approve.py tui` in two steps
// (preview, then record with the preview's code), as /pdd-approve does.
// This mod registers no tool and no skill, so the model has no way to reach
// those Buttons. docs/agents.md section 3.4.
//
// Generated into .claude/skills/pdd-panel/ by scripts/pdd_agents.py from
// agents/adapters/claude-code/pdd-panel/. Edit the source, then re-run install.
import { atom, read, update } from 'claude-code'
import type { EngineInterface, Register } from 'claude-code'

import type { PddCrate, PddFlow, PddStatus, PddView } from '../types'
import { approveArgs, decisionsWaiting, fenced, mark, previewCode, resultOf, summary } from './logic'

const TOOLS = 'agents/tools'
const PANE = 'pdd-panel'
const VIA = 'panel:claude-code'
const TABS = ['overview', 'gates', 'reviews', 'register', 'changes', 'receipt'] as const

const statusAtom = atom({ plugin: 'pdd-panel', key: 'status' } as const, null, { shape: 'status-1' })
const crateAtom = atom({ plugin: 'pdd-panel', key: 'crate' } as const, '')
const tabAtom = atom({ plugin: 'pdd-panel', key: 'tab' } as const, 'overview')
const busyAtom = atom({ plugin: 'pdd-panel', key: 'busy' } as const, '')
const viewAtom = atom({ plugin: 'pdd-panel', key: 'view' } as const, null, { shape: 'view-1' })
const flowAtom = atom({ plugin: 'pdd-panel', key: 'flow' } as const, null, { shape: 'flow-2' })

type Dollar = EngineInterface

const TOOL_DIRS = [TOOLS, 'pdd/agent/tools', 'agents/tools'].filter((d) => !d.includes('{{'))

/**
 * Where the project root and the open-pdd tools are: the tools as installed (pdd/agent/tools)
 * or in the open-pdd repository (agents/tools), looked for from the session's folder upwards,
 * so a session started in a subfolder still runs every tool from the project root.
 */
async function locate($: Dollar, cwd: string): Promise<{ root: string; dir: string }> {
  let here = cwd
  for (let i = 0; i < 64; i++) {
    for (const dir of TOOL_DIRS) {
      if (await $.fs.exists(`${here}/${dir}/pdd_panel.py`).catch(() => false)) return { root: here, dir }
    }
    const up = here.replace(/[\\/][^\\/]*$/, '')
    if (!up || up === here) break
    here = up
  }
  return { root: cwd, dir: TOOL_DIRS[0] ?? 'pdd/agent/tools' }
}

async function tool($: Dollar, script: string, args: string[], timeoutMs = 120000, env?: Record<string, string>) {
  try {
    const { root, dir } = await locate($, await $.session.cwd())
    const r = await $.process.run(['python3', `${dir}/${script}`, ...args], { cwd: root, timeoutMs, env })
    return { ok: r.exitCode === 0, out: r.stdout + (r.stderr ? `\n${r.stderr}` : '') }
  } catch (err) {
    return { ok: false, out: `Could not run ${script}: ${String(err)}` }
  }
}

async function refresh($: Dollar): Promise<PddStatus | null> {
  const r = await tool($, 'pdd_panel.py', ['status', '--json'])
  let st: PddStatus | null = null
  try {
    st = JSON.parse(r.out) as PddStatus
  } catch {
    st = r.out.trim() ? { root: '', approve_command: [], crates: [], error: r.out.slice(-2000) } : null
  }
  await update($, statusAtom, () => st)
  const chosen = await read($, crateAtom)
  const crates = st?.crates ?? []
  if (crates.length && !crates.some(c => c.path === chosen)) {
    const first = crates.find(c => c.stage.blocked || decisionsWaiting(c) > 0) ?? crates[0]
    if (first) await update($, crateAtom, () => first.path)
  }
  await showStatus($)
  return st
}

/** The status line entry follows the crate chosen in the pane. */
async function showStatus($: Dollar): Promise<void> {
  const now = await read($, crateAtom)
  const cur = ((await read($, statusAtom))?.crates ?? []).find(c => c.path === now)
  $.ui.status(cur ? `open-pdd ${summary(cur)}` : undefined)
}

/** Work that may outlast a press's budget: runs detached, marks the pane busy meanwhile. */
function background($: Dollar, label: string, work: () => Promise<void>): void {
  void (async () => {
    if (await read($, busyAtom)) {
      $.ui.toast(`open-pdd is still busy: ${await read($, busyAtom)}`)
      return
    }
    await update($, busyAtom, () => label)
    try {
      await work()
    } finally {
      await update($, busyAtom, () => '')
      await refresh($)
    }
  })()
}

function runGates($: Dollar, crate: PddCrate, which: string) {
  background($, `running ${which} gates on ${crate.path}`, async () => {
    // The core stops the run (and everything it started) just before this call's own limit.
    const r = await tool($, 'pdd_panel.py', ['run', crate.path, which], 600000, { PDD_PANEL_TIMEOUT: '580' })
    let text = r.out
    try {
      const res = JSON.parse(r.out) as { status?: string; error?: string }
      text = res.error ? `Error: ${res.error}` : `Gates ${res.status === 'pass' ? 'passed' : res.status === 'incomplete' ? 'incomplete: some did not run' : 'FAILED'}`
    } catch {
      /* keep the raw output */
    }
    $.ui.toast(`open-pdd ${crate.path}: ${text.split('\n')[0]}`)
    await update($, tabAtom, () => 'gates')
  })
}

function showItem($: Dollar, crate: PddCrate, item: string, title: string) {
  background($, `reading ${item}`, async () => {
    const r = await tool($, 'pdd_panel.py', ['show', crate.path, item])
    await update($, viewAtom, () => ({ title, text: r.out }) as PddView)
  })
}

function startFlow($: Dollar, action: { id: string; label: string; tui?: string[] }) {
  if (!action.tui) return
  const flow: PddFlow = {
    actionId: action.id, label: action.label, tui: action.tui, step: 'details', token: Math.random().toString(36).slice(2),
    author: '', approver: '', note: '', sign: '', output: '', code: null,
  }
  return update($, flowAtom, () => flow)
}

/** A person's press: run pdd_approve.py tui without a code (preview) or with the preview's code (record). */
function approveStep($: Dollar, record: boolean) {
  background($, record ? 'recording' : 'preparing the preview', async () => {
    const flow = await read($, flowAtom)
    if (!flow) return
    if (record && !flow.code) return
    const args = approveArgs(flow, record ? flow.code ?? undefined : undefined)
    const r = await tool($, 'pdd_approve.py', ['tui', ...args], 120000, { PDD_APPROVE_VIA: VIA })
    const code = record ? null : previewCode(r.out)
    const step: PddFlow['step'] = record || !code ? 'done' : 'preview'
    // Apply the result only to the flow that asked for it, with the details it was run with:
    // a cancelled or replaced flow, or details edited meanwhile, get nothing (the code would not match).
    let stale = false
    await update($, flowAtom, f => {
      if (!f || f.token !== flow.token || approveArgs(f).join('\0') !== approveArgs(flow).join('\0')) {
        stale = true
        return f
      }
      return { ...f, output: r.out, code, step }
    })
    if (stale && !record) $.ui.toast('open-pdd: the details changed while the preview ran; press Preview again')
    if (record) $.ui.toast(`open-pdd: ${flow.label}: ${resultOf(r.out)}`)
  })
}

export const register: Register = on => {
  on('session.start', async ($, e, next) => {
    const started = await next(e)
    await $.command.register({
      name: 'pdd-panel',
      description: 'open-pdd: open the control panel (status, gates, reviews, register, change requests, receipt)',
    })
    void refresh($)
    return started
  })

  on('command.run', { command: 'pdd-panel' }, async $ => {
    void refresh($)
    const opened = await $.ui.open({ id: PANE, title: 'open-pdd' })
    return { text: opened.isPlaced ? 'open-pdd panel opened.' : 'This surface cannot show the open-pdd panel; use /pdd-status.' }
  })

  on('turn.complete', async ($, e, next) => {
    const done = await next(e)
    if (!(await read($, busyAtom))) void refresh($)
    return done
  })

  // The band above the prompt: one row, only while something needs a person or a gate fails.
  on('ui.render', { component: 'AbovePrompt' }, async ($, e, next) => {
    const st = await read($, statusAtom)
    const chosen = await read($, crateAtom)
    const c = st?.crates.find(x => x.path === chosen)
    if (e.props.hasSurvey || !c) return next(e)
    const failing = (c.gates?.gates ?? []).some(g => g.status === 'FAILED')
    if (!c.stage.blocked && !failing && decisionsWaiting(c) === 0) return next(e)
    const { Box, Button, Text } = $.ui.resolve(e)
    return (
      <Box>
        <Text dimColor>open-pdd {summary(c).slice(0, Math.max(20, e.props.bodyColumns - 12))} </Text>
        <Button key="open" label="Open" onPress={() => $.ui.open({ id: PANE, title: 'open-pdd' })} />
      </Box>
    )
  })

  on('ui.render', { component: 'Pane', requestId: PANE }, async ($, e) => {
    const { Box, Text, Button, Input, Markdown } = $.ui.resolve(e)
    const st = await read($, statusAtom)
    const busy = await read($, busyAtom)
    const view = await read($, viewAtom)
    const flow = await read($, flowAtom)
    const tab = await read($, tabAtom)
    const chosen = await read($, crateAtom)
    const width = e.props.bodyColumns

    const header = (
      <Box flexDirection="column">
        <Box flexWrap="wrap">
          <Button key="refresh" label="Refresh" hotkey="r" onPress={() => background($, 'refreshing', async () => {})} />
          {(st?.crates ?? []).map(c => (
            <Button key={`crate:${c.path}`} plain dimColor={c.path !== chosen} onPress={async () => {
              await update($, crateAtom, () => c.path)
              await showStatus($)
            }}>
              {c.path === chosen ? `[${c.name}]` : c.name}
            </Button>
          ))}
        </Box>
        {busy ? <Text dimColor>Working: {busy}...</Text> : null}
      </Box>
    )

    if (!st) return <Box flexDirection="column">{header}<Text dimColor>Loading open-pdd status...</Text></Box>
    if (st.error) return <Box flexDirection="column">{header}<Text>pdd_panel.py failed:</Text><Markdown text={fenced(st.error)} /></Box>
    const c = st.crates.find(x => x.path === chosen)
    if (!c) return <Box flexDirection="column">{header}<Text>No open-pdd crates here (no open-pdd.toml or intent.md found).</Text></Box>

    // A person's approval in progress takes the pane until it ends.
    if (flow) {
      const close = () => update($, flowAtom, () => null)
      const field = (key: 'author' | 'approver' | 'note' | 'sign', label: string, placeholder: string) => (
        <Input key={key} label={label} placeholder={placeholder} value={flow[key]}
          onInput={v => update($, flowAtom, f => (f ? { ...f, [key]: v } : f))}
          onSubmit={v => update($, flowAtom, f => (f ? { ...f, [key]: v } : f))} />
      )
      return (
        <Box flexDirection="column">
          <Text bold>{flow.label} ({c.path})</Text>
          <Text dimColor>For people only. Nothing is recorded until you press Record after reading the preview.</Text>
          {flow.step === 'details' ? (
            <Box flexDirection="column">
              {field('author', 'Author ', 'Name <email> of the person who directed the agent')}
              {field('approver', 'Approver ', 'blank: your git user.name and user.email')}
              {field('note', 'Note ', 'optional')}
              {field('sign', 'SSH key ', c.signed_approvals_required ? `required (${c.signed_approvals_required})` : 'optional, to sign the record')}
              <Box>
                <Button key="preview" variant="primary" label="Preview" onPress={() => approveStep($, false)} />
                <Button key="cancel" role="dismiss" label="Cancel" onPress={close} />
              </Box>
            </Box>
          ) : null}
          {flow.output ? (
            <Box overflowY="scroll" flexDirection="column">
              <Markdown text={fenced(flow.output)} />
            </Box>
          ) : null}
          {flow.step === 'preview' && flow.code ? (
            <Box>
              <Button key="record" variant="primary" label={`Record (code ${flow.code})`} onPress={() => approveStep($, true)} />
              <Button key="back" label="Change details" onPress={() => update($, flowAtom, (f): PddFlow | null => (f ? { ...f, step: 'details', output: '', code: null } : f))} />
              <Button key="cancel" role="dismiss" label="Cancel" onPress={close} />
            </Box>
          ) : null}
          {flow.step === 'done' ? (
            <Box>
              <Text bold>{resultOf(flow.output)} </Text>
              <Button key="close" variant="primary" label="Close" onPress={close} />
            </Box>
          ) : null}
        </Box>
      )
    }

    if (view) {
      return (
        <Box flexDirection="column">
          <Box>
            <Button key="back" label="Back" hotkey="b" onPress={() => update($, viewAtom, () => null)} />
            <Text bold> {view.title}</Text>
          </Box>
          <Box overflowY="scroll" flexDirection="column">
            <Markdown text={view.text} />
          </Box>
        </Box>
      )
    }

    const tabs = (
      <Box flexWrap="wrap">
        {TABS.map((t, i) => (
          <Button key={`tab:${t}`} plain hotkey={String(i + 1)} dimColor={t !== tab} onPress={() => update($, tabAtom, () => t)}>
            {t === tab ? t.toUpperCase() : t}
          </Button>
        ))}
      </Box>
    )
    const act = (id: string) => c.actions.find(a => a.id === id)
    const approveButton = (id: string) => {
      const a = act(id)
      return a ? <Button key={a.id} label={a.label} onPress={() => startFlow($, a)} /> : null
    }

    let body
    if (tab === 'overview') {
      const people = c.actions.filter(a => a.human_only)
      body = (
        <Box flexDirection="column">
          <Text bold>{c.name}</Text>
          <Text dimColor>{c.path}  profile {c.profile}{c.signed_approvals_required ? '  signed approvals required' : ''}</Text>
          <Text>Stage: {c.stage.label}</Text>
          <Text>Next ({c.stage.who}): {c.stage.next}</Text>
          {c.problems.map((p, i) => <Text key={`p${i}`}>XX {p}</Text>)}
          <Text dimColor>Reviews: {c.reviews.map(r => `${r.review} ${r.state}`).join(', ')}  Lock: {c.lock.present ? 'present' : 'none'}  Receipt: {c.receipt.state}</Text>
          <Box flexWrap="wrap">
            <Button key="run:fast" variant="primary" label="Run gates" hotkey="g" onPress={() => runGates($, c, 'fast')} />
            <Button key="run:mutate" label="Run mutation (slow)" onPress={() => runGates($, c, 'mutate')} />
            <Button key="receipt" label="Generate receipt" onPress={() => background($, 'generating the receipt', async () => {
              const r = await tool($, 'pdd_panel.py', ['receipt', c.path], 300000)
              $.ui.toast(`open-pdd: ${r.out.split('\n')[0]}`)
            })} />
          </Box>
          {people.length ? <Text bold>{people.every(a => a.optional) ? 'A person may also decide (optional)' : 'Waiting on a person'}</Text> : null}
          <Box flexWrap="wrap">{people.map(a => <Button key={a.id} label={a.label} onPress={() => startFlow($, a)} />)}</Box>
        </Box>
      )
    } else if (tab === 'gates') {
      const g = c.gates
      body = (
        <Box flexDirection="column">
          <Box>
            <Button key="run:fast" variant="primary" label="Run gates" onPress={() => runGates($, c, 'fast')} />
            <Button key="run:all" label="Run all, with mutation" onPress={() => runGates($, c, 'all')} />
          </Box>
          {!g ? <Text dimColor>Not run from the panel yet.</Text> : <Text dimColor>Last run {g.ran_at ?? '?'}: {g.status}</Text>}
          {(g?.gates ?? []).map(x => (
            <Button key={`gate:${x.gate}`} plain onPress={() => showItem($, c, `gate:${x.gate}`, `Gate ${x.gate}`)}>
              {mark(x.status)}{x.gate.padEnd(13)} {x.status} <Text dimColor>{(x.summary || x.why || '').slice(0, Math.max(10, width - 30))}{x.earlier ? ` (from ${x.earlier})` : ''}</Text>
            </Button>
          ))}
        </Box>
      )
    } else if (tab === 'reviews') {
      body = (
        <Box flexDirection="column">
          {c.reviews.map(r => (
            <Box key={`rev:${r.review}`} flexDirection="column">
              <Box>
                <Button key={`show:${r.review}`} plain onPress={() => showItem($, c, r.review, `Review ${r.review} files`)}>
                  {mark(r.state)}{r.review} {r.state}
                </Button>
                {approveButton(`approve:${r.review}`)}
              </Box>
              {r.files.map(f => (
                <Text key={`f:${r.review}:${f.file}`} dimColor>
                  {'    '}{f.file}: {f.state}{f.approver ? ` by ${f.approver} on ${f.date}` : ''}{f.via && f.via !== 'shell' ? ` via ${f.via}` : ''}{f.signed ? ', signed' : ''}{f.simulated ? ', SIMULATED' : ''}{f.autonomous ? ', AGENT (not a person\'s review)' : ''}
                </Text>
              ))}
            </Box>
          ))}
          <Text bold>Lock (pdd.lock): {c.lock.present ? 'present' : 'not written yet'}</Text>
          {c.lock.files.map(f => <Text key={`lock:${f.file}`} dimColor>{mark(f.state)}{f.file} {f.state}</Text>)}
        </Box>
      )
    } else if (tab === 'register') {
      body = (
        <Box flexDirection="column">
          <Button key="show:register" plain onPress={() => showItem($, c, 'register', 'Trusted register')}>Trusted register ({c.register.length} entries)</Button>
          {c.register.map(r => (
            <Box key={`tcb:${r.id}`}>
              <Button key={`show:${r.id}`} plain onPress={() => showItem($, c, r.id, r.id)}>
                {r.pending ? '.. ' : 'ok '}{r.id} <Text dimColor>{r.pending ? 'sign-off pending' : r.signoff} {r.what.slice(0, Math.max(10, width - 40))}</Text>
              </Button>
              {approveButton(`signoff:${r.id}`)}
            </Box>
          ))}
          <Text bold>Requirements</Text>
          {c.requirements.map(q => (
            <Button key={`req:${q.id}`} plain onPress={() => showItem($, c, q.id, q.id)}>
              {q.id} <Text dimColor>[{q.evidence}] {q.title.slice(0, Math.max(10, width - 30))}</Text>
            </Button>
          ))}
        </Box>
      )
    } else if (tab === 'changes') {
      body = (
        <Box flexDirection="column">
          {c.change_requests.length === 0 ? <Text dimColor>No change requests.</Text> : null}
          {c.change_requests.map(cr => (
            <Box key={`cr:${cr.id}`} flexDirection="column">
              <Button key={`show:${cr.id}`} plain onPress={() => showItem($, c, cr.id, `${cr.id}: ${cr.title}`)}>
                {cr.open ? '.. ' : 'ok '}{cr.id} ({cr.status}) <Text dimColor>{cr.title.slice(0, Math.max(10, width - 30))}</Text>
              </Button>
              {cr.proposal ? <Text dimColor>{'    '}proposal: {cr.files.join(', ')}{cr.stale.length ? `; STALE: ${cr.stale.join(', ')}` : ''}</Text> : null}
              <Box>
                {approveButton(`accept:${cr.id}`)}
                {approveButton(`reject:${cr.id}`)}
              </Box>
            </Box>
          ))}
          {c.problems.length ? <Text dimColor>Problems: see Overview.</Text> : null}
        </Box>
      )
    } else {
      body = (
        <Box flexDirection="column">
          <Text>Receipt: {c.receipt.state}</Text>
          {c.receipt.why ? <Text dimColor>{c.receipt.why}</Text> : null}
          <Box>
            <Button key="show:receipt" variant="primary" label="View receipt" onPress={() => showItem($, c, 'receipt', 'Receipt')} />
            <Button key="receipt:gen" label="Generate receipt" onPress={() => background($, 'generating the receipt', async () => {
              const r = await tool($, 'pdd_panel.py', ['receipt', c.path], 300000)
              $.ui.toast(`open-pdd: ${r.out.split('\n')[0]}`)
            })} />
          </Box>
        </Box>
      )
    }

    return (
      <Box flexDirection="column">
        {header}
        {tabs}
        <Box overflowY="scroll" flexDirection="column">{body}</Box>
      </Box>
    )
  })
}
