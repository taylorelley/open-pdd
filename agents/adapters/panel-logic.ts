// Pure helpers shared by the open-pdd panels (the Claude Code mod and the
// OpenCode TUI plugin): no host API, no imports, so either host and the tests
// can load it. scripts/pdd_agents.py copies it beside each panel as logic.ts.
// Shapes follow agents/tools/pdd_panel.py `status --json`.

export type FlowInput = { tui: string[]; author: string; approver: string; note: string; sign: string }
export type CrateLike = {
  path: string
  stage: { label: string }
  gates: { gates: { gate: string; status: string }[] } | null
  actions: { human_only?: boolean; optional?: boolean; tui?: string[] }[]
}

/** Arguments for `pdd_approve.py tui`, from a flow; with `code`, the recording run. */
export function approveArgs(flow: FlowInput, code?: string): string[] {
  const args = [...flow.tui]
  if (flow.author.trim()) args.push(`author=${flow.author.trim()}`)
  if (flow.approver.trim()) args.push(`approver=${flow.approver.trim()}`)
  if (flow.note.trim()) args.push(`note=${flow.note.trim()}`)
  if (flow.sign.trim()) args.push(`sign=${flow.sign.trim()}`)
  if (code) args.push(`code=${code}`)
  return args
}

/**
 * The confirmation code a preview printed, if it was a preview. Taken from the instruction
 * that ends the preview ("... again with code=abc1234567", then the RESULT line), so a
 * `code=` inside the text being approved is never picked up.
 */
export function previewCode(output: string): string | null {
  const found = [...output.matchAll(/ again with code=([0-9a-f]{6,64})\s*\n+RESULT: NOTHING RECORDED \(preview\)/g)]
  const last = found[found.length - 1]
  return last && last[1] ? last[1] : null
}

/** The RESULT line pdd_approve.py tui ends its output with (stderr may follow it). */
export function resultOf(output: string): string {
  const found = [...output.matchAll(/^RESULT: (.*)$/gm)]
  const last = found[found.length - 1]
  return last && last[1] ? last[1].trim() : 'no RESULT line (the tool did not finish)'
}

/** How many items wait on a person (accept and reject of one CR count once). */
export function decisionsWaiting(c: CrateLike): number {
  const targets = new Set<string>()
  for (const a of c.actions) if (a.human_only && !a.optional && a.tui && a.tui[1]) targets.add(a.tui[1])
  return targets.size
}

export function failingGates(c: CrateLike): string[] {
  return (c.gates?.gates ?? []).filter(g => g.status === 'FAILED').map(g => g.gate)
}

/** One line for the band and the status line. */
export function summary(c: CrateLike): string {
  const parts = [`${c.path}: ${c.stage.label}`]
  const failing = failingGates(c)
  if (failing.length) parts.push(`failing: ${failing.join(', ')}`)
  const waiting = decisionsWaiting(c)
  if (waiting) parts.push(`${waiting} for a person`)
  return parts.join('; ')
}

/** A mark for a state word, so a list reads at a glance without colour. */
export function mark(state: string): string {
  const s = state.toLowerCase()
  if (['passed', 'approved', 'match', 'current', 'pass', 'accepted'].includes(s)) return 'ok '
  if (['failed', 'changed', 'missing', 'stale', 'fail'].includes(s)) return 'XX '
  if (['skipped', 'unknown', 'simulated', 'agent-approved'].includes(s)) return '-- '
  return '.. '
}

/** Quote text as a fenced block for Markdown, choosing a fence the text does not hold. */
export function fenced(text: string, lang = ''): string {
  let fence = '```'
  while (text.includes(fence)) fence += '`'
  return `${fence}${lang}\n${text.replace(/\s+$/, '')}\n${fence}`
}
