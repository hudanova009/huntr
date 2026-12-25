import { Injector, runInInjectionContext, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { Subject } from 'rxjs';
import { scan } from '../testing';
import { TaskRecord } from '../api/haven-api';
import { PerScan, perScan } from './per-scan';
import { WebsiteStore } from './website-store';

describe('perScan', () => {
  const current = signal<TaskRecord | null>(null);
  const tick = signal(0);
  let answers: { scan: number; answer: Subject<string> }[];
  let page: PerScan<string>;

  beforeEach(() => {
    answers = [];
    current.set(scan({ id: 1 }));
    TestBed.configureTestingModule({ providers: [{ provide: WebsiteStore, useValue: { scan: current, tick } }] });
    page = runInInjectionContext(TestBed.inject(Injector), () =>
      perScan((id) => {
        const answer = new Subject<string>();
        answers.push({ scan: id, answer });
        return answer;
      }),
    );
    TestBed.tick();
  });
  const reply = (i: number, text: string) => {
    answers[i].answer.next(text);
    answers[i].answer.complete();
  };

  it('never shows data of the scan that was left', () => {
    current.set(scan({ id: 2 }));
    TestBed.tick();
    expect(answers.map((a) => a.scan)).toEqual([1, 2]);
    reply(1, 'milik 2');
    reply(0, 'milik 1');
    expect(page.data()).toBe('milik 2');
    current.set(scan({ id: 3 }));
    expect(page.data()).toBeNull(); // at once, before anything is requested
  });

  it('keeps the data while updating and when an update fails', () => {
    reply(0, 'lama');
    tick.set(tick() + 1);
    TestBed.tick();
    expect([answers.length, page.data()]).toEqual([2, 'lama']);
    answers[1].answer.error(new Error('mati'));
    expect([page.data(), page.failed()]).toEqual(['lama', false]);
  });

  it('reports a first load that failed, and tries again', () => {
    answers[0].answer.error(new Error('mati'));
    expect([page.data(), page.failed()]).toEqual([null, true]);
    page.refresh();
    TestBed.tick();
    reply(1, 'baru');
    expect([page.data(), page.failed()]).toEqual(['baru', false]);
  });

  it('lets a slow answer arrive, then asks once more', () => {
    for (let i = 0; i < 3; i++) {
      tick.set(tick() + 1);
      TestBed.tick();
    }
    expect(answers.length).toBe(1);
    reply(0, 'lama');
    expect([page.data(), answers.length]).toEqual(['lama', 2]);
    reply(1, 'baru');
    expect([page.data(), answers.length]).toEqual(['baru', 2]);
  });

  it('takes newer data from elsewhere, but only for the chosen scan', () => {
    reply(0, 'lama');
    page.put(1, 'hasil tindakan');
    expect(page.data()).toBe('hasil tindakan');
    page.put(2, 'scan lain');
    expect(page.data()).toBe('hasil tindakan');
  });

  it('loads nothing without a scan', () => {
    current.set(null);
    TestBed.tick();
    expect(answers.length).toBe(1);
    expect(page.data()).toBeNull();
  });
});
