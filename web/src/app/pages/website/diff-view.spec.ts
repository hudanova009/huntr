import { TestBed } from '@angular/core/testing';
import { DiffLine } from '../../api/huntr-api';
import { patch, press, textOf } from '../../testing';
import { DiffView } from './diff-view';

describe('DiffView', () => {
  function open(over: object = {}) {
    const fixture = TestBed.createComponent(DiffView);
    fixture.componentRef.setInput('patch', patch(over));
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const [left, right] = [...el.querySelectorAll('.side')];
    return { fixture, el, left, right };
  }
  const rows = (side: Element, kind: string) => [...side.querySelectorAll(`.${kind}`)].map(textOf);

  it('shows the faulty code left in red and the fix right in green', () => {
    const { left, right } = open();
    expect(rows(left, 'delete').length).toBe(2);
    expect(rows(left, 'insert').length).toBe(0);
    expect(rows(right, 'insert').length).toBe(1);
    expect(rows(right, 'delete').length).toBe(0);
    expect(rows(left, 'delete')[0]).toMatch(/^11 ?− ?const sql/);
    expect(rows(right, 'insert')[0]).toMatch(/^11 ?\+ ?db\.all/);
    expect(textOf(right)).toMatch(/12 ?}\);/);
    expect(right.querySelectorAll('.filler').length).toBe(1); // keeps both sides level
  });

  it('scrolls both sides together, with as many rows on each', () => {
    const { el, left, right } = open();
    expect(el.querySelectorAll('.scroll').length).toBe(1);
    expect(left.querySelectorAll('.line').length).toBe(right.querySelectorAll('.line').length);
    const rows = String(left.querySelectorAll('.line, .skipped').length + 1);
    expect([left, right].map((s) => (s as HTMLElement).style.getPropertyValue('--rows'))).toEqual([rows, rows]);
  });

  it('shows only the changed part until the whole file is asked for', () => {
    const far: DiffLine[] = Array.from({ length: 40 }, (_, i) => ({ kind: 'context', old_line: i + 1, new_line: i + 1, text: `baris ${i + 1}` }));
    const { fixture, left } = open({ diff_lines: [...far, { kind: 'delete', old_line: 41, text: 'x' }] });
    expect(textOf(left)).not.toContain('baris 5');
    expect(textOf(left)).toContain('37 baris tidak berubah');
    press(fixture, 'Tampilkan seluruh file');
    expect(textOf(left)).toContain('baris 5');
  });

  it('falls back to the plain diff', () => {
    const { el } = open({ diff_lines: undefined });
    expect(textOf(el)).toContain('--- a/server.js');
    expect(el.querySelector('.side')).toBeNull();
  });
});
