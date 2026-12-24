import { Component, OnDestroy, OnInit, computed, inject, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import {
  AptiScanApi,
  EngineEvent,
  FindingRecord,
  HealthResponse,
  TaskRecord,
} from '../../api/aptiscan-api';

@Component({
  selector: 'app-dashboard',
  imports: [RouterLink],
  templateUrl: './dashboard.html',
})
export class Dashboard implements OnInit, OnDestroy {
  private readonly api = inject(AptiScanApi);
  protected readonly health = signal<HealthResponse | null>(null);
  protected readonly tasks = signal<TaskRecord[]>([]);
  protected readonly findings = signal<FindingRecord[]>([]);
  protected readonly skillsCount = signal(0);
  protected readonly liveEvents = signal<EngineEvent[]>([]);
  private source?: EventSource;

  protected readonly severityStats = computed(() => {
    const list = this.findings().filter(
      (f) => !['false_positive', 'duplicate', 'ignored'].includes(f.status),
    );
    const counts = { critical: 0, high: 0, medium: 0, low: 0 };
    for (const f of list) {
      const s = f.severity.toLowerCase();
      if (s === 'critical') counts.critical++;
      else if (s === 'high') counts.high++;
      else if (s === 'medium') counts.medium++;
      else counts.low++;
    }
    const maxVal = Math.max(1, counts.critical, counts.high, counts.medium, counts.low);
    const barWidth = (c: number) => (c > 0 ? Math.max(8, (c / maxVal) * 100) : 0);
    return {
      total: list.length,
      bars: [
        { label: 'Critical', count: counts.critical, width: barWidth(counts.critical), color: '#ef4444' },
        { label: 'High', count: counts.high, width: barWidth(counts.high), color: '#f97316' },
        { label: 'Medium', count: counts.medium, width: barWidth(counts.medium), color: '#eab308' },
        { label: 'Low', count: counts.low, width: barWidth(counts.low), color: '#3b82f6' },
      ],
    };
  });

  protected readonly readinessPercent = computed(() => {
    const h = this.health();
    if (!h) return 0;
    let score = 25;
    if (h.llm_configured) score += 35;
    if (h.counts.tasks > 0) score += 25;
    if (h.noise_profile !== 'off') score += 15;
    return score;
  });

  protected readonly donutDash = computed(() => {
    const circumference = 2 * Math.PI * 42;
    const filled = (this.readinessPercent() / 100) * circumference;
    return `${filled} ${circumference}`;
  });

  protected readonly runningTasksCount = computed(
    () => this.tasks().filter((t) => t.status === 'running').length,
  );

  ngOnInit(): void {
    this.refresh();
    if (typeof EventSource !== 'undefined') {
      this.source = new EventSource(this.api.eventsUrl());
      this.source.addEventListener('engine', (ev: MessageEvent) => {
        try {
          const parsed = JSON.parse(ev.data) as EngineEvent;
          this.liveEvents.update((prev) => [parsed, ...prev].slice(0, 30));
        } catch {
          // ignore malformed SSE frame
        }
      });
    }
  }

  ngOnDestroy(): void {
    this.source?.close();
  }

  protected refresh(): void {
    this.api.health().subscribe({ next: (h) => this.health.set(h) });
    this.api.listTasks().subscribe({ next: (r) => this.tasks.set(r.tasks) });
    this.api.listFindings().subscribe({ next: (r) => this.findings.set(r.findings) });
    this.api.listSkills().subscribe({
      next: (r) => this.skillsCount.set(r.skills.filter((s) => s.enabled).length),
    });
  }

  protected eventIcon(ev: EngineEvent): string {
    if (ev.kind === 'error') return '⚠️';
    if (ev.kind === 'intent_claimed') return '⚡';
    if (ev.kind === 'round') return '🧠';
    if (ev.kind === 'tool_use') return '🔧';
    return '📡';
  }
}
