// Tests for the pdd-panel mod: `claude plugin test .claude/skills/pdd-panel`.
// The hooks below stand for the engine: `process.run` answers as
// agents/tools/pdd_panel.py and pdd_approve.py would, from synthetic data.
import { expect, test } from 'claude-code/testing'
import type { On } from 'claude-code'

// The test environment has timers; the hooks module's own lib does not declare them.
declare const setTimeout: (run: () => void, ms: number) => unknown

const PANE = {
  plugin: 'pdd-panel',
  component: 'Pane',
  requestId: 'pdd-panel',
  props: {
    title: 'open-pdd',
    isFocused: true,
    bodyColumns: 80,
    placement: 'dock',
    scroll: { offset: 0, bodyRows: 40 },
    view: {},
  },
} as const

const CRATE = {
  path: 'examples/demo',
  name: 'Demo crate',
  profile: 'generic',
  signed_approvals_required: null,
  stage: { id: 'R1', label: 'Waiting on review R1 (requirements)', next: 'a person reviews and approves R1', who: 'person', blocked: false },
  reviews: [
    { review: 'R1', state: 'pending', files: [{ file: 'intent.md', state: 'not approved', exists: true, signed: false }] },
    { review: 'R2', state: 'not started', files: [{ file: 'src/spec.rs', state: 'missing', exists: false, signed: false }] },
    { review: 'R3', state: 'not started', files: [{ file: 'trusted.md', state: 'missing', exists: false, signed: false }] },
  ],
  lock: { present: false, files: [] },
  requirements: [{ id: 'DEM-01', title: 'Synthetic requirement', evidence: 'proved' }],
  register: [],
  change_requests: [
    { id: 'CR-001', title: 'Synthetic change', status: 'open', open: true, proposal: true, files: ['intent.md'], stale: [] },
  ],
  receipt: { present: false, state: 'missing' },
  gates: { ran_at: '2026-12-12T09:00:00+13:00', status: 'fail', gates: [{ gate: 'trace', status: 'FAILED', why: 'exit 1', summary: '1 requirement without evidence' }] },
  problems: [],
  actions: [
    { id: 'run:fast', kind: 'run', label: 'Run gates', args: ['run', 'examples/demo', 'fast'] },
    { id: 'approve:R1', kind: 'approve', human_only: true, label: 'Approve R1', tui: ['examples/demo', 'R1'] },
    { id: 'accept:CR-001', kind: 'decide', human_only: true, label: 'Accept CR-001', tui: ['examples/demo', 'CR-001', 'accept'] },
    { id: 'reject:CR-001', kind: 'decide', human_only: true, label: 'Reject CR-001', tui: ['examples/demo', 'CR-001', 'reject'] },
  ],
}
const STATUS = { root: '/work', approve_command: ['python3', 'agents/tools/pdd_approve.py', 'tui'], crates: [CRATE] }

const PREVIEW = 'Review R1 of examples/demo: approve these files as they are now.\n\n  intent.md  sha256 00ff\n\n' +
  'Nothing is recorded yet. To record it, run the same command again with code=abc1234567\n\nRESULT: NOTHING RECORDED (preview)\n'
const RECORDED = 'Recorded R1 approval by Reviewer; locked: intent.md\n\nRESULT: RECORDED\n'

type Call = { argv: readonly string[]; env?: Record<string, string> }

function engine(on: On, calls: Call[], approveOut?: string) {
  on('session.cwd', () => ({ value: '/work' }))
  on('ui.status', () => ({ value: undefined }))
  on('fs.exists', () => ({ value: true }))
  on('ui.toast', () => ({ value: undefined }))
  on('command.register', () => ({ value: { command: 'pdd-panel' } }))
  on('ui.open', () => ({ value: { isPlaced: true } }))
  on('session.start', (_, e) => ({ cwd: e.cwd }))
  on('process.run', (_, e) => {
    calls.push({ argv: e.argv, env: e.init?.env })
    const script = String(e.argv[1] ?? '')
    if (script.endsWith('pdd_panel.py')) {
      return { value: { exitCode: 0, stdout: JSON.stringify(STATUS), stderr: '', isStdoutTruncated: false, isStderrTruncated: false } }
    }
    const recording = e.argv.some(a => String(a).startsWith('code='))
    return { value: { exitCode: 0, stdout: approveOut ?? (recording ? RECORDED : PREVIEW), stderr: '', isStdoutTruncated: false, isStderrTruncated: false } }
  })
}

/** Presses start work in the background; wait until it has run and redrawn. */
async function settle() {
  for (let i = 0; i < 20; i++) await new Promise<void>(r => setTimeout(() => r(), 5))
}

test('the pane shows the crate, its stage and what waits on a person, on every surface', async ($, on) => {
  const calls: Call[] = []
  engine(on, calls)
  await $.session.start({ cwd: '/work', surface: 'terminal', isInteractive: true })
  await settle()

  for (const surface of ['terminal', 'desktop', 'vscode', 'mobile'] as const) {
    const ui = await $.ui.mount({ ...PANE, surface })
    expect((await ui.find({ type: 'Text', text: /Stage: Waiting on review R1/ }))?.text).toBeDefined()
    expect(await ui.find({ key: 'approve:R1' })).toBeDefined()
    expect(await ui.find({ key: 'accept:CR-001' })).toBeDefined()
    await ui.unmount()
  }
  // Status comes from the agent-neutral core, with the session's directory.
  expect(calls.some(c => c.argv.join(' ').includes('pdd_panel.py status --json'))).toBe(true)
})

test('an approval records only after a preview, with the preview code, from presses', async ($, on) => {
  const calls: Call[] = []
  engine(on, calls)
  await $.session.start({ cwd: '/work', surface: 'terminal', isInteractive: true })
  await settle()

  const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
  await ui.press({ key: 'approve:R1' })
  // Details first: nothing has run pdd_approve.py yet, and there is no Record button.
  expect(calls.filter(c => String(c.argv[1]).endsWith('pdd_approve.py'))).toHaveLength(0)
  expect(await ui.find({ key: 'record' })).toBeUndefined()

  await ui.input({ key: 'author', text: 'Agent Director <director@example.com>' })
  await ui.press({ key: 'preview' })
  await settle()
  const approveCalls = () => calls.filter(c => String(c.argv[1]).endsWith('pdd_approve.py'))
  expect(approveCalls()).toHaveLength(1)
  const first = approveCalls()[0]!
  expect(first.argv.slice(2)).toEqual(['tui', 'examples/demo', 'R1', 'author=Agent Director <director@example.com>'])
  expect(first.env?.PDD_APPROVE_VIA).toBe('panel:claude-code')

  const record = await ui.find({ key: 'record' })
  expect(record?.text).toContain('abc1234567')
  await ui.press({ key: 'record' })
  await settle()
  expect(approveCalls()).toHaveLength(2)
  expect(approveCalls()[1]!.argv.slice(2)).toEqual(
    ['tui', 'examples/demo', 'R1', 'author=Agent Director <director@example.com>', 'code=abc1234567'])
  expect((await ui.find({ type: 'Text', text: /RECORDED/ }))?.text).toBeDefined()
  await ui.unmount()
})

test('a refused preview offers no Record button', async ($, on) => {
  const calls: Call[] = []
  engine(on, calls, 'Refused: the approver and the author look like the same person.\n\nRESULT: NOTHING RECORDED\n')
  await $.session.start({ cwd: '/work', surface: 'terminal', isInteractive: true })
  await settle()
  const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
  await ui.press({ key: 'approve:R1' })
  await ui.press({ key: 'preview' })
  await settle()
  expect(await ui.find({ key: 'record' })).toBeUndefined()
  expect((await ui.find({ type: 'Text', text: /NOTHING RECORDED/ }))?.text).toBeDefined()
  await ui.unmount()
})

test('the band shows only while something needs a person or a gate fails', async ($, on) => {
  const calls: Call[] = []
  engine(on, calls)
  await $.session.start({ cwd: '/work', surface: 'terminal', isInteractive: true })
  await settle()
  const ui = await $.ui.mount({
    plugin: 'pdd-panel', component: 'AbovePrompt', surface: 'terminal',
    props: { hasSurvey: false, bodyColumns: 100 },
  } as never)
  expect((await ui.find({ type: 'Text', text: /failing: trace/ }))?.text).toBeDefined()
  expect(await ui.find({ key: 'open' })).toBeDefined()
  await ui.unmount()
})
