import { JsonPipe } from '@angular/common';
import { Component, OnDestroy, OnInit, computed, inject, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import {
  ActivityRecord,
  HavenApi,
  BrowserState,
  ExplorationNode,
  FindingVerification,
  IdentityDiffResult,
  SshTargetConfig,
  LocalCodeConfig,
  TaskCredential,
  TaskProgress,
  TaskRecord,
} from '../../api/haven-api';

export interface GoalTemplate {
  id: string;
  icon: string;
  label: string;
  shortDesc: string;
  category: string;
  title: string;
  goal: string;
  description: string;
}

type DetailTab = 'graph' | 'browser' | 'verify' | 'accounts' | 'ssh' | 'activity';

const GOAL_TEMPLATES: GoalTemplate[] = [
  {
    id: 'web-owasp',
    icon: '🛡️',
    label: 'Web OWASP Top 10',
    shortDesc: 'Cek XSS, SQLi, IDOR, auth & misconfig secara menyeluruh',
    category: 'Populer',
    title: 'Web App Security Audit (OWASP Top 10)',
    goal: 'Map all reachable endpoints, parameters, and technologies within scope; test for OWASP Top 10 vulnerabilities (XSS, SQLi, IDOR/BOLA, SSRF, broken auth, security misconfigurations); report only reproduced findings with verifiable PoCs and traffic evidence.',
    description: 'Comprehensive black-box web application penetration test.',
  },
  {
    id: 'auth-access',
    icon: '🔐',
    label: 'Login & Hak Akses',
    shortDesc: 'Uji login bypass, session cookie, JWT & privilege escalation',
    category: 'Auth',
    title: 'Authentication & Privilege Escalation Audit',
    goal: 'Analyze login, session cookies, JWT tokens, password reset, and role boundaries; attempt authentication bypass, session fixation, JWT tampering, and horizontal/vertical privilege escalation; confirm every finding with concrete before/after evidence.',
    description: 'Deep-dive into login flows, sessions, JWT, and RBAC.',
  },
  {
    id: 'api-audit',
    icon: '⚡',
    label: 'API Security Audit',
    shortDesc: 'Audit REST/GraphQL, BOLA/IDOR, mass assignment & data leak',
    category: 'API',
    title: 'REST / GraphQL API Security Assessment',
    goal: 'Discover API routes, Swagger/OpenAPI schemas, and parameters; test for BOLA/IDOR, broken function-level authorization (BFLA), mass assignment, excessive data exposure, and injection flaws; provide reproducible HTTP PoCs for every confirmed issue.',
    description: 'Focused assessment for backend REST/GraphQL APIs.',
  },
  {
    id: 'recon-surface',
    icon: '🔍',
    label: 'Safe Recon & Exposure',
    shortDesc: 'Aman & non-destruktif: cari halaman, header, .env/.git terbuka',
    category: 'Aman',
    title: 'External Attack Surface & Exposure Recon',
    goal: 'Enumerate subdomains, open services, technology fingerprints, security headers, CORS policies, and exposed sensitive files (.env, .git, backups, debug endpoints, admin panels) strictly within scope without destructive payloads.',
    description: 'Safe reconnaissance and exposure discovery.',
  },
  {
    id: 'injection-focus',
    icon: '💉',
    label: 'Injection (SQLi / SSTI)',
    shortDesc: 'Fokus uji SQL Injection, Command Injection, SSTI & XXE',
    category: 'Exploit',
    title: 'Injection Vulnerability Assessment',
    goal: 'Identify all user-controlled inputs (query params, form bodies, JSON fields, headers, file uploads) and systematically test for SQL injection, OS command injection, SSTI, and XXE; prove actual execution or unauthorized data extraction.',
    description: 'Targeted testing for high-severity server-side injections.',
  },
  {
    id: 'race-logic',
    icon: '🏁',
    label: 'Race Condition & Logic',
    shortDesc: 'Uji alur checkout/kupon/saldo dengan burst Last-Byte Sync',
    category: 'Logic',
    title: 'Business Logic & Race Condition Audit',
    goal: 'Identify state-changing endpoints (checkout, coupon redemption, balance transfer, invite limits) and test for workflow bypasses, parameter tampering, and TOCTOU race conditions using synchronized race_http bursts.',
    description: 'Targets multi-step workflows and concurrency bugs.',
  },
];

@Component({
  selector: 'app-tasks',
  imports: [FormsModule, JsonPipe],
  templateUrl: './tasks.html',
})
export class Tasks implements OnInit, OnDestroy {
  protected readonly api = inject(HavenApi);
  protected readonly goalTemplates = GOAL_TEMPLATES;
  protected selectedTemplateId = 'web-owasp';

  protected readonly tasks = signal<TaskRecord[]>([]);
  protected readonly selectedTask = signal<TaskRecord | null>(null);
  protected readonly selectedProgress = signal<TaskProgress | null>(null);
  protected readonly detailTab = signal<DetailTab>('graph');
  protected readonly editingTaskId = signal<number | null>(null);
  protected readonly nodes = signal<ExplorationNode[]>([]);
  protected readonly selectedNode = signal<ExplorationNode | null>(null);
  protected readonly activity = signal<ActivityRecord[]>([]);
  protected readonly activityTotal = signal(0);
  protected readonly message = signal('');
  protected readonly showAdvanced = signal(false);
  protected readonly showRawActivity = signal(false);
  protected readonly autoRefresh = signal(true);

  // Verifikasi tambahan via browser
  protected readonly verifications = signal<FindingVerification[]>([]);

  // Phase 1: Multi-role Test Credentials & Identity Diff
  protected readonly credentials = signal<TaskCredential[]>([]);
  protected credRole = 'Admin';
  protected credUsername = '';
  protected credPassword = '';
  protected credLoginUrl = '';
  protected credAuthHeader = '';
  protected credCookies = '';
  protected credNotes = '';
  protected diffUrl = '';
  protected diffMethod = 'GET';
  protected diffBody = '';
  protected readonly diffLoading = signal(false);
  protected readonly diffResult = signal<IdentityDiffResult | null>(null);

  // Phase 2: Autonomous Playwright Browser
  protected readonly browserState = signal<BrowserState | null>(null);
  protected browserUrl = '';
  protected browserTypeText = '';
  protected readonly browserBusy = signal(false);
  protected readonly lastClickMarker = signal<{ pctX: number; pctY: number } | null>(null);
  private browserPollTimer?: ReturnType<typeof setInterval>;

  // Phase 3: Dev Server SSH / Greybox Target
  protected readonly sshConfig = signal<SshTargetConfig | null>(null);
  protected sshHost = '';
  protected sshPort = 22;
  protected sshUsername = '';
  protected sshAuthType = 'password';
  protected sshSecret = '';
  protected sshRootPath = '/var/www/html';
  protected sshAutoBranch = true;
  protected readonly sshBusy = signal(false);
  protected readonly sshMsg = signal('');

  // Local code folder (standalone remediation target; preferred over SSH)
  protected readonly localConfig = signal<LocalCodeConfig | null>(null);
  protected localRootPath = '';
  protected localAutoBranch = false;
  protected readonly localBusy = signal(false);
  protected readonly localMsg = signal('');
  protected readonly localEntries = signal<string[]>([]);

  private pollTimer?: ReturnType<typeof setInterval>;

  // Create/Edit form state
  protected title = GOAL_TEMPLATES[0].title;
  protected goal = GOAL_TEMPLATES[0].goal;
  protected description = GOAL_TEMPLATES[0].description;
  protected scopeDomains = '';
  protected targetGate = true;
  protected turboMode = false;
  protected llmRotate = false;
  protected autoStart = true;

  // Hint input
  protected hintText = '';

  // Visual Graph Layers
  protected readonly goalNodes = computed(() =>
    this.nodes().filter((n) => n.kind === 'goal'),
  );
  protected readonly intentNodes = computed(() =>
    this.nodes().filter((n) => n.kind === 'intent'),
  );
  protected readonly factNodes = computed(() =>
    this.nodes().filter((n) => n.kind === 'fact'),
  );
  protected readonly findingNodes = computed(() =>
    this.nodes().filter((n) => n.kind === 'finding'),
  );

  ngOnInit(): void {
    this.loadTasks(true);
    this.pollTimer = setInterval(() => {
      const cur = this.selectedTask();
      if (!this.autoRefresh() || !cur) return;
      if (cur.status === 'running') {
        this.loadTasks(false);
        this.refreshSelected(cur.id);
      }
    }, 5000);

    this.browserPollTimer = setInterval(() => {
      const cur = this.selectedTask();
      const bs = this.browserState();
      if (this.detailTab() === 'browser' && cur && bs?.active && !this.browserBusy()) {
        this.loadBrowserState(cur.id, true);
      }
    }, 1800);
  }

  ngOnDestroy(): void {
    if (this.pollTimer) clearInterval(this.pollTimer);
    if (this.browserPollTimer) clearInterval(this.browserPollTimer);
  }

  protected applyTemplate(tpl: GoalTemplate): void {
    this.selectedTemplateId = tpl.id;
    this.title = tpl.title;
    this.goal = tpl.goal;
    this.description = tpl.description;
  }

  protected loadTasks(autoSelectFirst = false): void {
    this.api.listTasks().subscribe({
      next: (res) => {
        this.tasks.set(res.tasks);
        const cur = this.selectedTask();
        if (cur) {
          const updated = res.tasks.find((t) => t.id === cur.id) ?? null;
          this.selectedTask.set(updated);
          if (updated?.progress) this.selectedProgress.set(updated.progress);
        } else if (autoSelectFirst && res.tasks.length > 0) {
          this.select(res.tasks[0]);
        }
      },
    });
  }

  protected editTask(task: TaskRecord): void {
    this.editingTaskId.set(task.id);
    this.selectedTemplateId = '';
    this.title = task.title;
    this.goal = task.goal;
    this.description = task.description;
    this.targetGate = task.target_gate;
    this.turboMode = task.turbo_mode;
    this.llmRotate = task.llm_rotate;
    this.scopeDomains = '';
    this.showAdvanced.set(true);
    this.message.set(`Mengedit Scan #${task.id} — ubah lalu klik Simpan Perubahan Scan.`);
    this.api.getTask(task.id).subscribe({
      next: (res) => {
        this.scopeDomains = res.scope.map((s) => s.value).join(', ');
      },
    });
  }

  protected cancelEdit(): void {
    this.editingTaskId.set(null);
    this.applyTemplate(GOAL_TEMPLATES[0]);
    this.scopeDomains = '';
    this.targetGate = true;
    this.turboMode = false;
    this.llmRotate = false;
    this.autoStart = true;
    this.message.set('');
  }

  protected deleteTask(task: TaskRecord): void {
    if (!confirm(`Hapus Scan #${task.id} (${task.title}) beserta seluruh data graf & temuannya?`)) {
      return;
    }
    this.api.deleteTask(task.id).subscribe({
      next: () => {
        if (this.editingTaskId() === task.id) this.cancelEdit();
        if (this.selectedTask()?.id === task.id) {
          this.selectedTask.set(null);
          this.selectedProgress.set(null);
          this.nodes.set([]);
          this.selectedNode.set(null);
          this.activity.set([]);
          this.activityTotal.set(0);
          this.credentials.set([]);
          this.sshConfig.set(null);
          this.browserState.set(null);
        }
        this.message.set(`Scan #${task.id} dihapus.`);
        this.loadTasks();
      },
      error: (err) => this.message.set(err?.error?.error ?? 'Gagal menghapus scan'),
    });
  }

  protected create(): void {
    if (!this.title.trim() || !this.goal.trim()) return;
    const scope = this.scopeDomains
      .split(/[\n,]/)
      .map((s) => s.trim())
      .filter(Boolean)
      .map((value) => ({
        kind:
          value.startsWith('http://') || value.startsWith('https://')
            ? 'url'
            : value.includes('/')
              ? 'cidr'
              : 'domain',
        value,
      }));

    const editId = this.editingTaskId();
    if (editId !== null) {
      this.api
        .updateTask(editId, {
          title: this.title.trim(),
          description: this.description.trim(),
          goal: this.goal.trim(),
          scope,
          target_gate: this.targetGate,
          turbo_mode: this.turboMode,
          llm_rotate: this.llmRotate,
        })
        .subscribe({
          next: (res) => {
            this.cancelEdit();
            this.message.set(`Scan #${res.task.id} diperbarui.`);
            this.loadTasks();
            this.select(res.task);
          },
          error: (err) => this.message.set(err?.error?.error ?? 'Gagal update scan'),
        });
      return;
    }

    this.api
      .createTask({
        title: this.title.trim(),
        description: this.description.trim(),
        goal: this.goal.trim(),
        scope,
        target_gate: this.targetGate,
        turbo_mode: this.turboMode,
        llm_rotate: this.llmRotate,
        auto_start: this.autoStart,
      })
      .subscribe({
        next: (res) => {
          this.scopeDomains = '';
          this.message.set(`Scan #${res.task.id} dibuat & mulai berjalan!`);
          this.loadTasks();
          this.select(res.task);
        },
        error: (err) => this.message.set(err?.error?.error ?? 'Gagal membuat scan'),
      });
  }

  protected select(task: TaskRecord): void {
    this.selectedTask.set(task);
    this.selectedProgress.set(task.progress ?? null);
    this.selectedNode.set(null);
    this.diffResult.set(null);
    this.sshMsg.set('');
    this.refreshSelected(task.id);
    this.loadTaskMeta(task.id);
    this.loadBrowserState(task.id);
  }

  protected refreshSelected(id: number): void {
    this.api.getTaskGraph(id).subscribe({ next: (res) => this.nodes.set(res.nodes) });
    this.api.getTaskActivity(id).subscribe({
      next: (res) => {
        this.activity.set(res.activity);
        this.activityTotal.set(res.total ?? res.activity.length);
      },
    });
    if (this.detailTab() === 'browser') {
      this.loadBrowserState(id);
    }
  }

  protected loadTaskMeta(id: number): void {
    this.api.getLocalCode(id).subscribe({
      next: (r) => {
        this.localConfig.set(r.local_code ?? null);
        this.localRootPath = r.local_code?.app_root_path ?? '';
        this.localAutoBranch = r.local_code?.auto_git_branch ?? false;
        this.localEntries.set([]);
      },
    });
    this.api.getTask(id).subscribe({
      next: (res) => {
        this.selectedProgress.set(res.progress);
        this.credentials.set(res.credentials ?? []);
        this.verifications.set(res.verifications ?? []);
        this.sshConfig.set(res.ssh ?? null);
        if (res.ssh) {
          this.sshHost = res.ssh.host;
          this.sshPort = res.ssh.port;
          this.sshUsername = res.ssh.username;
          this.sshAuthType = res.ssh.auth_type;
          this.sshRootPath = res.ssh.app_root_path;
          this.sshAutoBranch = res.ssh.auto_git_branch;
          this.sshSecret = '';
        } else {
          this.sshHost = '';
          this.sshPort = 22;
          this.sshUsername = '';
          this.sshAuthType = 'password';
          this.sshRootPath = '/var/www/html';
          this.sshAutoBranch = true;
          this.sshSecret = '';
        }
        const firstScope = res.scope[0]?.value ?? '';
        if (firstScope && !this.browserUrl) {
          this.browserUrl = firstScope.startsWith('http') ? firstScope : `http://${firstScope}/`;
        }
        if (firstScope && !this.diffUrl) {
          this.diffUrl = firstScope.startsWith('http') ? firstScope : `http://${firstScope}/`;
        }
      },
    });
  }

  protected switchDetailTab(tab: DetailTab): void {
    this.detailTab.set(tab);
    const cur = this.selectedTask();
    if (!cur) return;
    if (tab === 'browser') this.loadBrowserState(cur.id);
    if (tab === 'accounts' || tab === 'ssh' || tab === 'verify') this.loadTaskMeta(cur.id);
  }

  // ---- Verifikasi tambahan: pelabelan ramah operator ----
  protected verifLabel(outcome: string): string {
    switch (outcome) {
      case 'verified':
        return 'Terbukti';
      case 'not_reproduced':
        return 'Perlu ditinjau';
      case 'blocked':
        return 'Terhalang';
      case 'skipped':
        return 'Dilewati';
      default:
        return outcome;
    }
  }

  protected verifClass(outcome: string): 'ok' | 'warn' | 'idle' {
    if (outcome === 'verified') return 'ok';
    if (outcome === 'not_reproduced' || outcome === 'blocked') return 'warn';
    return 'idle';
  }

  protected verifIcon(outcome: string): string {
    if (outcome === 'verified') return '✓';
    if (outcome === 'not_reproduced') return '!';
    if (outcome === 'blocked') return '⛔';
    return '–';
  }

  protected readonly verifiedCount = computed(
    () => this.verifications().filter((v) => v.outcome === 'verified').length,
  );

  protected start(task: TaskRecord): void {
    this.api.startTask(task.id).subscribe(() => {
      this.loadTasks();
      this.refreshSelected(task.id);
    });
  }

  protected pause(task: TaskRecord): void {
    this.api.pauseTask(task.id).subscribe(() => this.loadTasks());
  }

  protected toggleFlag(
    task: TaskRecord,
    key: 'target_gate' | 'turbo_mode' | 'llm_rotate',
  ): void {
    this.api.updateTaskFlags(task.id, { [key]: !task[key] }).subscribe(() => this.loadTasks());
  }

  protected sendHint(): void {
    const task = this.selectedTask();
    if (!task || !this.hintText.trim()) return;
    this.api.addHint(task.id, this.hintText.trim()).subscribe(() => {
      this.hintText = '';
      this.refreshSelected(task.id);
    });
  }

  // ===== PHASE 1: TEST CREDENTIALS & IDENTITY DIFF =====
  protected addCredential(): void {
    const task = this.selectedTask();
    if (!task || !this.credRole.trim()) return;
    this.api
      .addCredential(task.id, {
        role_label: this.credRole.trim(),
        username: this.credUsername.trim(),
        password: this.credPassword,
        login_url: this.credLoginUrl.trim(),
        auth_header: this.credAuthHeader.trim(),
        cookies: this.credCookies.trim(),
        notes: this.credNotes.trim(),
      })
      .subscribe({
        next: () => {
          this.credUsername = '';
          this.credPassword = '';
          this.credAuthHeader = '';
          this.credCookies = '';
          this.credNotes = '';
          this.message.set(`✓ Akun uji '${this.credRole}' disimpan terenkripsi AES-256-GCM.`);
          this.loadTaskMeta(task.id);
        },
        error: (e) => this.message.set(e?.error?.error ?? 'Gagal menyimpan akun uji'),
      });
  }

  protected deleteCredential(c: TaskCredential): void {
    const task = this.selectedTask();
    if (!task || !confirm(`Hapus akun uji '${c.role_label}'?`)) return;
    this.api.deleteCredential(c.id).subscribe(() => {
      this.message.set(`Akun uji '${c.role_label}' dihapus.`);
      this.loadTaskMeta(task.id);
    });
  }

  protected runIdentityDiff(): void {
    const task = this.selectedTask();
    if (!task || !this.diffUrl.trim()) return;
    this.diffLoading.set(true);
    this.diffResult.set(null);
    this.api
      .runIdentityDiff(task.id, {
        url: this.diffUrl.trim(),
        method: this.diffMethod,
        body: this.diffBody,
      })
      .subscribe({
        next: (res) => {
          this.diffResult.set(res);
          this.diffLoading.set(false);
        },
        error: (e) => {
          this.message.set(e?.error?.error ?? 'Gagal menjalankan Identity Diff');
          this.diffLoading.set(false);
        },
      });
  }

  // ===== PHASE 2: PLAYWRIGHT LIVE BROWSER =====
  protected loadBrowserState(taskId: number, refresh = false): void {
    this.api.getBrowserState(taskId, refresh).subscribe({
      next: (st) => {
        this.browserState.set(st);
        if (st.url && st.url !== 'about:blank') this.browserUrl = st.url;
      },
      error: () => {
        // sidecar might be cold until first navigate
      },
    });
  }

  protected navigateBrowser(): void {
    const task = this.selectedTask();
    if (!task || !this.browserUrl.trim()) return;
    this.browserBusy.set(true);
    this.api.browserNavigate(task.id, this.browserUrl.trim()).subscribe({
      next: (st) => {
        this.browserBusy.set(false);
        this.browserState.set(st);
        if (st.url) this.browserUrl = st.url;
      },
      error: (e) => {
        this.browserBusy.set(false);
        this.message.set(e?.error?.error ?? 'Gagal membuka URL di Playwright Browser');
      },
    });
  }

  protected toggleTakeover(): void {
    const task = this.selectedTask();
    const st = this.browserState();
    if (!task) return;
    const nextVal = !(st?.takeover ?? false);
    this.browserBusy.set(true);
    this.api.browserTakeover(task.id, nextVal).subscribe({
      next: (updated) => {
        this.browserBusy.set(false);
        this.browserState.set(updated);
        this.message.set(
          nextVal
            ? '✋ Take-Over aktif! Anda sekarang bisa langsung KLIK, SCROLL, dan KETIK di layar Chromium di bawah (AI dijeda).'
            : '▶ Take-Over selesai: AI dapat kembali mengontrol browser.',
        );
      },
      error: (e) => {
        this.browserBusy.set(false);
        this.message.set(e?.error?.error ?? 'Gagal mengubah mode Take-Over');
      },
    });
  }

  protected toggleHeadedWindow(): void {
    const task = this.selectedTask();
    const st = this.browserState();
    if (!task) return;
    const wantHeaded = !(st?.headed ?? false);
    this.browserBusy.set(true);
    this.message.set(
      wantHeaded
        ? '🪟 Membuka jendela Chrome Desktop asli dengan sesi/cookie yang sama…'
        : 'Kembali ke mode Headless…',
    );
    this.api.browserSetHeaded(task.id, wantHeaded).subscribe({
      next: (updated) => {
        this.browserBusy.set(false);
        this.browserState.set(updated);
        this.message.set(
          wantHeaded
            ? '🪟 Jendela Chrome Desktop asli sudah terbuka! Anda bisa login/klik langsung di sana, lalu klik "Resume AI Control" saat selesai.'
            : '✓ Kembali ke mode Headless.',
        );
      },
      error: (e) => {
        this.browserBusy.set(false);
        this.message.set(e?.error?.error ?? 'Gagal membuka jendela Chrome Desktop');
      },
    });
  }

  protected onBrowserScreenClick(ev: MouseEvent): void {
    const task = this.selectedTask();
    const target = ev.currentTarget as HTMLElement | null;
    if (!task || !target || this.browserBusy()) return;
    const rect = target.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    const pctX = (ev.clientX - rect.left) / rect.width;
    const pctY = (ev.clientY - rect.top) / rect.height;
    const x = Math.round(pctX * 1280);
    const y = Math.round(pctY * 800);
    this.lastClickMarker.set({ pctX: pctX * 100, pctY: pctY * 100 });
    setTimeout(() => this.lastClickMarker.set(null), 650);

    this.browserBusy.set(true);
    this.api.browserInteract(task.id, { kind: 'click', x, y }).subscribe({
      next: (st) => {
        this.browserBusy.set(false);
        this.browserState.set(st);
        if (st.url && st.url !== 'about:blank') this.browserUrl = st.url;
      },
      error: () => this.browserBusy.set(false),
    });
  }

  protected onBrowserWheel(ev: WheelEvent): void {
    const task = this.selectedTask();
    if (!task || this.browserBusy()) return;
    ev.preventDefault();
    this.browserBusy.set(true);
    this.api
      .browserInteract(task.id, { kind: 'scroll', delta_y: ev.deltaY > 0 ? 320 : -320 })
      .subscribe({
        next: (st) => {
          this.browserBusy.set(false);
          this.browserState.set(st);
        },
        error: () => this.browserBusy.set(false),
      });
  }

  protected onBrowserKeyDown(ev: KeyboardEvent): void {
    const task = this.selectedTask();
    if (!task || this.browserBusy()) return;
    if (ev.ctrlKey || ev.metaKey || ev.altKey) return;
    ev.preventDefault();
    if (ev.key.length === 1) {
      this.browserBusy.set(true);
      this.api.browserInteract(task.id, { kind: 'type', text: ev.key }).subscribe({
        next: (st) => {
          this.browserBusy.set(false);
          this.browserState.set(st);
        },
        error: () => this.browserBusy.set(false),
      });
    } else if (['Enter', 'Tab', 'Backspace', 'Escape', 'ArrowUp', 'ArrowDown'].includes(ev.key)) {
      this.sendBrowserKey(ev.key);
    }
  }

  protected sendBrowserText(): void {
    const task = this.selectedTask();
    if (!task || !this.browserTypeText) return;
    const text = this.browserTypeText;
    this.browserTypeText = '';
    this.browserBusy.set(true);
    this.api.browserInteract(task.id, { kind: 'type', text }).subscribe({
      next: (st) => {
        this.browserBusy.set(false);
        this.browserState.set(st);
      },
      error: () => this.browserBusy.set(false),
    });
  }

  protected sendBrowserKey(key: string): void {
    const task = this.selectedTask();
    if (!task) return;
    this.browserBusy.set(true);
    this.api.browserInteract(task.id, { kind: 'key', key }).subscribe({
      next: (st) => {
        this.browserBusy.set(false);
        this.browserState.set(st);
        if (st.url && st.url !== 'about:blank') this.browserUrl = st.url;
      },
      error: () => this.browserBusy.set(false),
    });
  }

  protected browserNavAction(kind: 'back' | 'forward' | 'reload'): void {
    const task = this.selectedTask();
    if (!task) return;
    this.browserBusy.set(true);
    this.api.browserInteract(task.id, { kind }).subscribe({
      next: (st) => {
        this.browserBusy.set(false);
        this.browserState.set(st);
        if (st.url && st.url !== 'about:blank') this.browserUrl = st.url;
      },
      error: () => this.browserBusy.set(false),
    });
  }

  // ===== PHASE 3: DEV SERVER SSH =====
  protected saveSsh(): void {
    const task = this.selectedTask();
    if (!task || !this.sshHost.trim() || !this.sshUsername.trim()) return;
    this.sshBusy.set(true);
    this.api
      .saveSshConfig(task.id, {
        host: this.sshHost.trim(),
        port: Number(this.sshPort) || 22,
        username: this.sshUsername.trim(),
        auth_type: this.sshAuthType,
        secret: this.sshSecret,
        app_root_path: this.sshRootPath.trim() || '/var/www/html',
        auto_git_branch: this.sshAutoBranch,
      })
      .subscribe({
        next: (r) => {
          this.sshConfig.set(r.ssh);
          this.sshSecret = '';
          this.sshBusy.set(false);
          this.sshMsg.set('✓ Konfigurasi SSH disimpan terenkripsi AES-256-GCM (Path-Jailed).');
        },
        error: (e) => {
          this.sshBusy.set(false);
          this.sshMsg.set(`✕ Gagal menyimpan SSH: ${e?.error?.error ?? e.message}`);
        },
      });
  }

  protected testSsh(): void {
    const task = this.selectedTask();
    if (!task) return;
    this.sshBusy.set(true);
    this.sshMsg.set('Menguji koneksi SSH & memverifikasi folder app_root_path…');
    this.api.testSshConfig(task.id).subscribe({
      next: (r) => {
        this.sshBusy.set(false);
        this.sshMsg.set(r.ok ? `✓ ${r.message}` : `✕ ${r.message}`);
      },
      error: (e) => {
        this.sshBusy.set(false);
        this.sshMsg.set(`✕ Koneksi SSH gagal: ${e?.error?.error ?? e.message}`);
      },
    });
  }

  protected deleteSsh(): void {
    const task = this.selectedTask();
    if (!task || !confirm('Hapus konfigurasi SSH? Ini berlaku untuk semua scan website ini.')) return;
    this.api.deleteSshConfig(task.id).subscribe(() => {
      this.sshConfig.set(null);
      this.sshHost = '';
      this.sshUsername = '';
      this.sshSecret = '';
      this.sshMsg.set('Konfigurasi SSH dihapus.');
    });
  }

  protected validateLocal(): void {
    const task = this.selectedTask();
    if (!task || !this.localRootPath.trim()) return;
    this.localBusy.set(true);
    this.localMsg.set('Memeriksa folder…');
    this.api.validateLocalCode(task.id, this.localRootPath.trim()).subscribe({
      next: (r) => {
        this.localBusy.set(false);
        this.localEntries.set(r.entries ?? []);
        this.localMsg.set(`✓ Folder valid: ${r.root} (${r.entries.length} entri teratas)`);
      },
      error: (e) => {
        this.localBusy.set(false);
        this.localEntries.set([]);
        this.localMsg.set(`✕ ${e?.error?.error ?? e.message}`);
      },
    });
  }

  protected saveLocal(): void {
    const task = this.selectedTask();
    if (!task || !this.localRootPath.trim()) return;
    this.localBusy.set(true);
    this.api
      .saveLocalCode(task.id, {
        app_root_path: this.localRootPath.trim(),
        auto_git_branch: this.localAutoBranch,
      })
      .subscribe({
        next: (r) => {
          this.localConfig.set(r.local_code);
          this.localBusy.set(false);
          this.localMsg.set('✓ Folder kode lokal disimpan. Diutamakan di atas SSH saat membuat patch.');
        },
        error: (e) => {
          this.localBusy.set(false);
          this.localMsg.set(`✕ Gagal menyimpan: ${e?.error?.error ?? e.message}`);
        },
      });
  }

  protected deleteLocal(): void {
    const task = this.selectedTask();
    if (!task || !confirm('Hapus folder kode lokal? Ini berlaku untuk semua scan website ini.')) return;
    this.api.deleteLocalCode(task.id).subscribe(() => {
      this.localConfig.set(null);
      this.localRootPath = '';
      this.localEntries.set([]);
      this.localMsg.set('Konfigurasi folder lokal dihapus.');
    });
  }

  // ===== HELPERS =====
  protected nodeLabel(n: ExplorationNode): string {
    const p = n.payload;
    return String(p['summary'] ?? p['text'] ?? p['name'] ?? p['title'] ?? `Node #${n.id}`);
  }

  protected stateColor(state: string): string {
    switch (state) {
      case 'running':
        return '#06b6d4';
      case 'done':
      case 'met':
      case 'confirmed':
        return '#22c55e';
      case 'blocked':
      case 'failed':
        return '#ef4444';
      default:
        return '#6366f1';
    }
  }

  protected formatActivityTime(iso: string): string {
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return '';
    return d.toLocaleTimeString('id-ID', {
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
    });
  }

  protected activityIcon(a: ActivityRecord): string {
    if (a.is_error) return '⚠️';
    if (a.tool?.startsWith('browser_')) return '🖥️';
    if (a.tool === 'identity_diff' || a.tool === 'auth_login') return '🔑';
    if (a.tool === 'read_skill') return '📚';
    if (a.tool === 'web_fetch' || a.tool === 'raw_http' || a.tool === 'race_http') return '🌐';
    if (a.tool === 'bash_exec') return '💻';
    if (a.tool === 'insert_assets') return '📌';
    if (a.tool === 'record_fact') return '📝';
    if (a.tool === 'report_finding') return '🚨';
    if (a.tool === 'add_intent') return '⚡';
    if (a.worker === 'planner') return '🧠';
    return '🔹';
  }
}
