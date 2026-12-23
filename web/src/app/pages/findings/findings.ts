import { Component, OnInit, inject, signal } from '@angular/core';
import { AptiScanApi, FindingRecord } from '../../api/aptiscan-api';

@Component({
  selector: 'app-findings',
  templateUrl: './findings.html',
})
export class Findings implements OnInit {
  private readonly api = inject(AptiScanApi);
  protected readonly findings = signal<FindingRecord[]>([]);

  ngOnInit(): void {
    this.load();
  }

  protected load(): void {
    this.api.listFindings().subscribe({
      next: (res) => this.findings.set(res.findings),
    });
  }

  protected setStatus(f: FindingRecord, status: string): void {
    this.api.updateFindingStatus(f.id, status).subscribe(() => this.load());
  }

  protected sevClass(sev: string): string {
    return sev.trim().toLowerCase();
  }
}
