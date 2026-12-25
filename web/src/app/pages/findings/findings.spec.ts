import { provideHttpClient } from '@angular/common/http';
import { TestBed } from '@angular/core/testing';
import { ActivatedRoute } from '@angular/router';
import { of } from 'rxjs';
import { Findings } from './findings';
import { HavenApi } from '../../api/haven-api';

const FINDING = {
  id: 1,
  exploration_id: 1,
  name: 'SQL Injection in Search',
  vuln_class: 'SQLi',
  severity: 'High',
  confidence: 'high',
  proof_basis: 'executed',
  status: 'new',
  verification_status: 'unverified',
  summary: 'ringkasan-contoh',
  poc: 'poc-contoh',
  measured_impact: 'dampak-contoh',
  remediation: 'perbaikan-contoh',
  created_at: '2026-12-25',
};

function makeApiStub(): Partial<HavenApi> {
  return {
    listFindings: () => of({ findings: [FINDING] }) as any,
    listFindingPatches: () => of({ patches: [] }) as any,
    searchTraffic: () => of({ exchanges: [] }) as any,
    listPendingApprovals: () => of({ pending: [] }) as any,
    listInterceptRules: () => of({ rules: [] }) as any,
  };
}

const routeStub = {
  snapshot: { queryParamMap: { get: (_: string) => null } },
};

async function render() {
  await TestBed.configureTestingModule({
    imports: [Findings],
    providers: [
      provideHttpClient(),
      { provide: HavenApi, useValue: makeApiStub() },
      { provide: ActivatedRoute, useValue: routeStub },
    ],
  }).compileComponents();
  const fixture = TestBed.createComponent(Findings);
  await fixture.whenStable();
  fixture.detectChanges();
  await fixture.whenStable();
  return fixture.nativeElement as HTMLElement;
}

describe('Findings card', () => {
  it('menampilkan seksi penjelasan temuan dengan label jelas', async () => {
    const el = await render();
    const text = el.textContent ?? '';
    expect(text).toContain('Dampak');
    expect(text).toContain('Perbaikan disarankan');
    expect(text).toContain('dampak-contoh');
    expect(text).toContain('perbaikan-contoh');
  });

  it('menempatkan kontrol status di area sekunder, bukan baris aksi utama', async () => {
    const el = await render();
    const statusBox = el.querySelector('.finding-status');
    const primary = el.querySelector('.finding-actions-primary');
    expect(statusBox).toBeTruthy();
    expect(statusBox!.textContent).toContain('Confirm');
    expect(primary).toBeTruthy();
    expect(primary!.textContent ?? '').not.toContain('Confirm');
  });

  it('label tombol patch bersifat netral (bukan khusus SSH)', async () => {
    const el = await render();
    const btn = el.querySelector('.finding-actions-primary button');
    expect(btn?.textContent).toContain('Buat Patch');
    expect(btn?.textContent).not.toContain('SSH');
  });
});
