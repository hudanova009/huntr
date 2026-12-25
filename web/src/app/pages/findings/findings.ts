import { Component, OnInit, inject, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute } from '@angular/router';
import {
  HavenApi,
  DiffLine,
  FindingPatchRecord,
  FindingRecord,
  InterceptRule,
  PendingApproval,
  TrafficExchange,
} from '../../api/haven-api';

type ResultsTab = 'findings' | 'traffic' | 'safety';
export interface SplitDiffPair {
  left: DiffLine | null;
  right: DiffLine | null;
}

@Component({
  selector: 'app-findings',
  imports: [FormsModule],
  templateUrl: './findings.html',
})
export class Findings implements OnInit {
  private readonly api = inject(HavenApi);
  private readonly route = inject(ActivatedRoute);

  protected readonly activeTab = signal<ResultsTab>('findings');
  protected readonly findings = signal<FindingRecord[]>([]);
  protected readonly typeFilter = signal<'all' | 'keamanan' | 'fungsional'>('all');
  protected readonly codeSourceByTask = signal<
    Record<number, { configured: boolean; kind: string; root: string }>
  >({});
  protected readonly patchesByFinding = signal<Record<number, FindingPatchRecord[]>>({});
  protected readonly diffViewMode = signal<'unified' | 'split'>('unified');
  protected readonly busyFindingId = signal<number | null>(null);
  protected readonly busyPatchId = signal<number | null>(null);
  protected readonly patchMsg = signal('');

  // Traffic state
  protected readonly exchanges = signal<TrafficExchange[]>([]);
  protected readonly selectedTraffic = signal<{
    exchange: TrafficExchange;
    request_body: string;
    response_body: string;
  } | null>(null);
  protected hostFilter = '';
  protected queryFilter = '';
  protected replayMsg = signal('');

  // Safety / Approvals state
  protected readonly pending = signal<PendingApproval[]>([]);
  protected readonly rules = signal<InterceptRule[]>([]);
  protected readonly safetyMsg = signal('');
  protected ruleName = '';
  protected toolName = 'bash_exec';
  protected matchType = 'argv';
  protected pattern = '["rm"]';
  protected action = 'deny';
  protected priority = 150;

  ngOnInit(): void {
    const qTab = this.route.snapshot.queryParamMap.get('tab');
    if (qTab === 'traffic' || qTab === 'safety' || qTab === 'findings') {
      this.activeTab.set(qTab);
    }
    this.loadAll();
  }

  protected loadAll(): void {
    this.api.listFindings().subscribe({
      next: (r) => {
        this.findings.set(r.findings);
        for (const f of r.findings) {
          this.loadPatches(f.id);
        }
        for (const id of [...new Set(r.findings.map((f) => f.exploration_id))]) {
          this.api.getCodeSource(id).subscribe({
            next: (s) => this.codeSourceByTask.update((m) => ({ ...m, [id]: s })),
          });
        }
      },
    });
    this.searchTraffic();
    this.loadSafety();
  }

  protected loadPatches(findingId: number): void {
    this.api.listFindingPatches(findingId).subscribe({
      next: (r) => {
        this.patchesByFinding.update((prev) => ({ ...prev, [findingId]: r.patches }));
      },
    });
  }

  protected patchesFor(findingId: number): FindingPatchRecord[] {
    return this.patchesByFinding()[findingId] ?? [];
  }

  /** Tipe efektif sebuah temuan; temuan lama tanpa kolom dianggap 'keamanan'. */
  protected typeOf(f: FindingRecord): string {
    return f.finding_type === 'fungsional' ? 'fungsional' : 'keamanan';
  }

  protected countByType(t: 'keamanan' | 'fungsional'): number {
    return this.findings().filter((f) => this.typeOf(f) === t).length;
  }

  /** Badge showing where a patch for this finding would be written, or '' if unset. */
  protected sourceBadge(f: FindingRecord): string {
    const s = this.codeSourceByTask()[f.exploration_id];
    if (!s || !s.configured) return '';
    const icon = s.kind === 'local' ? '📁 Lokal' : '🔌 SSH';
    return `${icon}: ${s.root}`;
  }

  protected filteredFindings(): FindingRecord[] {
    const t = this.typeFilter();
    if (t === 'all') return this.findings();
    return this.findings().filter((f) => this.typeOf(f) === t);
  }

  protected splitDiffRows(lines: DiffLine[] | undefined): SplitDiffPair[] {
    if (!lines || lines.length === 0) return [];
    const pairs: SplitDiffPair[] = [];
    let i = 0;
    while (i < lines.length) {
      const cur = lines[i];
      if (cur.kind === 'context') {
        pairs.push({ left: cur, right: cur });
        i++;
      } else {
        const dels: DiffLine[] = [];
        const adds: DiffLine[] = [];
        while (i < lines.length && lines[i].kind !== 'context') {
          if (lines[i].kind === 'delete') dels.push(lines[i]);
          else adds.push(lines[i]);
          i++;
        }
        const count = Math.max(dels.length, adds.length);
        for (let k = 0; k < count; k++) {
          pairs.push({ left: dels[k] ?? null, right: adds[k] ?? null });
        }
      }
    }
    return pairs;
  }

  protected generatePatch(f: FindingRecord): void {
    this.busyFindingId.set(f.id);
    this.patchMsg.set(`🔍 AI sedang menganalisis kode untuk temuan #${f.id}…`);
    this.api.generateFindingPatch(f.id).subscribe({
      next: (r) => {
        this.busyFindingId.set(null);
        this.patchMsg.set(`✓ Patch kode untuk ${r.patch.file_path} berhasil dibuat! Silakan review diff merah/hijau di bawah.`);
        this.loadPatches(f.id);
      },
      error: (e) => {
        this.busyFindingId.set(null);
        this.patchMsg.set(`✕ Gagal membuat patch: ${e?.error?.error ?? e.message}`);
      },
    });
  }

  protected applyPatch(p: FindingPatchRecord): void {
    if (!confirm(`Terapkan patch ke '${p.file_path}'? (Salinan .haven.bak dibuat otomatis)`)) {
      return;
    }
    this.busyPatchId.set(p.id);
    this.api.applyPatch(p.id).subscribe({
      next: (r) => {
        this.busyPatchId.set(null);
        this.patchMsg.set(`✅ Patch diterapkan ke ${p.file_path}! Backup: ${r.backup_path}`);
        this.loadPatches(p.finding_id);
      },
      error: (e) => {
        this.busyPatchId.set(null);
        this.patchMsg.set(`✕ Gagal apply patch: ${e?.error?.error ?? e.message}`);
      },
    });
  }

  protected rejectPatch(p: FindingPatchRecord): void {
    this.busyPatchId.set(p.id);
    this.api.rejectPatch(p.id).subscribe({
      next: () => {
        this.busyPatchId.set(null);
        this.patchMsg.set(`Patch #${p.id} ditolak. Kode Anda tidak diubah.`);
        this.loadPatches(p.finding_id);
      },
      error: (e) => {
        this.busyPatchId.set(null);
        this.patchMsg.set(`✕ Gagal menolak patch: ${e?.error?.error ?? e.message}`);
      },
    });
  }

  protected retestPatch(p: FindingPatchRecord): void {
    this.busyPatchId.set(p.id);
    this.patchMsg.set('🧪 Menjalankan Auto-Retest dengan memutar ulang bukti PoC…');
    this.api.retestPatch(p.id).subscribe({
      next: (r) => {
        this.busyPatchId.set(null);
        this.patchMsg.set(`🧪 Hasil Auto-Retest: ${r.retest_result}`);
        this.loadPatches(p.finding_id);
      },
      error: (e) => {
        this.busyPatchId.set(null);
        this.patchMsg.set(`✕ Auto-Retest gagal: ${e?.error?.error ?? e.message}`);
      },
    });
  }

  protected rollbackPatch(p: FindingPatchRecord): void {
    if (!confirm(`Batalkan perbaikan ini di '${p.file_path}'? Perbaikan lain di file yang sama tetap ada.`)) return;
    this.busyPatchId.set(p.id);
    this.api.rollbackPatch(p.id).subscribe({
      next: () => {
        this.busyPatchId.set(null);
        this.patchMsg.set(`↩ Perbaikan di ${p.file_path} dibatalkan.`);
        this.loadPatches(p.finding_id);
      },
      error: (e) => {
        this.busyPatchId.set(null);
        this.patchMsg.set(`✕ Rollback gagal: ${e?.error?.error ?? e.message}`);
      },
    });
  }

  protected copyDiff(p: FindingPatchRecord): void {
    if (typeof navigator !== 'undefined' && navigator.clipboard) {
      navigator.clipboard.writeText(p.unified_diff).then(() => {
        this.patchMsg.set(`📋 Unified diff untuk ${p.file_path} disalin ke clipboard.`);
      });
    }
  }

  protected setStatus(f: FindingRecord, status: string): void {
    this.api.updateFindingStatus(f.id, status).subscribe(() => this.loadAll());
  }

  protected sevClass(sev: string): string {
    return sev.trim().toLowerCase();
  }

  protected searchTraffic(): void {
    this.api.searchTraffic({ host: this.hostFilter.trim(), q: this.queryFilter.trim() }).subscribe({
      next: (r) => this.exchanges.set(r.exchanges),
    });
  }

  protected inspectTraffic(ex: TrafficExchange): void {
    this.api.getTrafficDetail(ex.id).subscribe({ next: (d) => this.selectedTraffic.set(d) });
  }

  protected replayTraffic(id: string): void {
    this.replayMsg.set('Mengirim ulang request…');
    this.api.replayTraffic(id).subscribe({
      next: (r) => {
        this.replayMsg.set(`Berhasil di-replay → HTTP ${r.replayed.status_code} (${r.replayed.duration_ms}ms)`);
        this.searchTraffic();
      },
      error: (e) => this.replayMsg.set(e?.error?.error ?? 'Replay gagal'),
    });
  }

  protected loadSafety(): void {
    this.api.listPendingApprovals({ all: true }).subscribe({ next: (r) => this.pending.set(r.pending) });
    this.api.listInterceptRules().subscribe({ next: (r) => this.rules.set(r.rules) });
  }

  protected decideApproval(p: PendingApproval, approved: boolean): void {
    this.api.decideApproval(p.id, approved).subscribe(() => this.loadSafety());
  }

  protected applySafetyPreset(kind: 'block-rm' | 'ask-sqlmap' | 'block-git-push'): void {
    if (kind === 'block-rm') {
      this.ruleName = 'Blokir perintah rm (hapus file)';
      this.toolName = 'bash_exec';
      this.matchType = 'argv';
      this.pattern = '["rm"]';
      this.action = 'deny';
      this.priority = 200;
    } else if (kind === 'ask-sqlmap') {
      this.ruleName = 'Minta izin sebelum jalankan sqlmap';
      this.toolName = 'bash_exec';
      this.matchType = 'argv';
      this.pattern = '["sqlmap"]';
      this.action = 'ask';
      this.priority = 150;
    } else {
      this.ruleName = 'Blokir git push';
      this.toolName = 'bash_exec';
      this.matchType = 'argv';
      this.pattern = '["git","push"]';
      this.action = 'deny';
      this.priority = 180;
    }
  }

  protected addRule(): void {
    if (!this.ruleName.trim() || !this.pattern.trim()) return;
    this.api
      .createInterceptRule({
        name: this.ruleName.trim(),
        tool_name: this.toolName,
        match_type: this.matchType,
        pattern: this.pattern.trim(),
        action: this.action,
        priority: this.priority,
      })
      .subscribe({
        next: () => {
          this.ruleName = '';
          this.safetyMsg.set('Aturan keamanan berhasil disimpan.');
          this.loadSafety();
        },
        error: (e) => this.safetyMsg.set(e?.error?.error ?? 'Gagal menyimpan aturan'),
      });
  }

  protected statusPillClass(code: number): string {
    if (code >= 500) return 'critical';
    if (code >= 400) return 'medium';
    if (code >= 200 && code < 300) return 'ok';
    return '';
  }
}
