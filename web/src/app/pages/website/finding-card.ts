import { ChangeDetectionStrategy, Component, computed, effect, inject, input, linkedSignal, output, signal, untracked } from '@angular/core';
import { RouterLink } from '@angular/router';
import { Observable } from 'rxjs';
import { CodeSourceSummary, FindingPatchRecord, FindingRecord, HavenApi, TaskRecord } from '../../api/haven-api';
import { errorText } from '../../core/http-error.interceptor';
import { findingStatusLabel, patchStatusLabel, severityLabel } from '../../core/labels';
import { LanguageService } from '../../core/language.service';
import { fixesPaused } from '../../core/scan-status';
import { ConfirmService } from '../../ui/confirm';
import { Icon } from '../../ui/icon';
import { Menu } from '../../ui/menu';
import { DiffView } from './diff-view';

const PROOF_LINES = 12;
const RETESTS = { closed: { tone: 'ok', icon: 'check' }, open: { tone: 'bad', icon: 'alert' }, unsure: { tone: 'warn', icon: 'info' } } as const;
const IN_CODE = ['applied', 'verified_fixed'];

/** One finding: what is wrong, the proof, and the fix waiting for a decision. */
@Component({
  selector: 'app-finding-card',
  imports: [RouterLink, Icon, Menu, DiffView],
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: './finding-card.html',
  styleUrl: './finding-card.css',
})
export class FindingCard {
  readonly finding = input.required<FindingRecord>();
  readonly codeSource = input.required<CodeSourceSummary>();
  /** The scan it was found in. */
  readonly scan = input.required<TaskRecord>();
  /** A newer scan of the website; then this one's fixes can only be undone. */
  readonly newer = input<TaskRecord | null>(null);
  /** Against the scan before. */
  readonly compared = input<'new' | 'still' | null>(null);
  /** Goes up when a fix changed, which may also count for this finding. */
  readonly version = input(0);
  readonly changed = output<void>();

  private readonly api = inject(HavenApi);
  private readonly confirm = inject(ConfirmService);
  protected readonly t = inject(LanguageService).t;
  protected readonly severity = severityLabel;
  protected readonly findingStatus = findingStatusLabel;
  protected readonly patchStatus = patchStatusLabel;

  private readonly id = computed(() => this.finding().id);
  /** Newest first; null until loaded. */
  private readonly patches = signal<FindingPatchRecord[] | null>(null);
  protected readonly loaded = computed(() => this.patches() !== null);
  /** The newest one that is in the code or can get there, else the last decision. */
  protected readonly patch = computed(() => {
    const usable = this.patches()?.filter((p) => !p.stale) ?? [];
    return usable.find((p) => p.status === 'proposed' || IN_CODE.includes(p.status)) ?? usable[0] ?? null;
  });
  protected readonly older = computed(() => this.patches()?.filter((p) => this.preparing() || p !== this.patch()) ?? []);
  protected readonly inCode = computed(() => IN_CODE.includes(this.patch()?.status ?? ''));
  protected readonly testing = computed(() => this.inCode() && this.patch()?.retest_state === 'running');
  /** The other findings this fix closes, as "#4, #9". */
  protected readonly alsoCloses = computed(() => {
    const p = this.patch();
    const all = p ? [p.finding_id, ...p.shared_with] : [];
    return all.filter((id) => id !== this.id()).map((id) => `#${id}`).join(', ');
  });
  protected readonly waiting = computed(() => ['proposed', 'rolled_back'].includes(this.patch()?.status ?? ''));
  protected readonly shortProof = computed(() => this.finding().poc.split('\n').length <= PROOF_LINES);

  protected readonly fix = linkedSignal(() => this.finding().fix ?? null);
  protected readonly closed = computed(() => !['open', 'confirmed'].includes(this.finding().status));
  protected readonly preparing = computed(() => ['queued', 'working'].includes(this.fix()?.state ?? '') && !this.closed() && !this.inCode() && !this.newer());
  protected readonly paused = computed(() => fixesPaused(this.scan()));
  protected readonly replaced = computed(() => !!this.patches()?.[0]?.stale);
  protected readonly restartOnly = computed(() => this.fix()?.state === 'ready' && this.fix()!.note === 'restart' && !this.patch());
  /** Why one fix counts for several findings, as the AI put it. */
  protected readonly sharedBecause = computed(() => (this.fix()?.note === 'restart' ? '' : (this.fix()?.note ?? '')));
  protected readonly retested = computed(() => {
    const state = this.patch()?.retest_state;
    return state && state !== 'running' ? { ...RETESTS[state], label: this.t().fix.retests[state] } : null;
  });
  protected readonly failure = computed(() => this.error() || (this.fix()?.state === 'failed' && !this.inCode() ? this.fix()!.error : ''));

  /** The fix the server refused to apply, mostly because the file changed meanwhile. */
  private readonly refused = signal<number | null>(null);
  /** An undone or refused fix is often no good, so another one can be asked for. */
  protected readonly offerAnother = computed(() => {
    const p = this.patch();
    return this.codeSource().configured && !!p && (p.status === 'rolled_back' || this.refused() === p.id);
  });

  /** What is being done with the fix now. */
  protected readonly doing = signal<'apply' | 'reject' | 'retest' | 'undo' | 'prepare' | null>(null);
  protected readonly error = signal('');

  constructor() {
    const stand = computed(() => [this.id(), this.finding().fix?.updated_at, this.version()].join());
    effect(() => {
      stand();
      untracked(() => this.load());
    });
    effect(() => {
      this.finding(); // new with every refresh of the page
      if (untracked(this.testing)) untracked(() => this.load());
    });
  }

  private load(): void {
    this.api.listFindingPatches(this.id()).subscribe({
      next: ({ patches }) => this.patches.set([...patches].sort((a, b) => b.id - a.id)),
      error: (e) => this.error.set(errorText(this.t(), e)),
    });
  }

  protected prepare(): void {
    if (this.doing()) return;
    this.error.set('');
    this.doing.set('prepare');
    this.api.askForFix(this.id()).subscribe({
      next: ({ fix }) => {
        this.doing.set(null);
        this.fix.set(fix);
        this.changed.emit();
      },
      error: (e) => {
        this.doing.set(null);
        this.error.set(errorText(this.t(), e));
      },
    });
  }

  /** This click is the programmer's approval; nothing else writes to the code. */
  protected apply(patch: FindingPatchRecord): void {
    this.run('apply', () => this.api.applyPatch(patch.id));
  }

  protected reject(patch: FindingPatchRecord): void {
    this.run('reject', () => this.api.rejectPatch(patch.id));
  }

  protected retest(patch: FindingPatchRecord): void {
    this.run('retest', () => this.api.retestPatch(patch.id));
  }

  protected async undo(patch: FindingPatchRecord): Promise<void> {
    const t = this.t();
    const yes = await this.confirm.ask({
      title: t.fix.undoTitle,
      message: t.fix.undoText(patch.file_path),
      confirmLabel: t.fix.undo,
      danger: true,
    });
    if (yes) this.run('undo', () => this.api.rollbackPatch(patch.id));
  }

  private run(what: 'apply' | 'reject' | 'retest' | 'undo', send: () => Observable<unknown>): void {
    if (this.doing()) return;
    this.error.set('');
    this.doing.set(what);
    send().subscribe({
      next: () => {
        this.doing.set(null);
        this.load();
        this.changed.emit();
      },
      error: (e) => {
        this.doing.set(null);
        this.error.set(errorText(this.t(), e));
        if (what === 'apply') this.refused.set(this.patch()?.id ?? null);
        this.load();
      },
    });
  }

  protected mark(status: string): void {
    this.api.updateFindingStatus(this.id(), status).subscribe(() => this.changed.emit());
  }

  protected outcome(value: string): string {
    return (this.t().proof as unknown as Record<string, string>)[value] ?? value;
  }
}
