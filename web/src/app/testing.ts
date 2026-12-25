/** Data and helpers shared by the tests. */
import { ComponentFixture } from '@angular/core/testing';
import { ActiveScan, DiffLine, FindingPatchRecord, FindingRecord, FixJob, TaskRecord, WebsiteSummary } from './api/haven-api';

export const NO_FINDINGS = { Critical: 0, High: 0, Medium: 0, Low: 0, Info: 0 };

export function site(over: Partial<WebsiteSummary> = {}): WebsiteSummary {
  return {
    id: 1,
    name: 'SP-Lapor',
    url: 'http://127.0.0.1:3000/',
    extra_scope: [],
    has_screenshot: false,
    screenshot_at: null,
    screenshot_pending: false,
    screenshot_error: '',
    created_at: '2026-12-25T00:00:00Z',
    updated_at: '2026-12-25T00:00:00Z',
    scan_count: 0,
    last_scan: null,
    open_findings: NO_FINDINGS,
    code_source: { configured: false, kind: 'none', root: '' },
    ...over,
  };
}

export function scan(over: object = {}): TaskRecord {
  return {
    id: 3,
    website_id: 1,
    scan_type: 'web-owasp',
    title: 'Audit',
    description: '',
    goal: 'Cari celah',
    status: 'achieved',
    verification_status: 'done',
    target_gate: true,
    turbo_mode: false,
    llm_rotate: false,
    round_no: 1,
    created_at: '2026-12-25T00:00:00Z',
    updated_at: '2026-12-25T00:00:00Z',
    end_reason: '',
    fixes_paused: false,
    fixes: { total: 0, ready: 0, failed: 0, pending: 0, retesting: 0 },
    applied_patches: 0,
    pending_approvals: 0,
    ...over,
  };
}

export function activeScan(over: object = {}): ActiveScan {
  return { ...scan({ status: 'running', verification_status: 'pending' }), website_name: 'SP-Lapor', active: true, ...over };
}

export const textOf = (el: Element) => (el.textContent ?? '').replace(/\s+/g, ' ').trim();

/** Presses the button or link with this text or label. */
export function press(fixture: ComponentFixture<unknown>, text: string, root?: Element | null): void {
  const all = [...(root ?? (fixture.nativeElement as HTMLElement)).querySelectorAll<HTMLElement>('button, a')];
  const found = all.find((b) => textOf(b) === text) ?? all.find((b) => textOf(b).startsWith(text)) ?? all.find((b) => b.ariaLabel === text);
  if (!found) throw new Error(`no button "${text}" in: ${all.map((b) => textOf(b) || b.ariaLabel).join(' | ')}`);
  found.click();
  fixture.detectChanges();
}

export function type(fixture: ComponentFixture<unknown>, name: string, value: string): void {
  const field = (fixture.nativeElement as HTMLElement).querySelector<HTMLInputElement>(`[name="${name}"]`)!;
  field.value = value;
  field.dispatchEvent(new Event('input'));
  fixture.detectChanges();
}

export function finding(over: Partial<FindingRecord> = {}): FindingRecord {
  return {
    id: 5,
    exploration_id: 3,
    name: 'SQL Injection di pencarian',
    vuln_class: 'SQLi',
    severity: 'High',
    confidence: 'high',
    proof_basis: 'executed-live',
    status: 'confirmed',
    verification_status: 'verified',
    summary: 'Parameter q masuk ke SQL apa adanya.',
    poc: "GET /search?q=' OR 1=1--",
    measured_impact: 'Semua pengaduan terbaca.',
    remediation: 'Pakai parameter terikat.',
    finding_type: 'keamanan',
    created_at: '2026-12-25T00:00:00Z',
    ...over,
  };
}

export const DIFF: DiffLine[] = [
  { kind: 'context', old_line: 10, new_line: 10, text: 'app.get("/search", (req, res) => {' },
  { kind: 'delete', old_line: 11, text: '  const sql = "… LIKE \'%" + q + "%\'";' },
  { kind: 'delete', old_line: 12, text: '  db.all(sql, done);' },
  { kind: 'insert', new_line: 11, text: '  db.all("… LIKE ?", [`%${q}%`], done);' },
  { kind: 'context', old_line: 13, new_line: 12, text: '});' },
];

export function fixJob(over: Partial<FixJob> = {}): FixJob {
  return { finding_id: 5, state: 'ready', error: '', note: '', updated_at: '2026-12-25T00:00:00Z', ...over };
}

export function patch(over: Partial<FindingPatchRecord> = {}): FindingPatchRecord {
  return {
    id: 7,
    finding_id: 5,
    exploration_id: 3,
    file_path: 'server.js',
    root_cause: 'Masukan digabung ke SQL.',
    original_code: '',
    patched_code: '',
    unified_diff: '--- a/server.js',
    search_block: '',
    replace_block: '',
    diff_lines: DIFF,
    status: 'proposed',
    backup_path: '',
    retest_state: '',
    retest_result: '',
    shared_with: [],
    stale: false,
    created_at: '2026-12-25T00:00:00Z',
    ...over,
  };
}
