import { Component, OnInit, inject, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { HavenApi, InterceptRule, PendingApproval } from '../../api/haven-api';

@Component({
  selector: 'app-approvals',
  imports: [FormsModule],
  templateUrl: './approvals.html',
})
export class Approvals implements OnInit {
  private readonly api = inject(HavenApi);
  protected readonly pending = signal<PendingApproval[]>([]);
  protected readonly rules = signal<InterceptRule[]>([]);
  protected readonly statusMsg = signal('');

  protected ruleName = '';
  protected toolName = 'bash_exec';
  protected matchType = 'argv';
  protected pattern = '["rm"]';
  protected action = 'deny';
  protected priority = 150;

  ngOnInit(): void {
    this.load();
  }

  protected load(): void {
    this.api.listPendingApprovals({ all: true }).subscribe({
      next: (r) => this.pending.set(r.pending),
    });
    this.api.listInterceptRules().subscribe({
      next: (r) => this.rules.set(r.rules),
    });
  }

  protected decide(item: PendingApproval, approved: boolean): void {
    this.api.decideApproval(item.id, approved).subscribe(() => this.load());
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
          this.statusMsg.set('Rule saved.');
          this.load();
        },
        error: (err) => this.statusMsg.set(err?.error?.error ?? 'Failed to add rule'),
      });
  }
}
