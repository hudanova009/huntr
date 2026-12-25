import { ChangeDetectionStrategy, Component, computed, effect, inject, input, output, signal, untracked } from '@angular/core';
import { RouterLink } from '@angular/router';
import { Observable } from 'rxjs';
import { CodeSourceSummary, FindingPatchRecord, FindingRecord, HavenApi } from '../../api/haven-api';
import { errorText } from '../../core/http-error.interceptor';
import { findingStatusLabel, patchStatusLabel, severityLabel } from '../../core/labels';
import { LanguageService } from '../../core/language.service';
import { PatchJobs } from '../../core/patch-jobs';
import { ConfirmService } from '../../ui/confirm';
import { Icon } from '../../ui/icon';
import { Menu } from '../../ui/menu';
import { DiffView } from './diff-view';

const PROOF_LINES = 12;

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
  readonly websiteId = input.required<number>();
  readonly changed = output<void>();

  private readonly api = inject(HavenApi);
  private readonly confirm = inject(ConfirmService);
  protected readonly jobs = inject(PatchJobs);
  protected readonly t = inject(LanguageService).t;
  protected readonly severity = severityLabel;
  protected readonly findingStatus = findingStatusLabel;
  protected readonly patchStatus = patchStatusLabel;

  private readonly id = computed(() => this.finding().id);
  /** Newest first; null until loaded. */
  private readonly patches = signal<FindingPatchRecord[] | null>(null);
  protected readonly loaded = computed(() => this.patches() !== null);
  protected readonly patch = computed(() => this.patches()?.[0] ?? null);
  protected readonly older = computed(() => this.patches()?.slice(1) ?? []);
  protected readonly inCode = computed(() => ['applied', 'verified_fixed'].includes(this.patch()?.status ?? ''));
  protected readonly waiting = computed(() => ['proposed', 'rolled_back'].includes(this.patch()?.status ?? ''));
  protected readonly shortProof = computed(() => this.finding().poc.split('\n').length <= PROOF_LINES);

  /** The fix the server refused to apply, mostly because the file changed meanwhile. */
  private readonly refused = signal<number | null>(null);
  /** An undone or refused fix is often no good, so another one can be asked for. */
  protected readonly offerAnother = computed(() => {
    const p = this.patch();
    return this.codeSource().configured && !!p && (p.status === 'rolled_back' || this.refused() === p.id);
  });

  /** What is being done with the fix now. */
  protected readonly doing = signal<'apply' | 'reject' | 'retest' | 'undo' | null>(null);
  protected readonly error = signal('');

  constructor() {
    effect(() => {
      this.id();
      this.jobs.finished();
      untracked(() => this.load());
    });
  }

  private load(): void {
    this.api.listFindingPatches(this.id()).subscribe({
      next: ({ patches }) => this.patches.set([...patches].sort((a, b) => b.id - a.id)),
      error: (e) => this.error.set(errorText(this.t(), e)),
    });
  }

  protected prepare(): void {
    this.error.set('');
    this.jobs.start(this.id());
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
