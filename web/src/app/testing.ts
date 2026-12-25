/** Data and helpers shared by the tests. */
import { ComponentFixture } from '@angular/core/testing';
import { TaskRecord, WebsiteSummary } from './api/haven-api';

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
    applied_patches: 0,
    pending_approvals: 0,
    ...over,
  };
}

export const textOf = (el: Element) => (el.textContent ?? '').replace(/\s+/g, ' ').trim();

/** Presses the button or link with this text or label. */
export function press(fixture: ComponentFixture<unknown>, text: string, root?: Element | null): void {
  const all = [...(root ?? (fixture.nativeElement as HTMLElement)).querySelectorAll<HTMLElement>('button, a')];
  const found = all.find((b) => textOf(b).startsWith(text)) ?? all.find((b) => b.ariaLabel === text);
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
