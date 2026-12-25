import { ChangeDetectionStrategy, Component, computed, inject, linkedSignal, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import { Observable } from 'rxjs';
import { ActivityRecord, ExplorationNode, HuntrApi } from '../../api/huntr-api';
import { ActivityLine, describeActivity } from '../../core/activity';
import { relativeTime } from '../../core/labels';
import { LanguageService } from '../../core/language.service';
import { perScan } from '../../core/per-scan';
import { canResume, endReason, fixesPaused, isActive, scanStages } from '../../core/scan-status';
import { WebsiteStore } from '../../core/website-store';
import { fieldText } from '../../ui/code-source-form';
import { ConfirmService } from '../../ui/confirm';
import { Icon, IconName } from '../../ui/icon';
import { ScanBadge } from '../../ui/scan-badge';

const SHORT_LIST = 12;

@Component({
  selector: 'app-progress',
  imports: [RouterLink, Icon, ScanBadge],
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: './progress.html',
  styleUrl: './progress.css',
})
export class Progress {
  protected readonly store = inject(WebsiteStore);
  private readonly api = inject(HuntrApi);
  private readonly confirm = inject(ConfirmService);
  private readonly language = inject(LanguageService);
  protected readonly t = this.language.t;
  protected readonly text = fieldText;

  protected readonly active = computed(() => isActive(this.store.scan()!));
  protected readonly stages = computed(() => scanStages(this.t(), this.store.scan()!));
  protected readonly canContinue = computed(() => canResume(this.store.scan()!));
  protected readonly canFinish = computed(() => ['running', 'paused'].includes(this.store.scan()!.status));
  /** Why this scan cannot go on or verify its findings now. */
  protected readonly waits = computed(() => (this.active() ? '' : this.store.blocked()));
  protected readonly ended = computed(() => endReason(this.t(), this.store.scan()!));
  /** What the verification says about itself, once it ended. */
  protected readonly verified = computed(() => {
    const { status, verification_status, verification_summary } = this.store.scan()!;
    return status === 'achieved' && ['done', 'skipped'].includes(verification_status ?? '') ? verification_summary : '';
  });
  protected readonly fixesPaused = computed(() => fixesPaused(this.store.scan()!));
  protected readonly sending = signal(false);

  protected readonly graph = perScan((id) => this.api.getTaskGraph(id));
  private readonly nodes = computed(() => this.graph.data()?.nodes ?? []);
  /** A task that was interrupted stays marked as running until the scan goes on. */
  protected readonly working = computed(() => (this.active() ? this.nodes().filter((n) => n.kind === 'intent' && n.state === 'running') : []));
  protected readonly hints = computed(() => this.nodes().filter((n) => n.kind === 'hint'));

  /** foxguard static hints (dugaan): shown only when a code scan produced any. */
  protected readonly staticLeads = perScan((id) => this.api.getStaticLeads(id));
  protected readonly leads = computed(() => this.staticLeads.data()?.leads ?? []);
  protected readonly leadMap = computed(() => this.staticLeads.data()?.map ?? null);
  protected readonly leadCounts = computed(() => this.staticLeads.data()?.counts ?? null);
  protected readonly routeLeads = computed(() => this.leads().filter((l) => l.rule_id === 'missing-guard'));
  protected readonly codeLeads = computed(() => this.leads().filter((l) => l.rule_id !== 'missing-guard'));
  protected readonly map = computed(() => {
    const m = this.t().map;
    const columns: { kind: string; title: string; icon: IconName }[] = [
      { kind: 'goal', title: m.goals, icon: 'target' },
      { kind: 'intent', title: m.tasks, icon: 'list' },
      { kind: 'fact', title: m.facts, icon: 'info' },
      { kind: 'finding', title: m.findings, icon: 'shield' },
    ];
    return columns.map((c) => ({ ...c, nodes: this.nodes().filter((n) => n.kind === c.kind) }));
  });

  protected readonly activity = perScan((id) => this.api.getTaskActivity(id));
  protected readonly full = signal(false);
  protected readonly all = signal(false);
  private readonly lines = computed<{ record: ActivityRecord; line: ActivityLine }[]>(() => {
    const newest = [...(this.activity.data()?.activity ?? [])].reverse();
    const url = this.store.website()?.url ?? '';
    return newest.flatMap((record) => {
      const line = describeActivity(this.t(), record, url);
      if (this.full()) return [{ record, line: line ?? { icon: 'more' as const, text: record.summary ?? '' } }];
      return line ? [{ record, line }] : [];
    });
  });
  protected readonly shown = computed(() => (this.all() ? this.lines() : this.lines().slice(0, SHORT_LIST)));
  protected readonly hidden = computed(() => this.lines().length - this.shown().length);

  /** Meant for the scan on screen, so it goes when another one is chosen. */
  protected readonly hint = linkedSignal({ source: this.store.scanId, computation: () => '' });
  protected readonly hinting = signal(false);

  protected toggle(): void {
    this.send((id) => (this.canContinue() ? this.api.startTask(id) : this.api.pauseTask(id)));
  }

  protected toggleFixes(): void {
    this.send((id) => (this.fixesPaused() ? this.api.resumeFixes(id) : this.api.pauseFixes(id)));
  }

  protected async finish(): Promise<void> {
    const t = this.t().progress;
    const id = this.store.scan()!.id;
    const yes = await this.confirm.ask({ title: t.finishTitle(id), message: t.finishText, confirmLabel: t.finish });
    if (yes) this.send(() => this.api.finishTask(id));
  }

  private send(request: (scanId: number) => Observable<unknown>): void {
    if (this.sending()) return;
    this.sending.set(true);
    request(this.store.scan()!.id).subscribe({
      next: () => {
        this.sending.set(false);
        this.store.refresh();
      },
      error: () => {
        this.sending.set(false);
        this.store.refresh(); // it probably changed elsewhere
      },
    });
  }

  protected sendHint(): void {
    const text = this.hint().trim();
    if (!text || this.hinting()) return;
    this.hinting.set(true);
    this.api.addHint(this.store.scan()!.id, text).subscribe({
      next: () => {
        this.hinting.set(false);
        this.hint.set('');
        this.graph.refresh();
      },
      error: () => this.hinting.set(false),
    });
  }

  protected label(n: ExplorationNode): string {
    const p = n.payload;
    return String(p['summary'] ?? p['text'] ?? p['name'] ?? p['title'] ?? `#${n.id}`);
  }

  protected detail(n: ExplorationNode): string {
    const p = n.payload;
    const text = String((n.kind === 'finding' ? p['summary'] : (p['instructions'] ?? p['detail'])) ?? n.blocked_reason ?? '');
    return text === this.label(n) ? '' : text;
  }

  protected state(value: string): string {
    return (this.t().nodeState as Record<string, string>)[value] ?? value;
  }

  protected ago(iso: string): string {
    return relativeTime(this.language.lang(), iso);
  }
}
