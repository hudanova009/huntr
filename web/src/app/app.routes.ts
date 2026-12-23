import { Routes } from '@angular/router';

export const routes: Routes = [
  {
    path: '',
    loadComponent: () => import('./pages/dashboard/dashboard').then((m) => m.Dashboard),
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
    loadComponent: () => import('./pages/traffic/traffic').then((m) => m.Traffic),
  },
  {
    path: 'approvals',
    loadComponent: () => import('./pages/approvals/approvals').then((m) => m.Approvals),
  },
  {
    path: 'wire-lab',
    loadComponent: () => import('./pages/wire-lab/wire-lab').then((m) => m.WireLab),
  },
  {
    path: 'settings',
    loadComponent: () => import('./pages/settings/settings').then((m) => m.Settings),
  },
  { path: '**', redirectTo: '' },
];
