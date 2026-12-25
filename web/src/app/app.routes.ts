import { Routes } from '@angular/router';

export const routes: Routes = [
  {
    path: '',
    loadComponent: () => import('./pages/home/home').then((m) => m.Home),
  },
  {
    path: 'tasks',
    loadComponent: () => import('./pages/tasks/tasks').then((m) => m.Tasks),
  },
  {
    path: 'findings',
    loadComponent: () => import('./pages/findings/findings').then((m) => m.Findings),
  },
  {
    path: 'traffic',
    redirectTo: 'findings?tab=traffic',
    pathMatch: 'full',
  },
  {
    path: 'approvals',
    redirectTo: 'findings?tab=safety',
    pathMatch: 'full',
  },
  {
    path: 'website/:wid',
    loadComponent: () => import('./pages/website/website-shell').then((m) => m.WebsiteShell),
    children: [
      { path: '', pathMatch: 'full', loadComponent: () => import('./pages/website/landing').then((m) => m.Landing) },
      { path: 'riwayat', loadComponent: () => import('./pages/website/history').then((m) => m.History) },
      { path: 'atur', loadComponent: () => import('./pages/website/website-settings').then((m) => m.WebsiteSettings) },
      {
        path: 'scan/:sid',
        loadComponent: () => import('./pages/website/scan-view').then((m) => m.ScanView),
        children: [
          { path: 'ringkasan', loadComponent: () => import('./pages/website/overview').then((m) => m.Overview) },
          { path: 'progres', loadComponent: () => import('./pages/website/progress').then((m) => m.Progress) },
          { path: 'temuan', loadComponent: () => import('./pages/website/findings').then((m) => m.Findings) },
          { path: 'browser', loadComponent: () => import('./pages/website/browser').then((m) => m.Browser) },
          { path: 'lalu-lintas', loadComponent: () => import('./pages/website/traffic').then((m) => m.Traffic) },
          { path: 'persetujuan', loadComponent: () => import('./pages/website/approvals').then((m) => m.Approvals) },
          { path: '**', redirectTo: 'ringkasan' },
        ],
      },
      { path: '**', redirectTo: '' },
    ],
  },
  {
    path: 'pengaturan',
    loadComponent: () => import('./pages/settings/settings').then((m) => m.Settings),
  },
  {
    path: 'settings',
    loadComponent: () => import('./pages/settings/settings').then((m) => m.Settings),
  },
  {
    path: 'wire-lab',
    redirectTo: 'settings?tab=lab',
    pathMatch: 'full',
  },
  { path: '**', redirectTo: '' },
];
