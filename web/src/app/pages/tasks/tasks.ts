import { JsonPipe } from '@angular/common';
import { Component, OnInit, inject, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import {
  ActivityRecord,
  AptiScanApi,
  ExplorationNode,
  TaskRecord,
} from '../../api/aptiscan-api';

export interface GoalTemplate {
  id: string;
  label: string;
  category: string;
  title: string;
  goal: string;
  description: string;
}

const GOAL_TEMPLATES: GoalTemplate[] = [
  {
    id: 'web-owasp',
    label: 'Full Web App Pentest (OWASP Top 10)',
    category: 'Web',
    title: 'Web App Security Audit (OWASP Top 10)',
    goal: 'Map all reachable endpoints, parameters, and technologies within scope; test for OWASP Top 10 vulnerabilities (XSS, SQLi, IDOR/BOLA, SSRF, broken auth, security misconfigurations); report only reproduced findings with verifiable PoCs and traffic evidence.',
    description: 'Comprehensive black-box web application penetration test.',
  },
  {
    id: 'api-audit',
    label: 'API Security Audit (REST / GraphQL)',
    category: 'API',
    title: 'REST / GraphQL API Security Assessment',
    goal: 'Discover API routes, Swagger/OpenAPI schemas, and parameters; test for BOLA/IDOR, broken function-level authorization (BFLA), mass assignment, excessive data exposure, and injection flaws; provide reproducible HTTP PoCs for every confirmed issue.',
    description: 'Focused assessment for backend REST/GraphQL APIs.',
  },
  {
    id: 'auth-access',
    label: 'Authentication & Access Control Bypass',
    category: 'Auth',
    title: 'Authentication & Privilege Escalation Audit',
    goal: 'Analyze login, session cookies, JWT tokens, password reset, and role boundaries; attempt authentication bypass, session fixation, JWT tampering, and horizontal/vertical privilege escalation; confirm every finding with concrete before/after evidence.',
    description: 'Deep-dive into login flows, sessions, JWT, and RBAC.',
  },
  {
    id: 'recon-surface',
    label: 'Attack Surface Recon & Exposure Check (Safe)',
    category: 'Recon',
    title: 'External Attack Surface & Exposure Recon',
    goal: 'Enumerate subdomains, open services, technology fingerprints, security headers, CORS policies, and exposed sensitive files (.env, .git, backups, debug endpoints, admin panels) strictly within scope without destructive payloads.',
    description: 'Safe reconnaissance and exposure discovery.',
  },
  {
    id: 'injection-focus',
    label: 'Injection Deep-Dive (SQLi / CMDi / SSTI / XXE)',
    category: 'Exploit',
    title: 'Injection Vulnerability Assessment',
    goal: 'Identify all user-controlled inputs (query params, form bodies, JSON fields, headers, file uploads) and systematically test for SQL injection, OS command injection, SSTI, and XXE; prove actual execution or unauthorized data extraction.',
    description: 'Targeted testing for high-severity server-side injections.',
  },
  {
    id: 'race-logic',
    label: 'Business Logic & Race Condition (Last-Byte Sync)',
    category: 'Logic',
    title: 'Business Logic & Race Condition Audit',
    goal: 'Identify state-changing endpoints (checkout, coupon redemption, balance transfer, invite limits) and test for workflow bypasses, parameter tampering, and TOCTOU race conditions using synchronized race_http bursts.',
    description: 'Targets multi-step workflows and concurrency bugs.',
  },
  {
    id: 'smuggling-desync',
    label: 'HTTP Request Smuggling & Cache Poisoning',
    category: 'Wire',
    title: 'HTTP Desync, Smuggling & Host Header Audit',
    goal: 'Test proxy/backend HTTP framing boundaries using raw_http for CL.TE/TE.CL request smuggling, Host header injection, web cache poisoning, and CRLF header splitting; verify impact with captured raw wire evidence.',
    description: 'Low-level HTTP/1.1 wire and reverse-proxy edge testing.',
  },
  {
    id: 'quick-health',
    label: 'Quick Security Health Check (Low-Noise)',
    category: 'Quick',
    title: 'Quick Non-Destructive Security Health Check',
    goal: 'Perform a fast, low-noise check of HTTP security headers (CSP, HSTS, X-Frame-Options), cookie attributes (HttpOnly, Secure, SameSite), CORS misconfigurations, server version disclosure, and publicly accessible sensitive routes.',
    description: 'Fast baseline security hygiene check.',
  },
];

@Component({
  selector: 'app-tasks',
  imports: [FormsModule, JsonPipe],
  templateUrl: './tasks.html',
})
export class Tasks implements OnInit {
  protected readonly api = inject(AptiScanApi);
  protected readonly goalTemplates = GOAL_TEMPLATES;
  protected selectedTemplateId = '';
  protected readonly tasks = signal<TaskRecord[]>([]);
  protected readonly selectedTask = signal<TaskRecord | null>(null);
  protected readonly nodes = signal<ExplorationNode[]>([]);
  protected readonly activity = signal<ActivityRecord[]>([]);
  protected readonly message = signal('');

  // Create form state
  protected title = '';
  protected goal = '';
  protected description = '';
  protected scopeDomains = '';
  protected targetGate = true;
  protected turboMode = false;
  protected llmRotate = false;
  protected autoStart = true;

  // Hint input
  protected hintText = '';

  ngOnInit(): void {
    this.loadTasks();
  }

  protected applyTemplate(id: string): void {
    this.selectedTemplateId = id;
    const tpl = this.goalTemplates.find((t) => t.id === id);
    if (!tpl) return;
    if (!this.title.trim() || this.goalTemplates.some((t) => t.title === this.title.trim())) {
      this.title = tpl.title;
    }
    this.goal = tpl.goal;
    this.description = tpl.description;
  }

  protected loadTasks(): void {
    this.api.listTasks().subscribe({
      next: (res) => {
        this.tasks.set(res.tasks);
        const cur = this.selectedTask();
        if (cur) {
          const updated = res.tasks.find((t) => t.id === cur.id) ?? null;
          this.selectedTask.set(updated);
        }
      },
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
          this.title = '';
          this.goal = '';
          this.description = '';
          this.scopeDomains = '';
          this.message.set(`Created task #${res.task.id}`);
          this.loadTasks();
          this.select(res.task);
        },
        error: (err) => this.message.set(err?.error?.error ?? 'Failed to create task'),
      });
  }

  protected select(task: TaskRecord): void {
    this.selectedTask.set(task);
    this.api.getTaskGraph(task.id).subscribe({
      next: (res) => this.nodes.set(res.nodes),
    });
    this.api.getTaskActivity(task.id).subscribe({
      next: (res) => this.activity.set(res.activity),
    });
  }

  protected start(task: TaskRecord): void {
    this.api.startTask(task.id).subscribe(() => this.loadTasks());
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
      this.select(task);
    });
  }
}
