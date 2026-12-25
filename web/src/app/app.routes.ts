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
    redirectTo: 'findings?tab=traffic',
    pathMatch: 'full',
  },
  {
    path: 'approvals',
    redirectTo: 'findings?tab=safety',
    pathMatch: 'full',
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
