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
  finding_type: 'keamanan',
  created_at: '2026-12-25',
};

const BUG = {
  ...FINDING,
  id: 2,
  name: 'Tombol approve gagal menyimpan',
  vuln_class: '',
  finding_type: 'fungsional',
};

function makeApiStub(): Partial<HavenApi> {
  return {
    listFindings: () => of({ findings: [FINDING] }) as any,
    listFindingPatches: () => of({ patches: [] }) as any,
    searchTraffic: () => of({ exchanges: [] }) as any,
    listPendingApprovals: () => of({ pending: [] }) as any,
    listInterceptRules: () => of({ rules: [] }) as any,
    getCodeSource: () =>
      of({ configured: true, kind: 'local', root: 'D:/PROJECT/aptiscan/sample' }) as any,
  };
}

const routeStub = {
  snapshot: { queryParamMap: { get: (_: string) => null } },
};

async function renderWith(findings: unknown[], overrides: Partial<HavenApi> = {}) {
  await TestBed.configureTestingModule({
    imports: [Findings],
    providers: [
      provideHttpClient(),
      {
        provide: HavenApi,
        useValue: { ...makeApiStub(), listFindings: () => of({ findings }) as any, ...overrides },
      },
      { provide: ActivatedRoute, useValue: routeStub },
    ],
  }).compileComponents();
  const fixture = TestBed.createComponent(Findings);
  await fixture.whenStable();
  fixture.detectChanges();
  await fixture.whenStable();
  return fixture.nativeElement as HTMLElement;
}

async function render() {
  return renderWith([FINDING]);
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

  it('menampilkan badge sumber kode pada kartu temuan', async () => {
    const el = await render();
    expect(el.textContent).toContain('📁 Lokal');
    expect(el.textContent).toContain('sample');
  });

  it('tombol Tolak menolak patch usulan lewat API', async () => {
    const calls: number[] = [];
    const patch = { id: 7, finding_id: 1, file_path: 'server.js', status: 'proposed', diff_lines: [], root_cause: '', retest_result: '', backup_path: '' };
    const el = await renderWith([FINDING], {
      listFindingPatches: () => of({ patches: [patch] }) as any,
      rejectPatch: (id: number) => {
        calls.push(id);
        return of({ ok: true, status: 'rejected' }) as any;
      },
    });
    const reject = [...el.querySelectorAll('button')].find((b) => b.textContent?.includes('Tolak'));
    expect(reject).toBeTruthy();
    reject!.click();
    expect(calls).toEqual([7]);
  });

  it('memisahkan temuan berdasarkan tipe (Kerentanan vs Bug Fungsional)', async () => {
    const el = await renderWith([FINDING, BUG]);
    const text = el.textContent ?? '';
    expect(text).toContain('Bug Fungsional');
    const filterBtn = Array.from(el.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('Bug Fungsional'),
    );
    expect(filterBtn).toBeTruthy();
  });
});
